//! The one thread that writes the history. It reads the logs, stores what else comes, answers requests
//! and does the maintenance in between. A bounded channel keeps the rest of the app independent of it.
//!
//! ```text
//! collector -- search, changed logs --+
//! limits ---- answers of clients -----+-> Work -> Run -> history.sqlite3
//! pages, connection -- requests ------+             `--> News -> host
//! ```
use super::{Cause, observations::Observations};
use crate::{
    activity::{
        adapters::App,
        index::{Indexer, Inventory, is_passing},
    },
    gateway::archive::Archive,
    history::{
        Folder, History,
        facts::damage,
        folder::{self, Lease},
        mend::Mender,
        open_with, service,
        store::{DAY, meta},
        traffic,
    },
    infra::{now, paths::Paths},
};
use anyhow::{Context, Result};
use std::{
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

// The channel can contain thousands of small updates, but only one
// directory listing. A lagging writer does its own walk on the next scan.
struct Survey {
    inventory: Inventory,
    occupied: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Search {
    /// The user asked for it, so it may withdraw as many events as it has to.
    pub calibration: bool,
    /// The user sees how far it is.
    pub shown: bool,
}
impl Search {
    fn and(self, other: Self) -> Self {
        Self {
            calibration: self.calibration || other.calibration,
            shown: self.shown || other.shown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Progress {
    pub found: usize,
    /// Logs that have something new, and those of them that are not read yet.
    pub changed: usize,
    pub left: usize,
    pub app: Option<App>,
    /// Logs and folders that could not be read. Known at the end.
    pub failures: Option<i64>,
}
/// Each report redraws the window.
pub(crate) const PROGRESS: Duration = Duration::from_millis(350);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum News {
    Ready,
    /// Nothing can be stored for now. The logs and the backlog keep it.
    Waits(String),
    /// So many events would leave. The user has to decide.
    Removals(i64),
    BackupFailed(String),
    Stopped(String),
    Progress(Progress),
    Read,
}

/// Why this computer does not collect or store. Paired computers say it too, so
/// the times stay with the writer, which can already have stopped.
#[derive(Default)]
pub(crate) struct Health(Mutex<Trouble>);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Trouble {
    /// Whether the host said if it collects, and since when it does not.
    pub told: bool,
    pub stopped: Option<i64>,
    /// The first and the last write that found no space.
    pub full: Option<(i64, i64)>,
    pub ended: Option<i64>,
}
impl Trouble {
    /// Since when there is no space. A failed exchange is tried again every minute,
    /// so a few minutes without another failure mean that there is some.
    pub fn full(&self, now: i64) -> Option<i64> {
        const PASSED: i64 = 300_000;
        self.full
            .filter(|(_, last)| now - last < PASSED)
            .map(|(since, _)| since)
    }
}
impl Health {
    pub fn read(&self) -> Trouble {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn change(&self, change: impl FnOnce(&mut Trouble)) -> bool {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let before = *state;
        change(&mut state);
        *state != before
    }
    fn note(&self, folder: &Folder, error: &anyhow::Error) {
        folder.suspect(error);
        folder.note(error);
        self.full(error);
    }
    fn stored(&self) {
        self.change(|t| t.full = None);
    }
    pub fn full(&self, error: &anyhow::Error) -> bool {
        let full = folder::full(error);
        if full {
            let time = now();
            self.change(|t| t.full = Some((t.full(time).unwrap_or(time), time)));
        }
        full
    }
}

type Action = Box<dyn FnOnce(&mut Indexer) + Send>;

/// Collection begins, with the version of the program that does it, or ends at this time.
#[derive(Clone, Copy)]
enum Turn {
    Begin(&'static str),
    End(i64),
}

enum Work {
    Request(Action),
    Turn(Turn),
    Scan(Search, Option<Box<Survey>>),
    Changed(App, PathBuf),
    /// What clients said about their limits. The answer comes when a page can read it.
    Limits(Observations, Option<oneshot::Sender<()>>),
    Stop,
}

impl Work {
    fn reads_logs(&self) -> bool {
        matches!(self, Self::Scan(..) | Self::Changed(..))
    }
}

const FULL: &str = "the disk is full";
/// How long the writer waits before it tries again what a full or busy disk refused.
const RETRY: Duration = Duration::from_secs(10);

/// Work waiting to be stored once disk space returns. Logs remain on disk and only need a rescan; everything else exists nowhere else.
#[derive(Default)]
struct Backlog {
    /// The next attempt. None while there is space.
    until: Option<Instant>,
    turn: Option<Turn>,
    seen: Option<Observations>,
    scan: Option<Search>,
}
impl Backlog {
    fn add(&mut self, work: Work) {
        match work {
            Work::Turn(turn) => self.turn = Some(turn),
            // Nobody waits any longer for the answer.
            Work::Limits(new, _) => match &mut self.seen {
                Some(seen) => seen.merge(new),
                None => self.seen = Some(new),
            },
            Work::Scan(search, survey) => {
                if let Some(survey) = survey {
                    survey.occupied.store(false, Ordering::Relaxed);
                }
                self.look(search);
            }
            Work::Changed(..) => self.look(Search::default()),
            Work::Request(_) | Work::Stop => {}
        }
    }
    fn look(&mut self, search: Search) {
        self.scan = Some(self.scan.unwrap_or_default().and(search));
    }
    fn next(&mut self) -> Option<Work> {
        if let Some(turn) = self.turn.take() {
            return Some(Work::Turn(turn));
        }
        if let Some(seen) = self.seen.take() {
            return Some(Work::Limits(seen, None));
        }
        self.scan.take().map(|search| Work::Scan(search, None))
    }
    fn is_empty(&self) -> bool {
        self.turn.is_none() && self.seen.is_none() && self.scan.is_none()
    }
    /// Keeps what comes until the next attempt, which is true, or until the end.
    fn wait(&mut self, rx: &mpsc::Receiver<Work>, mut index: Option<&mut Indexer>) -> bool {
        let until = *self.until.get_or_insert_with(|| Instant::now() + RETRY);
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                // Reading goes on. Without a history the request ends as unanswered.
                Ok(Work::Request(action)) => {
                    if let Some(index) = &mut index {
                        action(index);
                    }
                }
                Ok(Work::Stop) | Err(RecvTimeoutError::Disconnected) => return false,
                Ok(work) => self.add(work),
                Err(RecvTimeoutError::Timeout) => {
                    self.until = None;
                    return true;
                }
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Queue {
    pub(crate) changed: Arc<tokio::sync::Notify>,
    pub(crate) health: Arc<Health>,
    folder: OnceLock<Folder>,
    tx: OnceLock<SyncSender<Work>>,
    /// The channel was full when a log changed, so all of them have to be looked at.
    missed: Arc<AtomicBool>,
    occupied: Arc<AtomicBool>,
    /// Logs are read only while enabled (between `begin` and `end`).
    reading: Arc<AtomicBool>,
}
pub(crate) struct Worker {
    tx: SyncSender<Work>,
    task: Option<JoinHandle<()>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.tx.send(Work::Stop);
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}
impl Queue {
    /// `lease` is that of the process, which can hold it longer than the writer runs.
    pub fn start(
        &self,
        paths: Paths,
        lease: Lease,
        tell: impl Fn(News) + Send + 'static,
    ) -> Option<Worker> {
        let (tx, rx) = mpsc::sync_channel(4096);
        let (missed, reading) = (self.missed.clone(), self.reading.clone());
        let note = {
            let (health, state) = (self.health.clone(), paths.state.clone());
            move |error: &anyhow::Error| {
                if let Ok(folder) = Folder::new(&state) {
                    health.note(&folder, error);
                }
            }
        };
        let ended = {
            let (health, changed) = (self.health.clone(), self.changed.clone());
            move || {
                health.change(|t| t.ended = Some(now()));
                changed.notify_one();
            }
        };
        let open = move |paths: &Paths| -> Result<_> {
            let h = open_with(paths, lease.clone())?;
            // Without this, a paused start after a crash would say that it collects.
            service::settle(&h.db)?;
            // Unplugging an external backup drive must not stop ingestion.
            let due = h.backup_due(now()).unwrap_or(true);
            Ok((h, due))
        };
        let opened = match catch_unwind(AssertUnwindSafe(|| open(&paths))) {
            Ok(Ok(v)) => Some(v),
            // Retry opening the history once there is disk space.
            Ok(Err(e)) if folder::full(&e) => {
                note(&e);
                tell(News::Waits(FULL.into()));
                None
            }
            Ok(Err(e)) => {
                note(&e);
                ended();
                tell(News::Stopped(e.to_string()));
                return None;
            }
            Err(_) => {
                ended();
                tell(News::Stopped("it could not be opened".into()));
                return None;
            }
        };
        if let Ok(folder) = Folder::new(&paths.state) {
            let _ = self.folder.set(folder);
        }
        if self.tx.set(tx.clone()).is_err() {
            return None;
        }
        let changed = self.changed.clone();
        let health = self.health.clone();
        let task = thread::Builder::new()
            .name("history".into())
            .spawn(move || {
                let voice = Voice {
                    changed: &changed,
                    health: &health,
                    tell: &tell,
                    note: &note,
                };
                let result = catch_unwind(AssertUnwindSafe(|| -> Result<()> {
                    let waited = opened.is_none();
                    let mut later = Backlog::default();
                    let mut opened = opened;
                    let (h, due) = loop {
                        if let Some(opened) = opened.take() {
                            break opened;
                        }
                        if !later.wait(&rx, None) {
                            return Ok(());
                        }
                        opened = match open(&paths) {
                            Err(e) if voice.waits(&e) => None,
                            result => {
                                later.look(Search::default());
                                Some(result?)
                            }
                        };
                    };
                    let mut run = Run::new(paths, h, due, later, &voice, &reading)?;
                    run.waiting = waited;
                    let result = catch_unwind(AssertUnwindSafe(|| run.work(&rx, &missed)));
                    if !matches!(result, Ok(Ok(()))) {
                        run.abandon();
                    }
                    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                }));
                match result {
                    Ok(Ok(())) => return,
                    Ok(Err(e)) => {
                        note(&e);
                        tell(News::Stopped(e.to_string()));
                    }
                    Err(_) => tell(News::Stopped("the writer had an error".into())),
                }
                ended();
            })
            .ok()?;
        Some(Worker {
            tx,
            task: Some(task),
        })
    }
    /// For logs. When the channel is full, the writer looks at all of them later.
    fn send(&self, work: Work) {
        if let Some(tx) = self.tx.get()
            && matches!(tx.try_send(work), Err(mpsc::TrySendError::Full(_)))
        {
            self.missed.store(true, Ordering::Release);
        }
    }
    /// For what exists nowhere else. It waits for room in the channel.
    fn deliver(&self, work: Work) -> Result<()> {
        let tx = self.tx.get().context("History writer is unavailable")?;
        tx.send(work).ok().context("History writer stopped")
    }
    pub fn begin(&self, version: &'static str) -> Result<()> {
        self.reading.store(true, Ordering::Release);
        self.deliver(Work::Turn(Turn::Begin(version)))
    }
    /// The writer leaves the logs alone as soon as it has read the current one.
    pub fn end(&self) {
        self.reading.store(false, Ordering::Release);
        // Without a writer nothing is read either.
        let _ = self.deliver(Work::Turn(Turn::End(now())));
    }
    /// Whether the writer has ended with an error. It does not come back.
    pub fn failed(&self) -> bool {
        self.health.read().ended.is_some()
    }
    pub fn scan(&self, search: Search, inventory: Inventory) {
        let survey = (!self.occupied.swap(true, Ordering::Relaxed)).then(|| {
            Box::new(Survey {
                inventory,
                occupied: self.occupied.clone(),
            })
        });
        self.send(Work::Scan(search, survey));
    }
    pub fn index(&self, app: App, path: PathBuf) {
        self.send(Work::Changed(app, path));
    }
    /// Stores what clients said about their limits. It returns when a page can read it, or with an
    /// error when the writer had to put it aside.
    pub fn answer(&self, seen: Observations) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.deliver(Work::Limits(seen, Some(tx)))?;
        rx.blocking_recv()
            .context("The history cannot store the limits now")
    }
    /// Network tasks must not hold the writer while waiting for a peer.
    /// A full request queue is a retryable link failure, not lost collector work.
    pub(crate) async fn request<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Indexer) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.answered(self.submit(action)?.await)
    }
    /// The same for a thread that may wait. It must hold nothing that `tell` of `start` needs.
    pub(crate) fn wait<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Indexer) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.answered(self.submit(action)?.blocking_recv())
    }
    fn answered<T>(&self, answer: Result<Result<T>, oneshot::error::RecvError>) -> Result<T> {
        let result = answer.context("History writer stopped")?;
        if let (Err(error), Some(folder)) = (&result, self.folder.get()) {
            self.health.note(folder, error);
        }
        result
    }
    fn submit<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Indexer) -> Result<T> + Send + 'static,
    ) -> Result<oneshot::Receiver<Result<T>>> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .get()
            .context("History writer is unavailable")?
            .try_send(Work::Request(Box::new(move |index| {
                if !tx.is_closed() {
                    let _ = tx.send(action(index));
                }
            })))
            .map_err(|_| anyhow::anyhow!("History writer is busy or stopped"))?;
        Ok(rx)
    }
    /// Records whether logs are being read; peer exchange continues even when collection is off.
    pub fn collecting(&self, on: bool) {
        let changed = self.health.change(|t| {
            t.told = true;
            t.stopped = if on { None } else { t.stopped.or(Some(now())) };
        });
        if changed {
            self.changed.notify_one();
        }
    }
}

struct Voice<'a> {
    changed: &'a tokio::sync::Notify,
    health: &'a Health,
    tell: &'a dyn Fn(News),
    note: &'a dyn Fn(&anyhow::Error),
}
impl Voice<'_> {
    /// Whether the error is over as soon as there is space again, or another program leaves the file.
    fn waits(&self, error: &anyhow::Error) -> bool {
        let full = folder::full(error);
        if !full && !is_passing(error) {
            return false;
        }
        (self.note)(error);
        let reason = if full { FULL.into() } else { error.to_string() };
        (self.tell)(News::Waits(reason));
        self.changed.notify_one();
        true
    }
}

struct Run<'a> {
    paths: Paths,
    folder: Folder,
    index: Indexer,
    /// The visible text of new events, when the user keeps it.
    archive: Archive,
    voice: &'a Voice<'a>,
    reading: &'a AtomicBool,
    later: Backlog,
    /// The last write found no space.
    waiting: bool,
    scan: VecDeque<(App, PathBuf)>,
    search: Search,
    progress: Progress,
    told: Instant,
    /// Collection goes on, so this writer also has to say when it ends.
    begun: bool,
    /// Everything was read since collection began.
    current: bool,
    needs_backup: bool,
    last: Instant,
    idle: bool,
    mender: Mender,
}
impl<'a> Run<'a> {
    fn new(
        paths: Paths,
        h: History,
        due: bool,
        later: Backlog,
        voice: &'a Voice,
        reading: &'a AtomicBool,
    ) -> Result<Self> {
        let mender = Mender::new(h.folder());
        let folder = h.folder().clone();
        let index = Indexer::history(&paths, h)?;
        Ok(Self {
            mender,
            folder,
            index,
            archive: Archive::default(),
            paths,
            voice,
            reading,
            later,
            waiting: false,
            scan: VecDeque::new(),
            search: Search::default(),
            progress: Progress {
                found: 0,
                changed: 0,
                left: 0,
                app: None,
                failures: None,
            },
            told: Instant::now(),
            begun: false,
            current: false,
            needs_backup: due,
            last: Instant::now(),
            idle: false,
        })
    }
    fn say(&self, news: News) {
        (self.voice.tell)(news);
    }
    /// Tells how far a search is that the user follows. `now` leaves the pause between two reports out.
    fn report(&mut self, now: bool) {
        if self.search.shown && (now || self.told.elapsed() >= PROGRESS) {
            self.progress.left = self.scan.len();
            self.told = Instant::now();
            self.say(News::Progress(self.progress.clone()));
        }
    }
    fn brake(&self) -> Result<Option<i64>> {
        Ok(meta::int(&self.index.writer.db, "brake")?.filter(|n| *n > 0))
    }
    fn revision(&self) -> Result<Option<i64>> {
        meta::int(&self.index.writer.db, "revision")
    }
    fn greet(&self) -> Result<()> {
        match self.brake()? {
            Some(count) => self.say(News::Removals(count)),
            None => self.say(News::Ready),
        }
        Ok(())
    }
    // A copy from another computer gets ready between the tasks, a slice at a time.
    // So do the runs of Claude Code, whose responses can be in any of them.
    fn deriving(&self) -> Result<bool> {
        let db = &self.index.writer.db;
        Ok(crate::history::derive::books::waiting(db)?
            || crate::activity::totals::history::waiting(db)?)
    }

    fn work(&mut self, rx: &mpsc::Receiver<Work>, missed: &AtomicBool) -> Result<()> {
        self.greet()?;
        loop {
            if missed.swap(false, Ordering::AcqRel) {
                self.later.look(Search::default());
            }
            // A request of the connection can be the first that found no space.
            if !self.waiting && self.voice.health.read().full.is_some() {
                self.waiting = true;
                self.later.until = Some(Instant::now() + RETRY);
            }
            if self.later.until.is_some() && !self.later.wait(rx, Some(&mut self.index)) {
                // Nothing can be stored at the end either. The logs keep their part.
                return Ok(());
            }
            let mut task = None;
            match self.turn(rx, &mut task) {
                Ok(true) => self.mender.fine(),
                Ok(false) => return Ok(()),
                // Repair runs on the next turn; re-queue this task to run after it.
                Err(error) if damage::found(&error).is_some() => {
                    self.index.writer.rollback()?;
                    self.index.release()?;
                    if !self.mender.caught(&self.index.writer.db, &error)? {
                        return Err(error);
                    }
                    self.look_again();
                    match task {
                        // What is not in the records yet stays in the journal.
                        Some(Work::Stop) => return Ok(()),
                        Some(task) => self.later.add(task),
                        None => {}
                    }
                }
                Err(error) if self.voice.waits(&error) || self.waiting && locked(&error) => {
                    self.waiting = true;
                    self.later.until = Some(Instant::now() + RETRY);
                    self.look_again();
                    if let Some(task) = task {
                        self.later.add(task);
                    }
                    self.index.writer.rollback()?;
                    self.index.release()?;
                }
                Err(error) => return Err(error),
            }
        }
    }

    fn look_again(&mut self) {
        self.later.look(self.search);
        self.scan.clear();
    }

    /// Stops reading logs. Without a search that was finished, nobody can say that everything is here,
    /// and a writer that never began knows nothing about them.
    fn leave(&mut self, time: i64) -> Result<()> {
        let db = &self.index.writer.db;
        if self.is_current() {
            crate::history::follow::observed_db(db, time)?;
        }
        crate::history::follow::flush_db(db)?;
        if self.begun {
            service::end(db, time)?;
            self.begun = false;
        }
        self.current = false;
        Ok(())
    }
    fn is_current(&self) -> bool {
        self.current && self.scan.is_empty() && self.later.scan.is_none() && !self.mender.holds()
    }
    fn abandon(&mut self) {
        let left = self.index.writer.rollback();
        if !self.begun {
            return;
        }
        if let Err(error) = left.and_then(|()| service::end(&self.index.writer.db, now())) {
            eprintln!("Could not note the end of the collection: {error}");
        }
    }

    fn mend(&mut self) -> Result<bool> {
        if !self.mender.busy(&self.index.writer.db)? {
            return Ok(false);
        }
        let done = self.mender.step(&mut self.index)?;
        if done.scan {
            self.later.look(Search::default());
        }
        if done.changed {
            self.voice.changed.notify_one();
        }
        Ok(true)
    }

    /// One task with the maintenance after it. False at the end. A task that is not stored stays in
    /// `task`.
    fn turn(&mut self, rx: &mpsc::Receiver<Work>, task: &mut Option<Work>) -> Result<bool> {
        if self.waiting {
            room(&self.index.writer.db)?;
        }
        let paused = self.brake()?.is_some();
        let mending = !paused && self.mend()?;
        if mending && self.mender.blocks() {
            return self.keep(rx);
        }
        let copying = !paused && self.deriving()?;
        let reading = self.reading.load(Ordering::Acquire);
        if !reading && (!self.scan.is_empty() || self.later.scan.is_some()) {
            // The next collection begins with a search of its own.
            self.scan.clear();
            self.later.scan = None;
            self.search = Search::default();
            self.current = false;
        }
        let timeout = if (self.scan.is_empty() || paused) && !copying && !mending {
            Duration::from_secs(30)
        } else {
            Duration::ZERO
        };
        *task = match self.later.next() {
            Some(task) => Some(task),
            None => match rx.recv_timeout(timeout) {
                Ok(task) => Some(task),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => Some(Work::Stop),
            },
        };
        if (paused && task.is_none())
            || (paused || !reading) && task.as_ref().is_some_and(Work::reads_logs)
        {
            if let Some(Work::Scan(_, Some(survey))) = task.take() {
                survey.occupied.store(false, Ordering::Relaxed);
            }
            self.current &= reading;
            return Ok(true);
        }
        let active = task.is_some() || !self.scan.is_empty() || copying || mending;
        let ingestion = match task {
            Some(task) => task.reads_logs(),
            None => !self.scan.is_empty(),
        };
        let announce = matches!(task, Some(Work::Limits(..)));
        let revision = if ingestion { self.revision()? } else { None };
        match task {
            Some(Work::Request(_)) => {
                if let Some(Work::Request(action)) = task.take() {
                    action(&mut self.index);
                }
            }
            Some(Work::Stop) => {
                self.leave(now())?;
                self.index.writer.maintain_history(true)?;
                return Ok(false);
            }
            Some(Work::Turn(Turn::Begin(version))) => {
                self.current = false;
                let db = &self.index.writer.db;
                service::begin(db, version, now())?;
                self.begun = true;
                // A repair that needs the logs had to wait until somebody reads them.
                if self.mender.unread(db)? {
                    self.later.look(Search::default());
                }
            }
            Some(Work::Turn(Turn::End(time))) => {
                let time = *time;
                self.leave(time)?;
            }
            Some(Work::Scan(search, survey)) => {
                self.search = match self.scan.is_empty() {
                    true => *search,
                    false => self.search.and(*search),
                };
                super::source::titles(&self.paths, &self.index.writer.db)?;
                let inventory = match survey.take() {
                    Some(survey) => {
                        survey.occupied.store(false, Ordering::Relaxed);
                        self.index.discovered(survey.inventory)?
                    }
                    None => self.index.discover(true)?,
                };
                self.take(inventory);
            }
            Some(Work::Changed(app, path)) => {
                if path.exists() {
                    self.ingest(*app, path, Cause::Normal)?;
                    self.say(News::Read);
                }
            }
            Some(Work::Limits(seen, answer)) => {
                let tx = self.index.writer.db.transaction()?;
                seen.save(&tx)?;
                tx.commit()?;
                if let Some(answer) = answer.take() {
                    let _ = answer.send(());
                }
            }
            None => {
                if let Some((app, path)) = self.scan.pop_front() {
                    let first = self.progress.app != Some(app);
                    self.progress.app = Some(app);
                    self.report(first);
                    let cause = if self.search.calibration {
                        Cause::Calibration
                    } else {
                        Cause::Normal
                    };
                    self.ingest(app, &path, cause)?;
                }
            }
        }
        self.maintain(ingestion, copying, paused, announce, revision)?;
        // Folding and the backup can fill SQLite's cache again. Release
        // at the end of the idle wakeup, after those readers are finished.
        if self.brake()?.is_none() {
            if !active && !self.idle {
                self.index.release()?;
            }
            self.idle = !active;
        }
        if self.waiting && self.later.is_empty() && self.scan.is_empty() {
            self.waiting = false;
            self.voice.health.stored();
            self.voice.changed.notify_one();
            self.greet()?;
        }
        Ok(true)
    }

    fn take(&mut self, inventory: Inventory) {
        self.scan = inventory.pending.into();
        self.progress = Progress {
            found: inventory.found.len(),
            changed: self.scan.len(),
            left: 0,
            app: None,
            failures: None,
        };
        self.report(true);
    }

    /// Only requests go on while an index of keys is incomplete. Everything else waits.
    fn keep(&mut self, rx: &mpsc::Receiver<Work>) -> Result<bool> {
        loop {
            match rx.try_recv() {
                Ok(Work::Request(action)) => action(&mut self.index),
                Ok(Work::Stop) | Err(mpsc::TryRecvError::Disconnected) => return Ok(false),
                Ok(work) => self.later.add(work),
                Err(mpsc::TryRecvError::Empty) => return Ok(true),
            }
        }
    }

    fn ingest(&mut self, app: App, path: &Path, cause: Cause) -> Result<()> {
        self.index.writer.journal.cause = cause;
        let result = self.index.index(&mut self.archive, app, path, true);
        self.index.writer.journal.cause = Cause::Normal;
        let Err(error) = result else {
            return Ok(());
        };
        if self
            .mender
            .hold(&self.index.writer.db, &error, (app, path))?
        {
            return Ok(());
        }
        let Some(pause) = error.downcast_ref::<crate::history::facts::Paused>() else {
            return Err(error);
        };
        self.index.release()?;
        let db = &self.index.writer.db;
        if meta::text(db, "kept_removals")?.as_ref() != Some(&pause.digest) {
            let tx = db.unchecked_transaction()?;
            meta::set_int(&tx, "brake", pause.count)?;
            meta::set_text(&tx, "brake_digest", &pause.digest)?;
            tx.commit()?;
            self.say(News::Removals(pause.count));
            self.current = false;
        }
        Ok(())
    }

    /// `paused`: a question was open before this task. `revision` is that from before it.
    fn maintain(
        &mut self,
        ingestion: bool,
        copying: bool,
        paused: bool,
        announce: bool,
        revision: Option<i64>,
    ) -> Result<()> {
        if self.brake()?.is_some() {
            return Ok(());
        }
        if paused {
            self.search.calibration = false;
            let inventory = self.index.discover(true)?;
            self.take(inventory);
            self.say(News::Ready);
        }
        if ingestion && self.scan.is_empty() && self.later.scan.is_none() {
            let db = &self.index.writer.db;
            // Until the logs that wait are read, nobody can say that everything is here.
            if !self.mender.holds() {
                self.current = true;
                crate::history::follow::observed_db(db, now())?;
                // Once the initial import completes, fewer events count as a loss rather than initial import order.
                if meta::int(db, "imported")? != Some(1) {
                    meta::set_int(db, "imported", 1)?;
                }
            }
            // The comparison with the clients waits for it.
            if self.search.shown {
                crate::history::follow::flush_db(db)?;
                self.progress.app = None;
                self.progress.failures = Some(self.index.failures()?);
                self.report(true);
            }
            self.search = Search::default();
            if self.mender.read(&mut self.index)? {
                self.voice.changed.notify_one();
            }
        }
        self.index.writer.maintain_history(false)?;
        // From here on the pages can show the other computer too.
        let arrived = copying && !self.deriving()?;
        if announce
            || arrived
            || (ingestion && self.scan.is_empty() && revision != self.revision()?)
        {
            self.voice.changed.notify_one();
        }
        if self.scan.is_empty() {
            self.mender.check(&self.index.writer.db)?;
        }
        let time = now();
        if self.scan.is_empty() && self.last.elapsed() >= Duration::from_secs(60) {
            if self.index.retry {
                self.later.look(Search::default());
            }
            // Their clients can write what is missing without any change of the log.
            let unfinished = self.index.waiting.drain().map(|log| (App::Agy, log));
            self.scan.extend(unfinished);
            let db = &self.index.writer.db;
            if let Err(error) = crate::eval::records::settle(&self.folder, db) {
                eprintln!("Could not bring an evaluation into the history: {error}");
            }
            let tx = db.unchecked_transaction()?;
            traffic::capture(&self.folder, &tx)?;
            crate::history::follow::flush_db(&tx)?;
            tx.commit()?;
            if self.needs_backup
                || time.saturating_sub(meta::int(db, "last_backup")?.unwrap_or(0)) >= DAY
            {
                self.index.writer.maintain_history(true)?;
                match crate::history::backup::save(&self.folder, &self.index.writer.db) {
                    Ok(_) => {
                        meta::set_int(&self.index.writer.db, "last_backup", time)?;
                        self.needs_backup = false;
                    }
                    Err(e) => {
                        self.folder.note(&e);
                        self.say(News::BackupFailed(e.to_string()));
                    }
                }
            }
            self.last = Instant::now();
        }
        Ok(())
    }
}

/// A volume can also become read-only.
fn locked(error: &anyhow::Error) -> bool {
    let mut causes = error.chain().filter_map(|e| e.downcast_ref());
    causes.any(|e: &rusqlite::Error| e.sqlite_error_code() == Some(rusqlite::ErrorCode::ReadOnly))
}

/// Whether the file can grow. A small write can still fit into a full disk.
fn room(db: &rusqlite::Connection) -> Result<()> {
    meta::set_text(db, "room", &" ".repeat(1 << 20))?;
    db.execute("DELETE FROM meta WHERE key='room'", [])?;
    Ok(())
}
