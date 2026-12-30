//! The resident monitor owns sleep prevention. A foreground query must never
//! acquire a sleep assertion or start another scheduler.
use super::{
    Gate, Locks, SETTINGS, Saved, Source, Store, answer, cleanup, collect, os,
    processes::{Entry, Report},
    seconds,
};
use crate::infra::{paths::Paths, signal::Signal};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Preferences {
    pub wake: String,
    ac_only: bool,
    display_sleep: bool,
    grace: i64,
    pub duration: i64,
    pub background: bool,
    interval: i64,
    post_task: bool,
    idle: i64,
    browsers: bool,
    devices: bool,
    alerts: bool,
    threshold: u64,
    disk: u64,
    pressure: String,
    commit: u64,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            wake: "off".into(),
            ac_only: true,
            display_sleep: true,
            grace: 5,
            duration: 30,
            background: false,
            interval: 10,
            post_task: true,
            idle: 30,
            browsers: false,
            devices: false,
            alerts: true,
            threshold: 2,
            disk: 50,
            pressure: "Warning".into(),
            commit: 90,
        }
    }
}
impl Preferences {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            matches!(self.wake.as_str(), "off" | "auto" | "timer" | "until")
                && matches!(self.duration, 30 | 60 | 120)
                && matches!(self.grace, 0 | 2 | 5 | 10 | 15)
                && matches!(self.interval, 5 | 10 | 15 | 30 | 60)
                && matches!(self.idle, 15 | 30 | 60 | 120)
                && matches!(self.threshold, 1 | 2 | 4 | 8 | 16)
                && matches!(self.disk, 20 | 40 | 50 | 60 | 80 | 100)
                && matches!(self.pressure.as_str(), "Warning" | "Critical")
                && matches!(self.commit, 70 | 80 | 85 | 90 | 95)
                && (!cfg!(windows) || !self.devices),
            "Unsupported resource setting"
        );
        Ok(())
    }

    pub fn matches(&self, r: &Entry) -> bool {
        self.background
            && r.kind == "ready"
            && !r.personal
            && r.idle.is_some_and(|v| v >= self.idle)
            && ((self.browsers && r.category == "browser")
                || (self.devices && r.category == "device" && cfg!(target_os = "macos")))
    }
    pub fn eligible(&self, report: &Report) -> Vec<String> {
        report
            .rows
            .iter()
            .filter(|r| self.matches(r))
            .map(|r| r.id.clone())
            .collect()
    }
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Status {
    working: usize,
    plugged: Option<bool>,
    awake: bool,
    wake_label: String,
    pressure: Option<String>,
    commit: Option<u64>,
    alerts: Vec<String>,
    remaining: i64,
    last_check: i64,
}

impl Saved {
    pub fn live_status(&self) -> Status {
        let mut status = self.status.clone();
        if !(0..=65).contains(&(seconds() - self.heartbeat)) {
            status.awake = false;
            status.working = 0;
            status.remaining = 0;
            status.wake_label = if self.prefs.wake == "off" {
                "Off"
            } else {
                "Waiting for the resident monitor"
            }
            .into();
        }
        status
    }

    pub fn update_readings(&mut self, report: &Report) {
        self.status.pressure = report.pressure.clone();
        self.status.commit = report.commit;
        self.status.last_check = report.scanned;
        self.refresh_alerts(report);
    }

    pub fn refresh_alerts(&mut self, report: &Report) {
        let p = &self.prefs;
        let mut alerts = Vec::new();
        let ready: u64 = report
            .rows
            .iter()
            .filter(|r| r.kind == "ready")
            .map(|r| r.mb)
            .sum();
        if p.alerts {
            if report.disk_free.is_some_and(|free| free < p.disk * 1000) {
                alerts.push(format!("Less than {} GB free on disk", p.disk));
            }
            if self
                .status
                .pressure
                .as_ref()
                .is_some_and(|v| v == "Critical" || *v == p.pressure)
            {
                alerts.push("Elevated memory pressure".into());
            }
            if self.status.commit.is_some_and(|v| v >= p.commit) {
                alerts.push("High committed memory".into());
            }
            if ready > p.threshold * 1000 {
                alerts.push(format!("Over {} GB in ready processes", p.threshold));
            }
        }
        if !alerts.is_empty() && alerts != self.status.alerts {
            self.record("Resource alert", &alerts.join(" · "));
        }
        self.status.alerts = alerts;
    }
}

#[derive(Default)]
struct Activity {
    // Only compare identities in memory. Raw session identifiers never go to the settings file.
    tasks: Option<HashSet<(String, String)>>,
    seen: i64,
    finished: bool,
}
impl Activity {
    fn replace(&mut self, next: Option<HashSet<(String, String)>>, at: i64) -> bool {
        let changed = self.tasks != next;
        if let (Some(old), Some(new)) = (&self.tasks, &next) {
            self.finished |= old.iter().any(|key| !new.contains(key));
        }
        self.seen = at;
        self.tasks = next;
        changed
    }
}

#[derive(Default, Clone)]
pub(crate) struct Worker {
    signal: Arc<Signal>,
    observed: Arc<Mutex<Activity>>,
    scanning: Arc<AtomicBool>,
    locks: Arc<Locks>,
}

impl Worker {
    pub fn start(&self, paths: Paths) {
        let worker = self.clone();
        thread::spawn(move || {
            let mut session = Session::default();
            let mut previous = String::new();
            while !worker.signal.stopped() {
                let delay = match worker.tick(&paths, &mut session) {
                    Ok(delay) => {
                        previous.clear();
                        delay
                    }
                    Err(error) => {
                        session.awake.set(false, true);
                        let message = error.to_string();
                        if message != previous {
                            eprintln!("Resource checks: {message}");
                            previous = message;
                        }
                        5
                    }
                };
                worker.signal.wait(Duration::from_secs(delay));
            }
        });
    }
    pub fn stop(&self) {
        self.signal.stop();
    }
    /// Look at the settings now. Nothing else tells when they change.
    pub fn wake(&self) {
        self.signal.wake();
    }
    pub fn command(&self, paths: &Paths, payload: &str) -> Result<serde_json::Value> {
        answer(&Store::new(paths, &self.locks), payload)
    }
    pub fn observe<'a>(&self, working: Option<impl Iterator<Item = (&'a String, &'a String)>>) {
        let next = working.map(|items| items.map(|(a, t)| (a.clone(), t.clone())).collect());
        if self
            .observed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(next, seconds())
        {
            self.signal.wake();
        }
    }
    pub fn paused(&self) {
        self.observe(None::<std::iter::Empty<(&String, &String)>>);
    }

    pub(super) fn unattended(&self) -> bool {
        let seen = self.observed.lock().unwrap_or_else(PoisonError::into_inner);
        !self.signal.stopped()
            && (0..=45).contains(&(seconds() - seen.seen))
            && seen.tasks.as_ref().is_some_and(HashSet::is_empty)
    }

    fn tick(&self, paths: &Paths, session: &mut Session) -> Result<u64> {
        let store = &Store::new(paths, &self.locks);
        // Nothing to do before the user has chosen or scanned anything.
        if store.read::<serde::de::IgnoredAny>(SETTINGS)?.is_none() {
            if session.enabled {
                session.awake.set(false, true);
                session.enabled = false;
            }
            self.observed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .finished = false;
            session.schedule.pending = None;
            session.last_working = None;
            return Ok(3600);
        }
        let now = seconds();
        // Do not run a power source query under either the state or scan lock.
        if session.power_check == 0 || now - session.power_check >= 30 || now < session.power_check
        {
            session.power_check = now;
            session.plugged = os::plugged();
        }
        let guard = store.lock(Gate::State);
        let mut saved = Saved::read(store)?;
        let at = seconds();
        let (working, finished) = {
            let mut observed = self.observed.lock().unwrap_or_else(PoisonError::into_inner);
            let working = observed
                .tasks
                .as_ref()
                .filter(|_| (0..=45).contains(&(at - observed.seen)))
                .map(HashSet::len);
            (working, std::mem::take(&mut observed.finished))
        };
        let before = saved.status.clone();
        saved.status.plugged = session.plugged;
        let (requested, label, remaining) = session.mode(&saved, working, at);
        let p = &saved.prefs;
        let active = if requested || session.enabled {
            session.awake.set(requested, p.display_sleep)
        } else {
            false
        };
        session.enabled = active;
        saved.status.working = working.unwrap_or_default();
        saved.status.awake = active;
        saved.status.remaining = remaining;
        saved.status.wake_label = if requested != active {
            "Power request failed"
        } else {
            label
        }
        .into();
        let enabled = p.background || p.wake != "off";
        let due = session.schedule.due(
            &saved,
            working,
            finished,
            at,
            self.scanning.load(Ordering::Acquire),
        );
        if due.is_some() {
            saved.last_background = at;
        }
        let heartbeat = enabled || saved.status.working > 0;
        if due.is_some()
            || saved.status != before
            || (heartbeat && !(0..45).contains(&(at - saved.heartbeat)))
            || saved.heartbeat == 0
        {
            saved.heartbeat = at;
            saved.store(store)?;
        }
        drop(guard);
        if let Some(post_task) = due
            && !self.signal.stopped()
        {
            self.launch(paths.clone(), post_task)?;
        }
        // Only active timers need frequent precision. Observed task changes
        // and requests of the pages wake us immediately.
        let mut delay = 3600;
        if heartbeat {
            delay = delay.min(saved.heartbeat + 45 - at);
        }
        if enabled {
            delay = delay.min(session.power_check + 30 - at);
        }
        if saved.prefs.background && !self.scanning.load(Ordering::Acquire) {
            delay = delay.min(saved.last_background + saved.prefs.interval * 60 - at);
        }
        if session.schedule.pending.is_some()
            || requested
            || active
            || remaining > 0
            || (saved.prefs.wake != "off" && saved.status.working > 0)
        {
            delay = delay.min(5);
        }
        Ok(delay.clamp(1, 3600) as u64)
    }

    fn launch(&self, paths: Paths, post_task: bool) -> Result<()> {
        self.scanning.store(true, Ordering::Release);
        let worker = self.clone();
        let run = thread::Builder::new()
            .name("resource-scan".into())
            .spawn(move || {
                if let Err(error) = worker.background(&paths, post_task)
                    && let Err(e) = worker.record_error(&paths, &error.to_string())
                {
                    eprintln!("Resource history: {e}");
                }
                worker.scanning.store(false, Ordering::Release);
                worker.signal.wake();
            });
        if let Err(error) = run {
            self.scanning.store(false, Ordering::Release);
            return Err(error.into());
        }
        Ok(())
    }

    fn background(&self, paths: &Paths, post_task: bool) -> Result<()> {
        let store = &Store::new(paths, &self.locks);
        let _scan = store.lock(Gate::Scan);
        let prefs = Saved::read(store)?.prefs;
        if self.signal.stopped() || !prefs.background || (post_task && !prefs.post_task) {
            return Ok(());
        }
        let (saved, sample) = collect(store, false)?;
        if post_task && saved.prefs.background && saved.prefs.post_task {
            let n = sample
                .report
                .rows
                .iter()
                .filter(|r| r.kind == "ready")
                .count();
            let _lock = store.lock(Gate::State);
            let mut current = Saved::read(store)?;
            current.record(
                "Post-task review",
                &format!("Monitored tasks finished. {n} groups ready for review."),
            );
            current.store(store)?;
        }
        if self.unattended() {
            let mut ids = saved.prefs.eligible(&sample.report);
            // Keep one automatic pass bounded. Later checks reassess the rest.
            ids.truncate(16);
            if !ids.is_empty() {
                cleanup(store, &sample, &ids, Source::Automatic(self))?;
                collect(store, false)?;
            }
        }
        Ok(())
    }

    fn record_error(&self, paths: &Paths, message: &str) -> Result<()> {
        let store = &Store::new(paths, &self.locks);
        let _lock = store.lock(Gate::State);
        let mut saved = Saved::read(store)?;
        saved.record("Background check failed", message);
        saved.last_background = seconds();
        saved.store(store)
    }
}

#[derive(Default)]
struct Schedule {
    pending: Option<i64>,
    started: Option<i64>,
}

impl Schedule {
    fn due(
        &mut self,
        saved: &Saved,
        working: Option<usize>,
        finished: bool,
        at: i64,
        busy: bool,
    ) -> Option<bool> {
        let p = &saved.prefs;
        if !p.background || !p.post_task {
            self.pending = None;
        } else if finished {
            self.pending.get_or_insert(at);
        }
        if !p.background || busy {
            return None;
        }
        let elapsed = at - saved.last_background;
        let periodic = elapsed < 0 || elapsed >= p.interval * 60;
        // Keep the final review of a burst, and bound latency for a long-running
        // sibling task. A manual refresh never advances this background clock.
        let post = self
            .pending
            .is_some_and(|since| working == Some(0) || !(0..30).contains(&(at - since)));
        if (!periodic && !post)
            || self
                .started
                .is_some_and(|last| (0..30).contains(&(at - last)))
        {
            return None;
        }
        self.started = Some(at);
        if post {
            self.pending = None;
        }
        Some(post)
    }
}

#[derive(Default)]
struct Session {
    awake: os::Awake,
    enabled: bool,
    power_check: i64,
    plugged: Option<bool>,
    schedule: Schedule,
    last_working: Option<i64>,
}

impl Session {
    fn mode(
        &mut self,
        saved: &Saved,
        working: Option<usize>,
        at: i64,
    ) -> (bool, &'static str, i64) {
        let p = &saved.prefs;
        if working.is_some_and(|n| n > 0) {
            self.last_working = Some(at);
        }
        if p.wake == "off" {
            self.last_working = None;
            return (false, "Off", 0);
        }
        let end = match p.wake.as_str() {
            "timer" => saved.timer_end,
            _ if working.is_none() => {
                self.last_working = None;
                return (false, "Waiting for task activity", 0);
            }
            _ if working != Some(0) => 0,
            "auto" => self.last_working.unwrap_or(0) + p.grace * 60,
            _ => return (false, "Tasks finished", 0),
        };
        if (end != 0 || p.wake == "timer" || working == Some(0)) && end <= at {
            return (
                false,
                if p.wake == "timer" {
                    "Timer ended"
                } else {
                    "Idle"
                },
                0,
            );
        }
        let remaining = (end - at + 59).max(0) / 60;
        if p.ac_only && saved.status.plugged != Some(true) {
            return (
                false,
                if saved.status.plugged.is_none() {
                    "Power source unknown"
                } else {
                    "Paused on battery"
                },
                remaining,
            );
        }
        (
            true,
            if p.wake == "timer" {
                "Timer active"
            } else if remaining > 0 {
                "Finishing grace period"
            } else {
                "Keeping awake"
            },
            remaining,
        )
    }
}
