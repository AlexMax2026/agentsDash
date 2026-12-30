//! What Claude Code counted in each run. It writes the total of a run at its end, as the last row of the
//! main session's log. The run before it, or the start of the client, tells where the count began. The
//! reader of the logs keeps each total in the history, because the client deletes its old logs.
//!
//! ```text
//! log       response  response  total A   response  total B
//! counted   ◄───────── A ─────────────►  ◄───── B - A ────►
//! stored    the responses of the session and its subagents in the same time
//! ```
use super::{
    Compared, SETTLED,
    history::{self, Piece},
};
use crate::{
    activity::adapters::{App, Usage, Used, plain_model},
    history::store::{files::PRESENT, read::Snapshot},
};
use anyhow::Result;
use rusqlite::params;
use std::collections::{BTreeMap, HashMap};

pub(super) type Models = BTreeMap<String, Used>;

/// A `cost-state` row with what the rows before it say.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Total {
    pub id: i64,
    /// The ID in the name of the log, and where the row is in it. A log that was copied to another
    /// folder has the same rows at the same places.
    pub log: String,
    pub place: i64,
    pub session: String,
    pub project: String,
    pub begun: i64,
    pub lasted: i64,
    /// When the run ended.
    pub time: i64,
    pub models: Models,
}

/// The first request of a client can have begun before the time that it gives for its start.
const EARLY: i64 = 5_000;

impl Used {
    pub(crate) fn tokens(&self) -> i64 {
        self.input + self.output + self.read + self.write
    }

    /// Like `write_1h`, which nobody needs to tell when nothing was written.
    fn hour(&self) -> Option<i64> {
        self.write_1h.or((self.write == 0).then_some(0))
    }

    fn change(&mut self, other: &Self, change: fn(i64, i64) -> i64) {
        self.write_1h = self.hour().zip(other.hour()).map(|(a, b)| change(a, b));
        self.input = change(self.input, other.input);
        self.output = change(self.output, other.output);
        self.read = change(self.read, other.read);
        self.write = change(self.write, other.write);
        self.searches = change(self.searches, other.searches);
    }

    pub(crate) fn add(&mut self, other: &Self) {
        self.change(other, |a, b| a + b);
    }

    fn minus(mut self, other: &Self) -> Self {
        self.change(other, |a, b| a - b);
        self
    }

    pub(crate) fn positive(mut self) -> Self {
        self.change(&Self::default(), |n, _| n.max(0));
        self
    }

    fn follows(&self, earlier: &Self) -> bool {
        let rest = self.minus(earlier);
        [
            rest.input,
            rest.output,
            rest.read,
            rest.write,
            rest.searches,
        ]
        .iter()
        .all(|n| *n >= 0)
    }
}

impl From<&Usage> for Used {
    fn from(usage: &Usage) -> Self {
        let (read, write) = (usage.read.unwrap_or(0), usage.write.unwrap_or(0));
        Self {
            input: usage.input.unwrap_or(0) - read - write,
            output: usage.output.unwrap_or(0),
            read,
            write,
            write_1h: Some(usage.write_1h),
            searches: 0,
        }
    }
}

/// What was used between two totals.
pub(super) struct Run<'a> {
    pub total: &'a Total,
    /// It ends with `total.time`.
    pub start: i64,
    used: Models,
}

/// The runs behind the totals, which are sorted by log and place.
pub(super) fn runs(totals: &[Total]) -> Vec<Run<'_>> {
    // A client that changes to another session goes on counting.
    let mut clients = HashMap::<i64, Vec<&Total>>::new();
    for total in totals.iter().filter(|total| total.session == total.log) {
        clients.entry(total.begun).or_default().push(total);
    }
    let mut runs = Vec::new();
    let mut before: Option<&Total> = None;
    for total in totals {
        let last = before.replace(total).filter(|last| last.log == total.log);
        if total.session != total.log {
            // A copy of another session's total, with the rows that the log took from there.
            continue;
        }
        let time = last.map_or(0, |last| last.time);
        let elsewhere = || {
            let others = clients[&total.begun].iter().copied();
            others
                .filter(|other| other.log != total.log && other.lasted <= total.lasted)
                .filter(|other| follows(&total.models, &other.models))
                .max_by_key(|other| tokens(&other.models))
        };
        let nothing = Models::new();
        let (base, start) = match last.filter(|last| follows(&total.models, &last.models)) {
            Some(last) => (&last.models, time),
            None => match elsewhere() {
                Some(other) => (&other.models, time),
                None => (&nothing, time.max(total.begun - EARLY)),
            },
        };
        let used = total.models.iter().map(|(name, used)| {
            let base = base.get(name).copied().unwrap_or_default();
            (name.clone(), used.minus(&base))
        });
        let used = used.collect();
        runs.push(Run { total, start, used });
    }
    runs
}

fn follows(models: &Models, earlier: &Models) -> bool {
    (earlier.iter()).all(|(name, count)| {
        let now = models.get(name).copied().unwrap_or_default();
        now.follows(count)
    })
}

fn tokens(models: &Models) -> i64 {
    models.values().map(Used::tokens).sum()
}

/// Whether logs of a run were not read. Compactions and the other use without a record came to 85% of
/// this limit at most in 900 real runs.
fn lacks(counted: i64, stored: i64) -> bool {
    counted - stored > 5_000_000 + counted / 5 || stored == 0 && counted > 1_000_000
}

pub(super) struct Measured {
    counted: i64,
    stored: i64,
    /// Unitemized usage beyond stored responses, by model.
    pub pieces: Vec<Piece>,
}
impl Measured {
    pub fn lacks(&self) -> bool {
        lacks(self.counted, self.stored)
    }
}

/// None for a run that used nothing. `responses` are those of its session, in the order of time.
pub(super) fn measure(run: &Run, responses: &[(i64, String, Used)]) -> Option<Measured> {
    let time = run.total.time;
    let counted = tokens(&run.used);
    if counted == 0 {
        return None;
    }
    let first = responses.partition_point(|(at, ..)| *at <= run.start);
    let until = responses.partition_point(|(at, ..)| *at <= time);
    let mut stored = Models::new();
    for (_, model, response) in &responses[first..until.max(first)] {
        stored.entry(model.clone()).or_default().add(response);
    }
    let rest = run.used.iter().map(|(model, used)| {
        let seen = stored.get(model).copied().unwrap_or_default();
        (model, beyond(used, &seen))
    });
    let pieces = rest.filter(|(_, used)| {
        let tokens = used.tokens();
        tokens > 0 || tokens == 0 && used.searches > 0
    });
    Some(Measured {
        counted,
        stored: tokens(&stored),
        pieces: pieces
            .map(|(model, used)| Piece {
                run: run.total.id,
                time,
                project: run.total.project.clone(),
                model: model.clone(),
                used,
            })
            .collect(),
    })
}

/// Compares every run on this computer with the responses that the store has of it. None when no run
/// has a total.
pub(super) fn compare(snapshot: &Snapshot, now: i64) -> Result<Option<Compared>> {
    let totals = history::own(snapshot.records())?;
    let since = totals.iter().filter(|total| !total.models.is_empty());
    let Some(since) = since.map(|total| total.time).min() else {
        return Ok(None);
    };
    let runs = runs(&totals);
    let mut result = Compared {
        since: Some(since),
        ..Compared::default()
    };
    for runs in runs.chunk_by(|a, b| a.total.log == b.total.log) {
        let log = &runs[0].total.log;
        let range = [runs[0].start + 1, runs[runs.len() - 1].total.time + 1];
        let responses = responses(snapshot, log, range)?;
        let (mut counted, mut known, mut missing) = (0, 0, 0);
        for run in runs {
            if now - run.total.time < SETTLED {
                continue;
            }
            let Some(run) = measure(run, &responses) else {
                continue;
            };
            counted += run.counted;
            known += run.stored.min(run.counted);
            if run.lacks() {
                missing += run.counted - run.stored;
            }
        }
        if counted == 0 {
            continue;
        }
        if missing > 0 && !has_log(snapshot, log)? {
            result.gone += 1;
            continue;
        }
        result.sessions += 1;
        result.missing += i64::from(missing > 0);
        result.tokens += counted;
        result.missing_tokens += missing;
        result.unitemized += counted - known - missing;
    }
    Ok(Some(result))
}

fn has_log(snapshot: &Snapshot, log: &str) -> Result<bool> {
    let query = "SELECT 1 FROM main.file WHERE app=? AND name=?||'.jsonl' AND flags&?<>0";
    let mut query = snapshot.records().prepare_cached(query)?;
    Ok(query.exists(params![App::Claude.number(), log, PRESENT])?)
}

/// The responses of a session and its subagents in a range of time, in the order of time.
pub(super) fn responses(
    snapshot: &Snapshot,
    session: &str,
    range: [i64; 2],
) -> Result<Vec<(i64, String, Used)>> {
    let Some(session) = snapshot.find(App::Claude, session)? else {
        return Ok(vec![]);
    };
    let mut responses = Vec::new();
    for session in [session].into_iter().chain(snapshot.children(session)?) {
        snapshot.responses(session, range, |time, profile, usage| {
            let model = snapshot.name(snapshot.profile(profile)?.model)?;
            responses.push((time, plain_model(&model).to_owned(), usage.into()));
            Ok(())
        })?;
    }
    responses.sort_by_key(|(time, ..)| *time);
    Ok(responses)
}

fn beyond(used: &Used, stored: &Used) -> Used {
    let mut rest = used.minus(stored);
    // An older total does not say how long the cache keeps a write. The rest is like the responses.
    rest.write_1h = rest.write_1h.or_else(|| {
        let hour = stored.hour()? as f64 / stored.write.max(1) as f64;
        Some((rest.write as f64 * hour).round() as i64)
    });
    rest
}
