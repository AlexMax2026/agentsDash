//! What each client counted itself, compared with the own book of the history. A log that the adapters
//! cannot read looks like a session without usage. Only the client's own total tells that it had some.
//!
//! ```text
//! clients, only read                                         own book
//! Codex   `threads` of state_5.sqlite, counters in its logs ─┐    │
//! agy     `gen_metadata` of conversations/ID.db             ─┼─ compare ─► Found ─► history ─► last
//! Claude  `cost-state` at the end of each run, in the book  ─┘                            Settings
//! ```
//!
//! **Missing.** The store has so much less of a session than its client that some of its logs were not
//! read. Every client also counts a little that is in no log, so there is a limit for each of them.
//!
//! **Not itemized.** What Claude Code counted in a run beyond the responses in its logs: compactions,
//! requests in the background and answers without a final count. It belongs to no response, so it is
//! never added to one and never counts as one. `history` keeps it for the Model page.
mod agy;
mod claude;
mod codex;
pub(crate) mod history;

use super::{
    adapters::{APPS, App},
    reports::coverage::reaches,
};
use crate::{
    history::{Folder, follow, store::read::Snapshot},
    infra::{now, paths::Paths},
};
use anyhow::Result;
use codex::Counters;
pub use history::settle;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::Path, time::UNIX_EPOCH};

/// A session waits for the next comparison when it was active so shortly before. Its client and the
/// store can have reached different points.
const SETTLED: i64 = 10 * 60_000;
/// No client deletes the log of a session so soon. If there is none, it is in a place that the app
/// does not know.
const KEPT: i64 = 30 * 24 * 60 * 60_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Compared {
    pub time: i64,
    /// When the client first told a total. None when its totals reach back to its first session.
    pub since: Option<i64>,
    /// Sessions with a total of the client, and those of them that the store misses.
    pub sessions: i64,
    pub missing: i64,
    /// What the client counted in all of them.
    pub tokens: i64,
    pub missing_tokens: i64,
    /// The part of `tokens` that is in no log.
    pub unitemized: i64,
    /// Sessions with a total that cannot be compared, because their logs were gone before they were
    /// read.
    pub gone: i64,
}

impl Compared {
    fn add(&mut self, counted: i64, stored: i64, missing: bool) {
        let rest = (counted - stored).max(0);
        self.sessions += 1;
        self.tokens += counted;
        if missing {
            self.missing += 1;
            self.missing_tokens += rest;
        } else {
            self.unitemized += rest;
        }
    }

    fn unlogged(&mut self, counted: i64, stored: i64, age: i64) {
        if stored == 0 && age < KEPT {
            self.add(counted, stored, true);
        } else {
            self.gone += 1;
        }
    }
}

fn changed(file: &Path) -> Option<i64> {
    let time = fs::metadata(file).ok()?.modified().ok()?;
    i64::try_from(time.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
}

/// Whether the store misses a session of Codex or Antigravity, whose logs have a row for each
/// response. What these clients count beyond it stays far below this limit.
fn lacks(counted: i64, stored: i64) -> bool {
    let rest = counted - stored;
    rest > 0 && (stored == 0 || rest > 100_000.max(counted / 100))
}

#[derive(Default)]
pub struct Found {
    results: HashMap<String, Compared>,
    counters: Counters,
}
impl Found {
    /// The last result stays for a client that does not tell its totals now.
    pub fn save(&self, db: &Connection) -> Result<()> {
        let tx = db.unchecked_transaction()?;
        self.counters.save(&tx)?;
        follow::compared_db(&tx, &self.results)?;
        tx.commit()?;
        Ok(())
    }
}

/// Compares the totals of every client with the history. It must have everything that the logs have:
/// None, and nothing is compared, while it is behind the logs of a client. When it is `stopped` early,
/// it only has what it read until then.
pub fn compare(paths: &Paths, stopped: impl Fn() -> bool) -> Result<Option<Found>> {
    let snapshot = Snapshot::open(&paths.store())?;
    match is_current(&snapshot, now() - SETTLED)? {
        true => compare_in(paths, stopped).map(Some),
        false => Ok(None),
    }
}

fn is_current(snapshot: &Snapshot, time: i64) -> Result<bool> {
    for app in APPS {
        if !reaches(snapshot.records(), app, time)? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn preview(paths: &Paths) -> Result<HashMap<String, Compared>> {
    if !is_current(&Snapshot::open(&paths.store())?, now() - SETTLED)? {
        eprintln!("The history is behind the logs, so it can miss what is only not read yet.");
    }
    Ok(compare_in(paths, || false)?.results)
}

/// With the own book, because the clients tell what they did on this computer.
fn compare_in(paths: &Paths, stopped: impl Fn() -> bool) -> Result<Found> {
    let time = now();
    // What the clients counted comes first, so that the store is never older.
    let known = Counters::read(Snapshot::open(&paths.store())?.records())?;
    let counters = codex::collect(paths, &known, &stopped)?;
    let mut found = Found {
        counters,
        ..Found::default()
    };
    if stopped() {
        return Ok(found);
    }
    let snapshot = Snapshot::open(&paths.store())?;
    let counters = known.with(&found.counters);
    let results = [
        (
            App::Codex,
            codex::compare(paths, &snapshot, &counters, time)?,
        ),
        (App::Claude, claude::compare(&snapshot, time)?),
        (App::Agy, agy::compare(paths, &snapshot, time)?),
    ];
    found.results = (results.into_iter())
        .filter_map(|(app, result)| {
            let result = result.filter(|result| result.sessions + result.gone > 0)?;
            Some((app.label().to_owned(), Compared { time, ..result }))
        })
        .collect();
    Ok(found)
}

/// The last comparison with each client, by its label. Empty before the first one.
pub fn last(paths: &Paths) -> Result<HashMap<String, Compared>> {
    let Some(history) = Folder::new(&paths.state)?.snapshot()? else {
        return Ok(HashMap::new());
    };
    let said = follow::own_db(&history.db)?.into_iter();
    let results = said.filter_map(|(source, result)| {
        let app = source.strip_prefix("comparison/")?;
        Some(serde_json::from_value(result).map(|result| (app.to_owned(), result)))
    });
    Ok(results.collect::<serde_json::Result<_>>()?)
}
