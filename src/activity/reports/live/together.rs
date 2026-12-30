//! The sessions of all computers as one list. The resident process holds it in memory,
//! and the pages ask that process for it.
//!
//! ```text
//! this computer: records of the last look --+
//!                                           +-> Now --settle--> badge, menu bar, island, every page
//! others: records that came over the link --+     marks, one record for each session, the silent ones
//! ```
use super::{LiveScope, record::Record, state::State};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};

/// Smaller differences between two clocks are the way of the message.
const JITTER: i64 = 2_000;

/// What is known about the sessions of one computer. Times of its sessions are by its own clock.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Computer {
    pub id: String,
    pub name: String,
    pub here: bool,
    /// Of its history: "current" or "behind".
    pub state: String,
    /// When its history last arrived.
    pub updated: Option<i64>,
    /// The moment up to which its logs were read, by the clock of this computer. None while it has
    /// said nothing since agentsDash started here.
    pub as_of: Option<i64>,
    /// It has been silent for a minute, was closed, or does not collect.
    pub stale: bool,
    /// agentsDash said that it ends there.
    pub closed: bool,
    /// How far its clock is behind this one.
    pub shift: i64,
    pub sessions: Vec<Record>,
}
impl Computer {
    /// What a timer adds to a moment on that computer.
    pub(super) fn correction(&self) -> i64 {
        correction(self.shift)
    }
    /// The moment up to which its sessions are known, by its own clock.
    pub(super) fn seen(&self) -> Option<i64> {
        Some(self.as_of? - self.shift)
    }
}

/// How far the clock of a computer really is behind this one.
pub(super) fn correction(measured: i64) -> i64 {
    if measured.abs() < JITTER { 0 } else { measured }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Now {
    /// The user lets paired computers see steps, tools and subagents.
    pub live_words: bool,
    /// This one first.
    pub computers: Vec<Computer>,
}

/// Where a session runs, and how much that says about now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Place {
    pub origin: Value,
    // The rest only of another computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub as_of: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shift: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_update: Option<bool>,
    /// Prompts, replies, questions and commands stay on the other computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words_hidden: Option<bool>,
}
impl Place {
    pub(super) fn of(computer: &Computer, record: Option<&Record>) -> Self {
        let mut place = Self {
            origin: json!({"id":computer.id,"name":computer.name,"here":computer.here,
                "state":computer.state,"updated":computer.updated}),
            ..Self::default()
        };
        if !computer.here {
            place.as_of = computer.as_of;
            place.stale = Some(computer.stale);
            place.closed = Some(computer.closed);
            place.shift = Some(computer.correction());
            place.words_hidden = Some(true);
            place.needs_update = Some(record.is_some_and(|record| record.step.unknown));
        }
        place
    }
}

/// A row of Monitor and the island. The resident process reads those of its own computer back.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Lane<T> {
    pub app: String,
    pub thread: String,
    pub title: String,
    pub project: String,
    pub branch: String,
    pub model: String,
    pub first: i64,
    pub context: i64,
    /// The context at which conversations of this model were compacted during the past week.
    pub compaction: Option<i64>,
    pub state: State,
    /// Start and end of the last turn.
    pub turn: Option<(i64, Option<i64>)>,
    /// Subagents that still run.
    pub running: usize,
    /// None in a report without bars.
    pub timeline: Option<T>,
    /// None until the sessions of all computers are one list.
    #[serde(flatten)]
    pub place: Option<Place>,
}
impl<T> Lane<T> {
    pub(super) fn told(computer: &Computer, record: &Record, timeline: Option<T>) -> Self {
        Self {
            app: record.client.clone(),
            thread: record.session.clone(),
            title: record.title.clone(),
            project: record.project.clone(),
            branch: record.branch.clone(),
            model: record.model.clone(),
            first: record.first,
            context: record.context,
            compaction: record.compaction,
            state: record.state(),
            turn: record.turn,
            running: record.running(),
            timeline,
            place: Some(Place::of(computer, Some(record))),
        }
    }
    pub(super) fn id(&self) -> String {
        format!("{}/{}", self.app, self.thread)
    }
}
/// In the order of the page.
pub(super) fn sort<T>(lanes: &mut [Lane<T>]) {
    lanes.sort_by(|a, b| (a.first, &a.app, &a.thread).cmp(&(b.first, &b.app, &b.thread)));
    lanes.sort_by_key(|lane| lane.state.place(lane.first));
}

impl Now {
    /// Applies the marks of the user, and leaves one record for each session: a session goes on where
    /// its last event is. Nothing counts any more of a computer that is silent.
    pub fn settle(&mut self, marks: &BTreeMap<String, i64>) {
        let mut best = HashMap::<String, (_, usize)>::new();
        for (at, computer) in self.computers.iter_mut().enumerate() {
            let (shift, here, stale) = (computer.correction(), computer.here, computer.stale);
            for record in &mut computer.sessions {
                record.mark(marks.get(&record.id()));
                if stale && !here {
                    record.expire();
                }
                let latest = record.last.saturating_add(shift);
                let rank = (!stale, latest, record.step.since, here);
                let known = best.entry(record.id()).or_insert((rank, at));
                if rank > known.0 {
                    *known = (rank, at);
                }
            }
        }
        for (at, computer) in self.computers.iter_mut().enumerate() {
            (computer.sessions).retain(|record| best.get(&record.id()).is_some_and(|b| b.1 == at));
        }
    }

    /// How many sessions of the last hours need the user, the same ones that the island lists. None
    /// while no computer says anything about its sessions.
    pub fn needs(&self) -> Option<usize> {
        let known = self
            .computers
            .iter()
            .filter(|c| !c.stale && c.as_of.is_some());
        known.map(waiting).reduce(|a, b| a + b)
    }
    pub fn attention_by_computer(&self) -> Vec<Value> {
        if self.computers.len() < 2 {
            return Vec::new();
        }
        let known = self.computers.iter().filter(|c| !c.stale);
        let counts = known
            .map(|c| (&c.name, waiting(c)))
            .filter(|(_, count)| *count > 0);
        counts
            .map(|(name, count)| json!({"name":name,"count":count}))
            .collect()
    }

    pub fn others(&self) -> impl Iterator<Item = &Computer> {
        self.computers.iter().filter(|computer| !computer.here)
    }
    pub fn find(&self, id: &str) -> Option<(&Computer, &Record)> {
        let mut all = (self.computers.iter()).flat_map(|c| c.sessions.iter().map(move |r| (c, r)));
        all.find(|(_, record)| record.id() == id)
    }

    /// What a report over all computers says besides its sessions.
    pub(super) fn describe(&self, report: &mut Map<String, Value>) {
        report.insert("needs".into(), json!(self.needs()));
        report.insert(
            "attentionByComputer".into(),
            json!(self.attention_by_computer()),
        );
        report.insert("liveWords".into(), json!(self.live_words));
        if self.computers.len() > 1 {
            let label = |c: &Computer| {
                json!({"id":c.id,"name":c.name,"here":c.here,"state":c.state,"updated":c.updated,
                    "asOf":c.as_of,"stale":c.stale,"closed":c.closed,"shift":c.correction()})
            };
            let labels: Vec<_> = self.computers.iter().map(label).collect();
            report.insert("computers".into(), json!(labels));
        }
    }
}
fn waiting(computer: &Computer) -> usize {
    let Some(seen) = computer.seen() else {
        return 0;
    };
    // Monitor also shows older ones, on a time axis that is long enough.
    let recent = |r: &&Record| r.last >= seen - LiveScope::ISLAND;
    let sessions = computer.sessions.iter().filter(recent);
    sessions.filter(|r| r.needs()).count()
}

/// The report of the island for all computers, from that of this one. `now` has to be settled.
pub fn island(mut own: Value, now: &Now, time: i64) -> Result<Value> {
    let report = own.as_object_mut().context("Expected a report")?;
    let lanes = report.remove("lanes").context("Missing live sessions")?;
    let mut lanes: Vec<Lane<Value>> = serde_json::from_value(lanes)?;
    let here = now.computers.iter().find(|computer| computer.here);
    lanes.retain(|lane| {
        now.find(&lane.id())
            .is_none_or(|(computer, _)| computer.here)
    });
    for lane in &mut lanes {
        lane.place = here.map(|here| Place::of(here, None));
    }
    let since = time - LiveScope::ISLAND;
    for computer in now.others() {
        let shown = computer
            .sessions
            .iter()
            .filter(|r| r.last + computer.correction() >= since);
        lanes.extend(shown.map(|record| Lane::told(computer, record, None)));
    }
    sort(&mut lanes);
    // The columns are those of the last look, and its axis ends now.
    let looked = report.get("now").and_then(Value::as_i64);
    let later = time - looked.unwrap_or(time);
    for end in ["now", "start"] {
        if let Some(at) = report.get(end).and_then(Value::as_i64) {
            report.insert(end.into(), json!(at + later));
        }
    }
    report.insert("lanes".into(), serde_json::to_value(lanes)?);
    report.remove("records");
    now.describe(report);
    Ok(own)
}
