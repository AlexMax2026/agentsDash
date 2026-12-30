//! The resident process. Collection, the gateway and the evaluation schedule are threads
//! with one owner and one lifetime, so nothing can keep running after it ends.
//!
//! ```text
//! menu bar app (ffi) ─┐                 ┌─ collector ── gateway
//! dashboard window ───┼─ Client ─ Host ─┼─ sessions that need the user
//! agentsdash host OP ─┘   (socket)      ├─ evaluation schedule
//!                                       ├─ limits of the subscriptions
//!                                       ├─ comparison with the clients' own totals
//!                                       └─ connection with the other computers
//! ```
mod client;
mod combined;
#[cfg(target_os = "macos")]
mod ffi;
mod personal;
mod place;
mod sessions;
#[cfg(target_os = "macos")]
mod socket;

use super::{
    collector::{self, Calibration, Run},
    compare::{self, Comparison},
    limits,
};
use crate::{
    activity::{reports::coverage::Resident, totals::Found},
    eval, gateway,
    history::{Folder, Lease, write::queue::News},
    infra::{now, paths::Paths, platform, signal::Signal},
};
use anyhow::{Context, Result, bail, ensure};
use client::Client;
use personal::{Present, Settings};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sessions::Sessions;
use std::{
    collections::VecDeque,
    panic::{self, AssertUnwindSafe},
    sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError},
    thread,
    time::{Duration, Instant},
};

pub(super) use personal::{change, marks, sessions_now};
#[cfg(target_os = "macos")]
pub(super) use socket::{ask, status};

// Leave the current file after this. SQLite rolls it back and the next run reads it again.
const GRACE: Duration = Duration::from_secs(3);
const CHECK: Duration = Duration::from_secs(5);
const DELAYED: i64 = 15_000;
/// A page waits so long for the newest statements, and shows the stored ones after that.
const PAGE: Duration = Duration::from_millis(200);
/// The menu bar app measures this Mac every five seconds. This is one hour.
const READINGS: usize = 720;

#[derive(Clone, PartialEq, Serialize)]
struct Collection {
    state: &'static str,
    issue: Option<String>,
}

/// What the user chose to show beside the camera.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Island {
    on: bool,
    shows: Shows,
    /// Open it when a session needs the user.
    opens: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Shows {
    #[default]
    Agents,
    Day,
    Mac,
}

/// The choice, and what became of it. Only the menu bar app can show it.
#[derive(Clone, Default, PartialEq, Serialize)]
struct Notch {
    #[serde(flatten)]
    island: Island,
    status: String,
    /// Counts the requests to show it. macOS starts it only for an app in front, so the menu bar
    /// app never tries on its own.
    asked: u64,
}

/// Everything the menu bar and the window show about the resident process.
#[derive(Clone, PartialEq, Serialize)]
struct State {
    /// Names the bundle this process came from. A run from a terminal has none.
    build: String,
    collection: Collection,
    calibration: Calibration,
    compared: Option<Comparison>,
    history: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    connection: Option<Value>,
    questions: Vec<Value>,
    gateway: Option<Value>,
    evaluating: bool,
    /// Sessions that need the user. None while nothing is known about them.
    attention: Option<u64>,
    #[serde(rename = "attentionByComputer", skip_serializing_if = "Vec::is_empty")]
    attention_by_computer: Vec<Value>,
    island: Notch,
    ending: bool,
}

struct Core {
    state: State,
    collect: bool,
    failure: Option<String>,
    /// Why nothing can be stored.
    trouble: Option<String>,
    run: Option<Arc<Run>>,
    /// The user asked for a calibration, and a comparison follows it.
    compare: bool,
    scheduling: bool,
    ending: Option<Instant>,
    clients: Vec<Arc<Client>>,
    /// The last hour of this Mac, oldest first: the time of each and its JSON.
    readings: VecDeque<(i64, String)>,
}

pub(super) struct Host {
    paths: Paths,
    core: Mutex<Core>,
    changed: Condvar,
    schedule: Signal,
    limits: Signal,
    asking: Mutex<Vec<(Arc<Client>, Value)>>,
    comparison: Signal,
    pub(super) history: Arc<crate::history::write::queue::Queue>,
    weak: std::sync::Weak<Self>,
    connection: Mutex<Option<Arc<super::connection::Service>>>,
    sessions: Sessions,
    resources: crate::optimize::Worker,
    /// The menu bar app that runs this process, which can show the island.
    menu: OnceLock<Arc<Client>>,
}

impl Host {
    fn new(paths: Paths, build: String, saved: Settings) -> Arc<Self> {
        Arc::new_cyclic(|weak| Self {
            weak: weak.clone(),
            connection: Mutex::new(None),
            paths,
            core: Mutex::new(Core {
                state: State {
                    build,
                    collection: Collection {
                        state: "starting",
                        issue: None,
                    },
                    calibration: Calibration::default(),
                    compared: None,
                    history: "Starting".into(),
                    connection: None,
                    questions: Vec::new(),
                    gateway: None,
                    evaluating: false,
                    attention: None,
                    attention_by_computer: Vec::new(),
                    island: Notch {
                        island: saved.island,
                        ..Notch::default()
                    },
                    ending: false,
                },
                collect: !saved.paused,
                failure: None,
                trouble: None,
                run: None,
                compare: false,
                scheduling: false,
                ending: None,
                clients: Vec::new(),
                readings: VecDeque::new(),
            }),
            changed: Condvar::new(),
            schedule: Signal::default(),
            limits: Signal::default(),
            asking: Mutex::default(),
            comparison: Signal::default(),
            history: Default::default(),
            sessions: Sessions::default(),
            resources: crate::optimize::Worker::default(),
            menu: OnceLock::new(),
        })
    }

    pub(super) fn paths(&self) -> &Paths {
        &self.paths
    }

    fn core(&self) -> MutexGuard<'_, Core> {
        self.core.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn calibration(&self, change: impl FnOnce(&mut Calibration)) {
        let mut core = self.core();
        core.update(|s| change(&mut s.calibration));
        if core.compare && !core.state.calibration.running() {
            self.comparison.wake();
        }
    }

    fn hear(&self, news: News) {
        let mut core = self.core();
        let trouble = match news {
            News::Progress(progress) => {
                drop(core);
                // One that was interrupted stays so.
                return self.calibration(|state| {
                    if state.running() {
                        state.follow(&progress);
                    }
                });
            }
            News::Read => {
                drop(core);
                return self.sessions.look_soon();
            }
            News::Ready => {
                core.update(|s| {
                    s.questions.retain(|q| q["id"] != "brake");
                    s.history = "Ready".into();
                });
                None
            }
            News::Removals(count) => {
                core.update(|s| {
                    personal::ask_only(&mut s.questions, [super::connection::brake(count)]);
                    s.history = format!("Confirm removals {count}");
                });
                None
            }
            News::BackupFailed(reason) => {
                core.update(|s| s.history = format!("Backup unavailable: {reason}"));
                return;
            }
            News::Waits(reason) => Some(format!("History waits: {reason}")),
            News::Stopped(reason) => Some(format!("History paused: {reason}")),
        };
        core.trouble = trouble;
        let collection = core.condition();
        let history = core.trouble.clone();
        core.update(|s| {
            s.collection = collection;
            s.history = history.unwrap_or_else(|| std::mem::take(&mut s.history));
        });
    }

    fn show_gateway(&self, db: &Connection, active: bool) {
        if let Ok(state) = gateway::admin::state(db, active) {
            self.core().update(|s| s.gateway = Some(state));
        }
    }

    // The gateway reports its own changes. This covers new settings and the time it is not running.
    fn read_gateway(&self) {
        let active = self.core().run.is_some();
        if let Ok(db) = gateway::storage::open(&self.paths) {
            self.show_gateway(&db, active);
        }
    }

    /// Own the index, serve clients and run until asked to quit.
    /// `known` tells whether the settings could be read.
    fn serve(self: &Arc<Self>, known: bool) -> Result<()> {
        let Some(lease) = self.claim()? else {
            return Ok(());
        };
        self.mend(known);
        let host = Arc::downgrade(self);
        let writer = self
            .history
            .start(self.paths.clone(), lease.clone(), move |news| {
                if let Some(host) = host.upgrade() {
                    host.hear(news);
                }
            });
        // Before the connection, which gives a history without a pairing to this machine.
        let placed = place::check(&self.paths, &self.history);
        if writer.is_some()
            && let Err(error) = self.connection("statements", Value::Null)
        {
            self.core()
                .update(|s| s.connection = Some(json!({"problem":error.to_string()})));
        }
        self.read_gateway();
        let _present = Present::new(self);
        #[cfg(target_os = "macos")]
        socket::listen(self)?;
        match placed {
            Ok(()) => self.start_schedule(),
            // Another copy of the folder may pay for the same requests.
            Err(error) => eprintln!(
                "Evaluations wait for the next start, because it is unknown whether this folder was moved: {error:#}"
            ),
        }
        self.start_limits();
        self.start_comparison();
        self.resources.start(self.paths.clone());
        let host = self.clone();
        thread::spawn(move || sessions::run(&host));
        self.supervise();
        let service = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(service);
        self.core().clients.iter().for_each(|c| c.close());
        let limit = Instant::now() + Duration::from_millis(500);
        while !self.core().clients.iter().all(|c| c.finished()) && Instant::now() < limit {
            thread::sleep(Duration::from_millis(5));
        }
        #[cfg(target_os = "macos")]
        socket::remove(&self.paths);
        Ok(())
    }

    // One process may write the history. The newest copy takes over from an earlier one,
    // and waits for a manual import or an older version to finish.
    // Returns nothing if the user quits while waiting.
    fn claim(&self) -> Result<Option<Lease>> {
        let folder = Folder::new(&self.paths.state)?;
        let begun = Instant::now();
        while self.core().ending.is_none() {
            if let Some(lease) = folder.claim()? {
                self.core().update(|s| s.collection.issue = None);
                return Ok(Some(lease));
            }
            // A copy that is listening ends its work first and then closes the connection.
            #[cfg(target_os = "macos")]
            let yielded = ask(&self.paths, "yield", Value::Null).is_ok();
            // The desktop app is one process there. Only a command can hold the lock, and it ends by itself.
            #[cfg(windows)]
            let yielded = false;
            if !yielded {
                thread::sleep(Duration::from_millis(100));
            }
            if begun.elapsed() > Duration::from_secs(2) {
                let issue = "Waiting for another copy or a manual import to finish.";
                if self
                    .core()
                    .update(|s| s.collection.issue = Some(issue.into()))
                {
                    eprintln!("{issue}");
                }
            }
        }
        Ok(None)
    }

    fn supervise(self: &Arc<Self>) {
        let mut core = self.core();
        loop {
            let ending = core.ending.is_some();
            match &core.run {
                Some(run) if !core.collect || ending => run.stop(),
                None if core.collect && !ending => self.start_collector(&mut core),
                _ => (),
            }
            // The menu bar app takes the island down first. Nothing could remove it later.
            let settled = core.run.is_none() && !(core.state.ending && core.state.island.showing());
            if let Some(since) = core.ending
                && !core.scheduling
                && (settled || since.elapsed() >= GRACE)
            {
                return;
            }
            let collection = core.condition();
            let monitoring = matches!(collection.state, "running" | "delayed");
            self.sessions.follow(monitoring);
            if !monitoring {
                self.resources.paused();
            }
            // The end of the app is no stop. Other computers hear a goodbye instead.
            if !ending {
                self.history
                    .collecting(!matches!(collection.state, "paused" | "failed"));
            }
            core.update(|s| s.collection = collection);
            let limit = match (ending, &core.run) {
                (true, _) => Duration::from_millis(200),
                (false, Some(_)) => CHECK,
                (false, None) => Duration::from_secs(3600),
            };
            core = self
                .changed
                .wait_timeout(core, limit)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn start_collector(self: &Arc<Self>, core: &mut Core) {
        let (run, notices) = Run::new();
        let run = Arc::new(run);
        core.failure = None;
        core.run = Some(run.clone());
        let host = self.clone();
        thread::spawn(move || {
            let changed = {
                let host = host.clone();
                move |db: &Connection| host.show_gateway(db, true)
            };
            let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
                collector::run(&host, &run, notices, changed)
            }));
            let failure = match outcome {
                Ok(Ok(())) => None,
                Ok(Err(err)) => Some(err.to_string()),
                Err(_) => Some("The collector stopped unexpectedly.".into()),
            };
            let mut core = host.core();
            core.run = None;
            if let Some(reason) = failure {
                eprintln!("Collector stopped: {reason}");
                // Stay visible and wait for the user instead of failing in a loop.
                core.failure = Some(reason);
                core.collect = false;
            }
            core.update(|s| {
                s.calibration.interrupt();
                s.attention = None;
                s.attention_by_computer.clear();
            });
            host.changed.notify_all();
            drop(core);
            // The other computers go on, and they still count.
            host.sessions.tell();
            host.read_gateway();
        });
    }

    /// The collector is alive. Its first call reports that the index is open, and one after a long
    /// sleep that it goes on.
    pub(super) fn beat(&self, run: &Run) {
        let time = now();
        let last = run.beat.swap(time, std::sync::atomic::Ordering::Relaxed);
        if time - last > DELAYED {
            let _core = self.core();
            self.changed.notify_all();
        }
    }

    fn start_schedule(self: &Arc<Self>) {
        self.core().scheduling = true;
        let host = self.clone();
        thread::spawn(move || {
            // The schedule survives its own errors. A panic must not hold up quitting.
            let _ = panic::catch_unwind(AssertUnwindSafe(|| {
                eval::run(&eval::Worker {
                    paths: &host.paths,
                    history: &host.history,
                    check_dev: super::check_dev,
                    signal: &host.schedule,
                    working: &|busy| {
                        host.core().update(|s| s.evaluating = busy);
                    },
                });
            }));
            host.core().scheduling = false;
            host.changed.notify_all();
        });
    }

    /// Quitting does not wait for this thread. A client that it asked ends with the process.
    fn start_limits(self: &Arc<Self>) {
        let host = self.clone();
        thread::spawn(move || {
            limits::watch(&host.paths, &host.limits, &host.history, || {
                host.core().run.is_some()
            });
        });
    }

    /// Quitting does not wait for this thread either. It only reads, and gives its result to the writer.
    fn start_comparison(self: &Arc<Self>) {
        let host = self.clone();
        thread::spawn(move || {
            let begin = |due| {
                let mut core = host.core();
                core.is_current() && (std::mem::take(&mut core.compare) || due)
            };
            let show = |last| {
                host.core().update(|s| s.compared = last);
            };
            let keep =
                |found: Found| (host.history).wait(move |index| found.save(&index.writer.db));
            compare::watch(&host.paths, &host.comparison, begin, show, keep);
        });
    }

    fn end(&self, core: &mut Core) {
        core.ending.get_or_insert_with(Instant::now);
        self.schedule.stop();
        self.limits.stop();
        self.comparison.stop();
        self.resources.stop();
        self.changed.notify_all();
    }

    fn collect(&self, on: bool) -> Result<MutexGuard<'_, Core>> {
        let mut core = self.core();
        ensure!(core.ending.is_none(), "agentsDash is quitting.");
        core.collect = on;
        core.failure = None;
        self.changed.notify_all();
        drop(core);
        self.save_paused(!on)?;
        Ok(self.core())
    }

    fn connection(&self, op: &str, data: Value) -> Result<Value> {
        let service = {
            let mut current = self
                .connection
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if current.is_none() {
                if op == "watched" || op == "cancel" {
                    return Ok(Value::Null);
                }
                let host = self.weak.clone();
                let changed = Arc::new(move |mut value: Value| {
                    if let Some(host) = host.upgrade() {
                        // Raw replication cursors are for the developer command only.
                        if let Some(object) = value.as_object_mut() {
                            object.remove("books");
                        }
                        let mut needs = false;
                        host.core().update(|s| {
                            if let Some(pending) = value["questions"].as_array() {
                                personal::ask_only(&mut s.questions, pending.iter().cloned());
                            }
                            let before = s.connection.as_ref().map(|c| &c["attention"]);
                            needs = before.unwrap_or(&json!([])) != &value["attention"];
                            s.connection = Some(value);
                        });
                        host.heed_marks();
                        // A session on another computer needs the user, or not any more.
                        if needs {
                            host.sessions.look();
                        }
                    }
                });
                let service = super::connection::Service::attach(
                    self.paths.clone(),
                    self.history.clone(),
                    changed,
                )?;
                let host = self.weak.clone();
                service.live().follow(Box::new(move || {
                    if let Some(host) = host.upgrade() {
                        host.sessions.tell();
                    }
                }));
                *current = Some(Arc::new(service));
            }
            current
                .as_ref()
                .context("Computer service unavailable")?
                .clone()
        };
        let mut result = service.command(op, data)?;
        if op == "statements" {
            if let Some(fields) = result.as_object_mut() {
                fields.remove("books");
            }
            self.core().update(|state| {
                state.connection = Some(result.clone());
                if let Some(questions) = result["questions"].as_array() {
                    personal::ask_only(&mut state.questions, questions.iter().cloned());
                }
            });
        }
        Ok(result)
    }

    /// What a page asks before it says how complete its numbers are. It waits for nothing else.
    fn coverage(&self) -> Result<Value> {
        let service = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match service {
            Some(service) => service.within(PAGE, "statements", Value::Null),
            None => Ok(json!({"problems":super::connection::problems(&self.history)})),
        }
    }

    fn handle(&self, client: &Client, op: &str, data: Value) -> Result<Value> {
        if op == "coverage" {
            return self.coverage();
        }
        // The page of Monitor. It asks for the sessions of all computers itself.
        if op == "now" && data.get("minutes").is_some() {
            let page = sessions::helper(&self.paths, "live", &serde_json::to_string(&data)?)?;
            return Ok(serde_json::from_str(&page)?);
        }
        if op == "now" {
            return Ok(json!(self.now()?));
        }
        if personal::answers(op, &data) {
            self.heard(&data);
            return Ok(json!({}));
        }
        if let Some(command) = op.strip_prefix("link-") {
            return self.connection(command, data);
        }
        if matches!(op, "watched" | "statements") {
            return self.connection(op, data);
        }
        match op {
            // A window that vanishes without saying so takes monitoring with it.
            "window" => {
                client.follow(true);
                let _ = self.connection("watched", json!({"page":true}));
            }
            "closing" => {
                client.follow(false);
                let _ = self.connection("watched", json!({"page":false}));
            }
            "done" | "undone" | "set-price" | "price-lists" | "optimize" | "evaluation" => {
                return self.choose(op, data);
            }
            "reading" => {
                let time = data["time"].as_i64().context("A reading needs its time.")?;
                let mut core = self.core();
                core.readings.push_back((time, data.to_string()));
                if core.readings.len() > READINGS {
                    core.readings.pop_front();
                }
            }
            "island" => {
                let ask = data["ask"] == true;
                let choice: Island = serde_json::from_value(data)?;
                self.save_island(&choice)?;
                let mut core = self.core();
                if ask || choice.on && !core.state.island.island.on {
                    self.sessions.look();
                }
                core.update(|s| {
                    s.island.island = choice;
                    s.island.asked += u64::from(ask);
                });
            }
            "island-status" => {
                let status = data["status"].as_str().unwrap_or("").to_owned();
                self.core().update(|s| s.island.status = status);
                self.changed.notify_all();
            }
            "pause" => {
                let mut core = self.collect(false)?;
                let collection = core.condition();
                core.update(|s| s.collection = collection);
            }
            "resume" | "calibrate" => {
                let mut core = self.collect(true)?;
                if op == "calibrate" {
                    core.compare = true;
                    if !core.state.calibration.running() {
                        // A new run begins with a full pass of its own.
                        if let Some(run) = &core.run {
                            run.calibrate();
                        }
                        core.update(|s| s.calibration = Calibration::queued());
                    }
                }
                let collection = core.condition();
                core.update(|s| s.collection = collection);
            }
            "configure" | "decide" | "clear" => {
                let result = super::admin(&self.paths, op, data)?;
                self.read_gateway();
                if let Some(run) = &self.core().run {
                    run.gateway.wake();
                }
                return Ok(result);
            }
            "quit" => {
                if data["now"] == true {
                    platform::exit();
                }
                let mut core = self.core();
                self.end(&mut core);
                core.update(|s| s.ending = true);
            }
            "yield" => {
                eprintln!("Another copy of agentsDash took over.");
                let service = self
                    .connection
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                if let Some(service) = service {
                    service.restarting();
                }
                self.end(&mut self.core());
            }
            _ => {
                let Some(op) = op.strip_suffix("-evaluation") else {
                    bail!("Unknown request.");
                };
                ensure!(self.core().ending.is_none(), "agentsDash is quitting.");
                let result =
                    eval::schedule(&self.paths, &self.history, op, &data, super::check_dev)?;
                self.schedule.wake();
                return Ok(result);
            }
        }
        Ok(json!({}))
    }

    fn readings_after(&self, after: i64) -> String {
        let core = self.core();
        let new = core.readings.iter().filter(|(time, _)| *time > after);
        let texts: Vec<&str> = new.map(|(_, reading)| reading.as_str()).collect();
        format!(r#"{{"readings":[{}]}}"#, texts.join(","))
    }

    /// A client may need to refresh its sign-in. Share the result across
    /// windows without blocking control messages on their sockets.
    fn ask_limits(self: &Arc<Self>, client: &Arc<Client>, id: Value) {
        let mut waiting = self.asking.lock().unwrap_or_else(PoisonError::into_inner);
        if waiting.len() >= 32 {
            drop(waiting);
            client.reply(json!({"id":id,"error":"Too many pending limit requests"}).to_string());
            return;
        }
        waiting.push((client.clone(), id));
        if waiting.len() != 1 {
            return;
        }
        drop(waiting);
        let host = self.clone();
        thread::spawn(move || {
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                limits::visible(&host.paths, &host.history)
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("Could not refresh limits")));
            let waiting =
                std::mem::take(&mut *host.asking.lock().unwrap_or_else(PoisonError::into_inner));
            for (client, id) in waiting {
                let reply = match &result {
                    Ok(()) => json!({"id":id,"result":{}}),
                    Err(error) => json!({"id":id,"error":error.to_string()}),
                };
                client.reply(reply.to_string());
            }
        });
    }

    fn receive(self: &Arc<Self>, client: &Arc<Client>, line: &str) {
        let reply = match serde_json::from_str::<Value>(line) {
            Ok(mut request) => {
                let data = request["data"].take();
                let op = request["op"].as_str().unwrap_or("");
                if op == "ask-limits" {
                    self.ask_limits(client, request["id"].take());
                    return;
                }
                // The readings are JSON already.
                let result = match op {
                    "mac" => Ok(self.readings_after(data["after"].as_i64().unwrap_or(0))),
                    _ => self
                        .handle(client, op, data)
                        .map(|result| result.to_string()),
                };
                match result {
                    Ok(result) => format!(r#"{{"id":{},"result":{result}}}"#, request["id"]),
                    Err(err) => json!({"id":request["id"],"error":err.to_string()}).to_string(),
                }
            }
            Err(_) => json!({"id":null,"error":"Invalid request."}).to_string(),
        };
        client.reply(reply);
    }

    fn attach(&self, write: impl FnMut(&str) -> bool + Send + 'static) -> Arc<Client> {
        let client = Client::start(write);
        let mut core = self.core();
        client.show(core.state.line());
        core.clients.push(client.clone());
        client
    }

    #[cfg(target_os = "macos")]
    fn detach(&self, client: &Arc<Client>) {
        client.close();
        let mut core = self.core();
        core.clients.retain(|c| !Arc::ptr_eq(c, client));
        if client.followed() && core.ending.is_none() {
            platform::exit();
        }
    }
}

impl Notch {
    fn showing(&self) -> bool {
        self.status == "showing"
    }
}

impl State {
    fn line(&self) -> String {
        json!({"state":self}).to_string()
    }
}

impl Core {
    fn update(&mut self, change: impl FnOnce(&mut State)) -> bool {
        let before = self.state.clone();
        change(&mut self.state);
        if self.state == before {
            return false;
        }
        let line = self.state.line();
        for client in &self.clients {
            client.show(line.clone());
        }
        true
    }

    /// Whether the store has everything that the logs have.
    fn is_current(&self) -> bool {
        self.condition().state == "running"
            && self.trouble.is_none()
            && !self.state.calibration.running()
    }

    fn condition(&self) -> Collection {
        let state = match &self.run {
            Some(_) if !self.collect || self.ending.is_some() => "stopping",
            Some(run) => match run.beat.load(std::sync::atomic::Ordering::Relaxed) {
                _ if run.stopped() => "starting",
                0 => "starting",
                beat if now() - beat > DELAYED => "delayed",
                _ => "running",
            },
            None if self.failure.is_some() => "failed",
            None if self.collect && self.ending.is_none() => "starting",
            None => "paused",
        };
        Collection {
            state,
            // The first says why, and the second what to do.
            issue: match (&self.trouble, &self.failure) {
                (Some(trouble), Some(failure)) => {
                    Some(format!("{}. {failure}", trouble.trim_end_matches('.')))
                }
                (trouble, failure) => trouble.clone().or_else(|| failure.clone()),
            },
        }
    }
}

/// Run a desktop host on its own thread. Native front ends exchange the same JSON lines
/// directly, without starting a CLI for every status change.
pub fn run_desktop(
    paths: Paths,
    build: String,
    inbox: std::sync::mpsc::Receiver<String>,
    write: impl FnMut(&str) -> bool + Send + 'static,
) -> Result<()> {
    let choices = personal::settings(&paths);
    let known = choices.is_ok();
    let host = Host::new(paths, build, choices.unwrap_or_default());
    #[cfg(windows)]
    {
        *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Arc::downgrade(&host);
    }
    let client = host.attach(write);
    let _ = host.menu.set(client.clone());
    let reader = host.clone();
    thread::spawn(move || {
        for line in inbox {
            reader.receive(&client, &line);
        }
    });
    host.serve(known)
}

/// The pages of the Windows app run in this process, and there is no socket.
#[cfg(windows)]
static RUNNING: Mutex<std::sync::Weak<Host>> = Mutex::new(std::sync::Weak::new());

/// The newest statements about every history. None when no resident process runs, and nothing in
/// particular when it is busy.
pub(super) fn resident(paths: &Paths) -> Option<Resident> {
    #[cfg(target_os = "macos")]
    let answer = socket::ask_within(paths, "coverage", PAGE)?;
    #[cfg(windows)]
    let answer = {
        let running = RUNNING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .upgrade();
        let host = running.filter(|host| host.paths.state == paths.state)?;
        host.coverage()
    };
    let known = answer.and_then(|answer| Ok(serde_json::from_value(answer)?));
    Some(known.unwrap_or_default())
}

/// Collect in the foreground, without the menu bar app, until interrupted or told to quit.
pub(super) fn watch(paths: Paths) -> Result<()> {
    let choices = Settings {
        paused: false,
        ..personal::settings(&paths).unwrap_or_default()
    };
    // It collects in spite of a pause, so it needs no second look at the settings.
    Host::new(paths, String::new(), choices).serve(true)?;
    // The collector may still hold a file it was told to leave.
    platform::exit()
}
