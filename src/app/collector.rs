//! Notices when a log of a client changes and tells the writer of the history, which reads it.
//!
//! ```text
//! notifications, open logs, searches of the folders -> collector -> Queue -> history
//!                                                          `-> gateway
//! ```
use super::{folders::Folders, host::Host};
use crate::{
    activity::{
        adapters::{APPS, App},
        index::{Indexer, OPEN, RECENT, Watchlist, survey},
        totals,
    },
    gateway::{self, archive::Archive},
    history::{
        self,
        write::queue::{PROGRESS, Progress, Search},
    },
    infra::{paths::Paths, signal::Signal},
};
use anyhow::{Context, Result, ensure};
use notify::{EventKind, event::ModifyKind};
use rusqlite::Connection;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicI64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, serde::Serialize, Default)]
#[serde(rename_all = "lowercase")]
enum Phase {
    #[default]
    Idle,
    Queued,
    Discovering,
    Indexing,
    Complete,
    Interrupted,
}

#[derive(Clone, Default, PartialEq, serde::Serialize)]
pub(super) struct Calibration {
    phase: Phase,
    found: usize,
    checked: usize,
    changed: usize,
    failures: i64,
    app: String,
    stamp: i64,
}

impl Calibration {
    pub(super) fn queued() -> Self {
        Self {
            phase: Phase::Queued,
            ..Default::default()
        }
    }

    fn started() -> Self {
        Self {
            phase: Phase::Discovering,
            ..Default::default()
        }
    }

    pub(super) fn running(&self) -> bool {
        matches!(
            self.phase,
            Phase::Queued | Phase::Discovering | Phase::Indexing
        )
    }

    pub(super) fn follow(&mut self, progress: &Progress) {
        self.phase = match progress.failures {
            Some(failures) => {
                self.failures = failures;
                Phase::Complete
            }
            None => Phase::Indexing,
        };
        self.found = progress.found;
        self.changed = progress.changed;
        self.checked = progress.found.saturating_sub(progress.left);
        self.app = progress.app.map_or("", App::label).to_owned();
        self.stamp = chrono::Utc::now().timestamp_millis();
    }

    pub(super) fn interrupt(&mut self) {
        if self.running() {
            self.phase = Phase::Interrupted;
        }
    }

    fn publish(&mut self, host: &Host) {
        self.stamp = chrono::Utc::now().timestamp_millis();
        host.calibration(|state| *state = self.clone());
    }
}

/// Reads new logs and returns how many events they had.
pub(super) fn once(paths: &Paths, full: bool) -> Result<usize> {
    let lease = history::Folder::new(&paths.state)?.claim()?;
    let lease = lease.context("Quit agentsDash before a manual import")?;
    let mut index = Indexer::history(paths, history::open_with(paths, lease)?)?;
    let (_, events) = index.scan(&mut Archive::default(), full)?;
    // The writer of the resident process does this between its tasks. Here nobody would.
    totals::settle(&index.writer.db, chrono::Utc::now().timestamp_millis())?;
    Ok(events)
}

/// How often the collector says that it is alive, and looks for the first folder of a client.
const BEAT: Duration = Duration::from_secs(2);
const SEARCH: Duration = Duration::from_secs(10 * 60);
/// How often new folders are looked for. When a folder cannot be watched, the search happens this often
/// too.
const MINUTE: Duration = Duration::from_secs(60);

/// A log that has changed. None wakes the collector to look at its `Run` and at lost notifications.
type Notice = Option<(PathBuf, App)>;

/// One stretch of collection, from start or resume to pause or quit.
pub(super) struct Run {
    pub gateway: Arc<Signal>,
    pub beat: AtomicI64,
    stopped: AtomicBool,
    calibrate: AtomicBool,
    notices: SyncSender<Notice>,
}

impl Run {
    pub(super) fn new() -> (Self, Receiver<Notice>) {
        let (notices, receiver) = mpsc::sync_channel(4096);
        let run = Self {
            gateway: Arc::default(),
            beat: AtomicI64::default(),
            stopped: AtomicBool::default(),
            calibrate: AtomicBool::default(),
            notices,
        };
        (run, receiver)
    }

    // A full queue keeps the collector awake without this.
    fn wake(&self) {
        let _ = self.notices.try_send(None);
    }

    pub(super) fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.wake();
        self.gateway.stop();
    }

    pub(super) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    pub(super) fn calibrate(&self) {
        self.calibrate.store(true, Ordering::Relaxed);
        self.wake();
    }
}

struct Gateway<'a> {
    run: &'a Run,
    task: Option<JoinHandle<()>>,
}

impl Drop for Gateway<'_> {
    fn drop(&mut self) {
        self.run.gateway.stop();
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

struct Reading<'a>(&'a history::write::queue::Queue);
impl Drop for Reading<'_> {
    fn drop(&mut self) {
        self.0.end();
    }
}

pub(super) fn run(
    host: &Host,
    run: &Run,
    notices: Receiver<Notice>,
    changed: impl Fn(&Connection) + Send + 'static,
) -> Result<()> {
    let paths = host.paths();
    let mut progress = Calibration::started();
    progress.publish(host);
    host.history.begin(env!("CARGO_PKG_VERSION"))?;
    let _reading = Reading(&host.history);
    let _gateway = Gateway {
        run,
        task: Some(gateway::start(
            paths.clone(),
            super::links::resolve,
            run.gateway.clone(),
            changed,
        )?),
    };
    let lost = Arc::new(AtomicBool::new(false));
    let failed = Arc::new(AtomicBool::new(false));
    // Filter unrelated activity before it can fill the queue or delay calibration.
    // Ingestion still checks every path component immediately before opening the file.
    let roots: Vec<_> = APPS
        .into_iter()
        .flat_map(|app| paths.roots(app).into_iter().map(move |root| (app, root)))
        .collect();
    let mut folders = Folders::new(paths, || {
        let flag = lost.clone();
        let failed = failed.clone();
        let send = run.notices.clone();
        let roots = roots.clone();
        notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            if let Ok(e) = e {
                if e.need_rescan() {
                    flag.store(true, Ordering::Relaxed);
                }
                let moved = matches!(e.kind, EventKind::Modify(ModifyKind::Name(_)));
                for path in e.paths {
                    // Nobody names the logs in a folder that moved here.
                    if moved && path.is_dir() {
                        flag.store(true, Ordering::Relaxed);
                    }
                    if let Some((app, _)) = roots.iter().find(|(app, root)| {
                        path.strip_prefix(root).is_ok_and(|rel| app.accepts(rel))
                    }) && send.try_send(Some((path, *app))).is_err()
                    {
                        flag.store(true, Ordering::Relaxed);
                    }
                }
            } else if !failed.swap(true, Ordering::Relaxed) {
                flag.store(true, Ordering::Relaxed)
            }
            if flag.load(Ordering::Relaxed) {
                let _ = send.try_send(None);
            }
        })
    });
    let mut last = Instant::now();
    let mut tidied = Instant::now();
    let mut open = Watchlist::new(paths, OPEN);
    let mut recent = Watchlist::new(paths, RECENT);
    let mut initial = true;
    let mut checked = Instant::now();
    while !run.stopped() {
        host.beat(run);
        let beaten = Instant::now();
        ensure!(
            !host.history.failed(),
            "The history cannot be written. Quit agentsDash and open it again."
        );
        let requested = run.calibrate.swap(false, Ordering::Relaxed);
        let maintenance = tidied.elapsed() >= MINUTE;
        // Before any source exists, use the regular heartbeat to find the first one. Only
        // check the approved roots, without scanning the home directory or waking more often.
        let first = folders.empty() && checked.elapsed() >= BEAT * 2;
        if initial || maintenance || requested || first {
            checked = Instant::now();
            if failed.swap(false, Ordering::Relaxed) {
                folders.reset();
                lost.store(true, Ordering::Relaxed);
            }
            if folders.check() && !initial && !requested {
                lost.store(true, Ordering::Relaxed);
            }
        }
        if maintenance {
            tidied = Instant::now();
        }
        let every = if folders.unwatched.is_empty() {
            SEARCH
        } else {
            MINUTE
        };
        let shown = initial || requested;
        if shown || last.elapsed() >= every || lost.swap(false, Ordering::Relaxed) {
            if requested && !initial {
                progress = Calibration::started();
                progress.publish(host);
            }
            let mut published = Instant::now();
            let inventory = survey(paths, &folders.unwatched, true, |app, found| {
                if shown && published.elapsed() >= PROGRESS {
                    progress.app = app.label().to_owned();
                    progress.found = found;
                    progress.publish(host);
                    published = Instant::now();
                }
            })?;
            open.fill(&inventory.found);
            recent.fill(&inventory.found);
            let search = Search {
                calibration: requested,
                shown,
            };
            host.history.scan(search, inventory);
            last = Instant::now();
            initial = false;
        }
        let next = [open.due(), recent.due(), Some(last + every)];
        let next =
            (next.into_iter().flatten()).fold((beaten + BEAT).min(tidied + MINUTE), Ord::min);
        let mut changes = HashMap::new();
        if let Ok(Some(first)) =
            notices.recv_timeout(next.saturating_duration_since(Instant::now()))
        {
            std::thread::sleep(Duration::from_millis(90));
            changes.extend([first]);
            changes.extend(notices.try_iter().take(4096).flatten());
            for (path, app) in &changes {
                open.add(*app, path);
                recent.add(*app, path);
            }
        }
        // A look at the open logs also joins each beat, so that both need one wakeup.
        if open.is_due() || beaten.elapsed() >= BEAT {
            changes.extend(open.look());
        }
        if recent.is_due() {
            let news = recent.look();
            // An old session that goes on is open again.
            for (path, app) in &news {
                open.add(*app, path);
            }
            changes.extend(news);
        }
        for (path, app) in changes {
            host.history.index(app, path);
        }
    }
    Ok(())
}
