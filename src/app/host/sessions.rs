//! Counts the sessions that need the user while the collector runs, with or without a window. The
//! island gets the whole report.
//!
//! ```text
//! collector starts, mark, island --- now --+
//! something new in a log ------ within 5 s +-> helper: live -> State.attention -> every client
//! none of these ------------------ in 15 s +     | own       `--> {"live": report} -> menu bar app
//!                                                v records         ^
//!                                         paired computers         | without another look
//! word from another computer, or none for a minute, --- now -------+
//! ```
use super::{
    Host,
    personal::{Marks, marks},
};
#[cfg(not(windows))]
use crate::infra::program;
use crate::{
    activity::reports::{LiveComputer, LiveScope, Record, UsualScope, island},
    app::{prices, week},
    infra::{now, paths::Paths},
};
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    mem,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

const SOON: Duration = Duration::from_secs(5);
/// Time alone makes a step late.
const LATER: Duration = Duration::from_secs(15);
/// Until the past week is measured again after that failed, unless a price changes.
const AGAIN: Duration = Duration::from_secs(300);
/// Until every session of the day is looked at again. In between, those that did nothing for hours are
/// taken to be as they were.
const WHOLE: Duration = Duration::from_secs(600);
/// A helper that never answers would end the counting for good.
#[cfg(not(windows))]
const LIMIT: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Sessions {
    asked: Mutex<Asked>,
    changed: Condvar,
    /// The marks that the last look went by.
    marks: Mutex<Marks>,
    own: Mutex<Own>,
}

/// What the last look found on this computer. Never written to a file.
#[derive(Default)]
struct Own {
    /// The report for the island, with the words.
    report: Option<Value>,
    /// The same sessions and those of the whole day, as other computers may know them.
    records: Vec<Record>,
    seen: Option<i64>,
    collecting: bool,
    /// The last look at the whole day, and the marks it went by.
    whole: Option<(Instant, Marks)>,
}
impl Own {
    /// A look goes back to `since`.
    fn keep(&mut self, records: Vec<Record>, since: i64) {
        let day = now() - LiveScope::MAX_MINUTES * 60_000;
        self.records.retain(|old| (day..since).contains(&old.last));
        self.records.extend(records);
    }
}

#[derive(Default)]
struct Asked {
    /// Without a collector, nothing is known about the sessions.
    on: bool,
    now: bool,
    soon: bool,
    /// Another computer said something, or the collector here has stopped.
    told: bool,
}

#[derive(Debug, PartialEq)]
enum Due {
    Look,
    /// Only tell again what is known of all computers.
    Tell,
}

impl Sessions {
    fn asked(&self) -> MutexGuard<'_, Asked> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the collector runs. A new one starts with a look.
    pub(super) fn follow(&self, on: bool) {
        let mut asked = self.asked();
        if mem::replace(&mut asked.on, on) != on {
            asked.now = on;
            self.changed.notify_one();
        }
    }

    /// The sessions of another computer changed.
    pub(super) fn tell(&self) {
        self.asked().told = true;
        self.changed.notify_one();
    }

    fn own_look(&self) -> MutexGuard<'_, Own> {
        self.own.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// This computer without its name.
    pub(super) fn own(&self) -> LiveComputer {
        let own = self.own_look();
        LiveComputer {
            as_of: own.seen,
            stale: !own.collecting,
            sessions: own.records.clone(),
            ..LiveComputer::default()
        }
    }

    pub(super) fn look(&self) {
        self.asked().now = true;
        self.changed.notify_one();
    }

    /// Whether these are other marks than those of the last look. The next one goes by them.
    pub(super) fn differ(&self, marks: &Marks) -> bool {
        let mut known = self.marks.lock().unwrap_or_else(PoisonError::into_inner);
        let differ = *known != *marks;
        if differ {
            known.clone_from(marks);
        }
        differ
    }

    pub(super) fn look_soon(&self) {
        // Logs can change many times a second.
        if !mem::replace(&mut self.asked().soon, true) {
            self.changed.notify_one();
        }
    }

    /// Returns when something is due. A look is counted from the last one. At `silent` nothing is known
    /// any more about a computer that said nothing since.
    fn wait(&self, last: Instant, silent: Option<Instant>) -> Due {
        let mut asked = self.asked();
        loop {
            let pause = match *asked {
                Asked { on: false, .. } => None,
                Asked { now: true, .. } => Some(Duration::ZERO),
                Asked { soon: true, .. } => Some(SOON),
                _ => Some(LATER),
            };
            let time = Instant::now();
            let look = pause.map(|pause| last + pause);
            if look.is_some_and(|look| look <= time) {
                (asked.now, asked.soon, asked.told) = (false, false, false);
                return Due::Look;
            }
            if mem::take(&mut asked.told) || silent.is_some_and(|silent| silent <= time) {
                return Due::Tell;
            }
            asked = match look.into_iter().chain(silent).min() {
                None => (self.changed.wait(asked)).unwrap_or_else(PoisonError::into_inner),
                Some(next) => {
                    let woken = self.changed.wait_timeout(asked, next - time);
                    woken.unwrap_or_else(PoisonError::into_inner).0
                }
            };
        }
    }
}

/// Never returns. The process ends without waiting for a look, and the helper ends with it.
pub(super) fn run(host: &Host) {
    let mut last = Instant::now();
    let mut problem = String::new();
    let mut tried = None;
    loop {
        let silent = host.linked().and_then(|link| link.live().rest(now()));
        let silent = silent.map(|rest| Instant::now() + rest);
        let result = match host.sessions.wait(last, silent) {
            Due::Look => {
                last = Instant::now();
                look(host).and_then(|()| measure(host, &mut tried))
            }
            Due::Tell => tell(host).map(|()| false),
        };
        if matches!(result, Ok(true)) {
            // Now it is known what is late.
            host.sessions.look();
        }
        let next = result.err().map_or(String::new(), |e| e.to_string());
        if next != problem {
            if !next.is_empty() {
                eprintln!("Will count the sessions again: {next}");
            }
            problem = next;
        }
    }
}

/// When the past week was last measured, and with which prices.
type Tried = (Instant, Option<String>);

/// Measures the past week when that is due, and returns whether it tried.
fn measure(host: &Host, tried: &mut Option<Tried>) -> Result<bool> {
    let paths = &host.paths;
    // The question names every price, so that the dollars are of those that the answer will tell.
    let question = json!({"windows":LiveScope::WINDOWS,"prices":true}).to_string();
    let (question, _) = prices::scope::<serde_json::Value>(paths, &question)?;
    let scope = UsualScope::deserialize(&question)?;
    let asked = (scope.prices.as_ref()).map(|prices| prices.digest().to_owned());
    let soon = |(at, before): &Tried| at.elapsed() < AGAIN && *before == asked;
    if !week::is_old(paths, &scope) || tried.as_ref().is_some_and(soon) {
        return Ok(false);
    }
    *tried = Some((Instant::now(), asked));
    let found = helper(paths, "live-usual", &question.to_string())
        .and_then(|usual| week::keep(&host.history, &scope, &serde_json::from_str(&usual)?));
    if let Err(error) = found {
        eprintln!("Will measure the past week again: {error}");
        let _ = week::assume(paths, &host.history);
    }
    Ok(true)
}

/// The part of the report that the host reads itself.
#[derive(Deserialize)]
struct Report {
    now: i64,
    seen: i64,
    needs: Option<u64>,
}

fn look(host: &Host) -> Result<()> {
    let Some(run) = host.core().run.clone() else {
        return Ok(());
    };
    let marks = marks(&host.paths)?;
    host.sessions.differ(&marks);
    // An older session can only change by a mark.
    let holds = |(at, by): &(Instant, Marks)| at.elapsed() < WHOLE && *by == marks;
    let whole = !host.sessions.own_look().whole.as_ref().is_some_and(holds);
    let minutes = match whole {
        true => LiveScope::MAX_MINUTES,
        false => LiveScope::ISLAND / 60_000,
    };
    let scope = json!({"minutes":15,"bars":false,"island":true,"records":minutes});
    let text = helper(&host.paths, "live", &scope.to_string())?;
    let mut own: Value = serde_json::from_str(&text)?;
    let report = Report::deserialize(&own)?;
    let records = own.as_object_mut().and_then(|own| own.remove("records"));
    let records: Vec<Record> =
        serde_json::from_value(records.context("Missing records of the sessions")?)?;

    let core = host.core();
    // The collector can have stopped meanwhile, and then the count is no longer known.
    let runs = core.run.as_ref().is_some_and(|now| Arc::ptr_eq(now, &run));
    if !runs || run.stopped() {
        return Ok(());
    }
    host.resources.observe(report.needs.map(|_| {
        // A full look also includes sessions older than the island's activity window.
        records
            .iter()
            .filter(|record| record.last >= report.now - LiveScope::ISLAND && record.works())
            .map(|record| (&record.client, &record.session))
    }));
    {
        let mut known = host.sessions.own_look();
        (known.seen, known.collecting) = (Some(report.seen), report.needs.is_some());
        known.keep(records, report.now - minutes * 60_000);
        if whole {
            known.whole = Some((Instant::now(), marks));
        }
        known.report = Some(own);
        if let Some(link) = host.linked() {
            let live = link.live();
            live.publish(report.seen, known.collecting, known.records.clone());
        }
    }
    drop(core);
    tell(host)
}

/// Tells the badge, the menu bar and the island what is known of the sessions of all computers.
fn tell(host: &Host) -> Result<()> {
    let runs = host.core().run.is_some();
    let report = {
        let mut own = host.sessions.own_look();
        if !runs {
            own.collecting = false;
            if let Some(link) = host.linked() {
                link.live().pause();
            }
        }
        own.report.clone()
    };
    let all = host.now()?;
    let mut core = host.core();
    if core.run.is_some() != runs {
        // The next call has more to say.
        return Ok(());
    }
    let (needs, by_computer) = match &all {
        Some(all) => (all.needs().map(|n| n as u64), all.attention_by_computer()),
        None if runs => (
            report.as_ref().and_then(|own| own["needs"].as_u64()),
            Vec::new(),
        ),
        None => return Ok(()),
    };
    core.update(|s| (s.attention, s.attention_by_computer) = (needs, by_computer));
    let Some(mut report) = report.filter(|_| core.state.island.island.on) else {
        return Ok(());
    };
    if let Some(all) = &all {
        if !runs {
            report["active"] = json!(false);
            report["lanes"] = json!([]);
        }
        report = island(report, all, now())?;
    }
    if let Some(menu) = host.menu.get() {
        menu.show_sessions(json!({"live":report}).to_string());
    }
    Ok(())
}

/// The answer of one command. On macOS, a one-shot helper keeps query memory out of the menu bar
/// process. On Windows, the resident desktop app runs in one process so queries execute in-process
/// instead of relaunching the GUI executable.
#[cfg(not(windows))]
pub(super) fn helper(paths: &Paths, command: &str, scope: &str) -> Result<String> {
    program::helper(paths, &[command, scope], LIMIT)
}

#[cfg(windows)]
pub(super) fn helper(paths: &Paths, command: &str, scope: &str) -> Result<String> {
    let args = vec![
        "agentsdash".to_owned(),
        command.to_owned(),
        scope.to_owned(),
    ];
    let mut out = Vec::new();
    let value = crate::app::dispatch_for_paths(paths, &args, std::io::empty(), &mut out)?;
    Ok(value.map(|v| v.to_string()).unwrap_or_default())
}
