//! What Codex counted in each thread. Its database has the total of a thread, which is the last counter in
//! the logs. A subagent's thread begins with a copy of its parent and goes on from the parent's total, so
//! the logs have to tell where its own use begins.
//!
//! ```text
//! counter   0 ─── copied ───► base ──── own ────► last = tokens_used
//! ```
use super::{Compared, SETTLED, changed, lacks};
use crate::{
    activity::{
        adapters::{
            App, Usage, codex_is_later, codex_measured, codex_thread,
            reader::{read_line, reader},
        },
        index::query,
    },
    history::store::read::Snapshot,
    infra::paths::Paths,
};
use anyhow::Result;
use rusqlite::{Connection, params};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use walkdir::WalkDir;

/// The type of a row is near its start. Few rows have to be parsed that way.
const HEAD: usize = 256;
/// A longer row has pictures or a whole history. Shorter ones name its turn too.
const LONG: usize = 1024 * 1024;

/// What the logs of a thread say about its own usage, without what it copied.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Counter {
    own: i64,
    /// The part of `own` that the counter gained beyond the responses it stands for.
    unlogged: i64,
    /// Where the counter ended, with what was copied.
    last: i64,
}

/// Every thread whose logs were ever read, with a hash of the logs. The history keeps them, because
/// reading all logs again takes minutes.
#[derive(Clone, Default)]
pub(super) struct Counters(HashMap<String, (i64, Counter)>);
impl Counters {
    pub fn read(db: &Connection) -> Result<Self> {
        let mut statement =
            db.prepare("SELECT thread,state,own,unlogged,last FROM main.counter")?;
        let rows = statement.query_map([], |r| {
            let counter = Counter {
                own: r.get(2)?,
                unlogged: r.get(3)?,
                last: r.get(4)?,
            };
            Ok((r.get(0)?, (r.get(1)?, counter)))
        })?;
        Ok(Self(rows.collect::<rusqlite::Result<_>>()?))
    }
    pub fn save(&self, db: &Connection) -> Result<()> {
        let mut insert = db.prepare("INSERT OR REPLACE INTO counter VALUES(?,?,?,?,?)")?;
        for (thread, (state, counter)) in &self.0 {
            let Counter {
                own,
                unlogged,
                last,
            } = counter;
            insert.execute(params![thread, state, own, unlogged, last])?;
        }
        Ok(())
    }
    pub fn with(mut self, new: &Self) -> Self {
        self.0.extend(new.clone().0);
        self
    }
}

/// The logs of each thread, in the order in which it went on in them.
fn logs(paths: &Paths) -> BTreeMap<String, Vec<PathBuf>> {
    let mut logs = BTreeMap::<String, Vec<PathBuf>>::new();
    for root in paths.roots(App::Codex) {
        if !paths.approved(App::Codex, &root) {
            continue;
        }
        for entry in WalkDir::new(&root).max_depth(6).into_iter().flatten() {
            if let Some(thread) = entry.file_name().to_str().and_then(codex_thread)
                && paths.readable(App::Codex, entry.path())
            {
                logs.entry(thread.into())
                    .or_default()
                    .push(entry.into_path());
            }
        }
    }
    for logs in logs.values_mut() {
        // Their names begin with the time, wherever they are.
        logs.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    }
    logs
}

fn state(logs: &[PathBuf]) -> Result<i64> {
    let mut hash = blake3::Hasher::new();
    for log in logs {
        let meta = fs::metadata(log)?;
        let time = meta.modified()?.duration_since(UNIX_EPOCH)?.as_nanos();
        let name = log.file_name().unwrap_or_default().as_encoded_bytes();
        hash.update(name);
        hash.update(&meta.len().to_le_bytes());
        hash.update(&time.to_le_bytes());
    }
    let hash = hash.finalize();
    Ok(i64::from_le_bytes(hash.as_bytes()[..8].try_into()?))
}

/// Reads the counters of the logs that changed since they were `known`.
pub(super) fn collect(
    paths: &Paths,
    known: &Counters,
    stopped: &impl Fn() -> bool,
) -> Result<Counters> {
    let mut found = Counters::default();
    // One buffer for all logs. The system keeps the memory of each large one that is freed.
    let mut line = Vec::new();
    for (thread, logs) in logs(paths) {
        if stopped() {
            break;
        }
        // A log can be moved or packed meanwhile. The next comparison finds it again.
        let Ok(state) = state(&logs) else { continue };
        if known.0.get(&thread).is_none_or(|known| known.0 != state)
            && let Ok(counter) = read(&thread, &logs, &mut line)
        {
            found.0.insert(thread, (state, counter));
        }
    }
    Ok(found)
}

fn read(thread: &str, logs: &[PathBuf], line: &mut Vec<u8>) -> Result<Counter> {
    let mut found = Counter::default();
    let mut total = None;
    for log in logs {
        let packed = log.extension().is_some_and(|x| x == "zst");
        let mut lines = reader(File::open(log)?, packed, 0)?;
        // Only the log of a thread that has a parent begins with a copy.
        let mut copied = None;
        let mut copy = 0;
        while read_line(&mut *lines, line)?.1 {
            let head = &line[..line.len().min(HEAD)];
            let has = |text: &[u8], part: &[u8]| part.windows(text.len()).any(|v| v == text);
            if copied.is_none() && has(b"\"session_meta\"", head) {
                let row: Value = serde_json::from_slice(line)?;
                let parent = ["forked_from_id", "parent_thread_id"];
                copied = Some(parent.iter().any(|key| row["payload"][key].is_string()));
                continue;
            }
            let counts = has(b"\"token_count\"", head);
            let turn = || line.len() < LONG && has(b"\"turn_id\"", line);
            if !counts && !(copied == Some(true) && turn()) {
                continue;
            }
            let Ok(row) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            if copied == Some(true) && codex_is_later(thread, &row["payload"]) {
                copied = Some(false);
            }
            let info = &row["payload"]["info"];
            let Some(gain) = counts.then(|| Gain::next(&mut total, info)).flatten() else {
                continue;
            };
            if copied == Some(true) {
                copy += gain.tokens;
            } else {
                found.own += gain.tokens;
                found.unlogged += gain.unlogged;
            }
        }
        // When no turn is known to be the thread's own, the store has nothing of this log either. It
        // counts as a whole, or both would miss the same.
        if copied == Some(true) {
            found.own += copy;
        }
    }
    found.last = total.unwrap_or(0);
    Ok(found)
}

struct Gain {
    tokens: i64,
    /// The part of it that is more than its last response.
    unlogged: i64,
}
impl Gain {
    fn next(total: &mut Option<i64>, info: &Value) -> Option<Self> {
        let now = Usage::from(&info["total_token_usage"], App::Codex).total?;
        let last = Usage::from(&info["last_token_usage"], App::Codex);
        let last = match codex_measured(&last) {
            // Nothing was answered.
            Some(false) => Some(0),
            _ => last.total,
        };
        // The first counter already has the first response.
        let first = now - last.unwrap_or(now).min(now);
        let before = total.replace(now).unwrap_or(first);
        // It began again when it is less, or nothing but its last response. A row can be there twice.
        let again = now < before || now != before && last == Some(now);
        let gain = if again {
            last.unwrap_or(0)
        } else {
            now - before
        };
        Some(Self {
            tokens: gain,
            unlogged: (gain - last.unwrap_or(gain)).max(0),
        })
    }
}

struct Thread {
    used: i64,
    changed: i64,
}

/// The totals of all threads. None when no database tells them. The number in its name rises when
/// Codex changes its tables.
fn threads(paths: &Paths) -> Option<HashMap<String, Thread>> {
    let folder = paths.home.join(".codex");
    let number = |path: &Path| -> Option<u32> {
        let name = path.file_name()?.to_str()?;
        let number = name.strip_prefix("state_")?.strip_suffix(".sqlite")?;
        number.parse().ok()
    };
    let files = fs::read_dir(&folder).into_iter().flatten().flatten();
    let mut files: Vec<_> = files.map(|entry| entry.path()).collect();
    files.retain(|path| number(path).is_some() && paths.plain(path));
    files.sort_by_key(|path| std::cmp::Reverse(number(path)));
    let read = |path: &PathBuf| {
        query(path, |db| {
            db.prepare(
                "SELECT id,tokens_used,coalesce(updated_at_ms,updated_at*1000) FROM threads",
            )?
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    Thread {
                        used: r.get(1)?,
                        changed: r.get(2)?,
                    },
                ))
            })?
            .collect()
        })
    };
    files.iter().find_map(read)
}

/// None when Codex does not tell its totals.
pub(super) fn compare(
    paths: &Paths,
    snapshot: &Snapshot,
    counters: &Counters,
    now: i64,
) -> Result<Option<Compared>> {
    let Some(threads) = threads(paths) else {
        return Ok(None);
    };
    let counters = &counters.0;
    let logs = logs(paths);
    let mut result = Compared::default();
    let known: HashSet<&String> = threads.keys().chain(counters.keys()).collect();
    for id in known {
        let thread = threads.get(id);
        let files = logs.get(id).into_iter().flatten();
        let files = files.filter_map(|log| changed(log));
        let last = files.chain(thread.map(|thread| thread.changed)).max();
        let age = now - last.unwrap_or(0);
        if age < SETTLED {
            continue;
        }
        let used = thread.map_or(0, |thread| thread.used);
        let stored = stored(snapshot, id)?;
        let Some((_, counter)) = counters.get(id) else {
            if used == 0 {
                continue;
            }
            // Nothing tells what it copied, so this can be more than its own use.
            result.unlogged(used, stored, age);
            continue;
        };
        // A log in a new form can end before the total does.
        let counted = counter.own + (used - counter.last).max(0);
        if counted == 0 {
            continue;
        }
        // What the counter gained without a response is in no log.
        let missing = lacks(counted - counter.unlogged, stored);
        if missing && !logs.contains_key(id) {
            result.gone += 1;
            continue;
        }
        result.add(counted, stored, missing);
    }
    Ok(Some(result))
}

fn stored(snapshot: &Snapshot, thread: &str) -> Result<i64> {
    let mut tokens = 0;
    if let Some(session) = snapshot.find(App::Codex, thread)? {
        snapshot.session_sums(session, |part| {
            tokens += part.sums.total.unwrap_or(0);
            Ok(())
        })?;
    }
    Ok(tokens)
}
