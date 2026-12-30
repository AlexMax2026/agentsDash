//! What Claude Code did not itemize, over all books of the history. A run is counted once, also when
//! several computers have its log. The same records give the same rows on every computer, so nothing
//! here depends on when it was derived or which logs still exist.
//!
//! ```text
//! runs of all counted books ─┐
//! days that changed         ─┼─ look ─► logs to measure ─ advance ─► unitemized ─► Model
//! runs that ended by now    ─┘ (30 s)                    (a slice at a time)
//! ```
use super::{
    SETTLED,
    claude::{self, Total, measure, responses, runs},
};
use crate::{
    activity::adapters::{App, Used},
    history::{
        Folder,
        derive::books,
        facts::{Fields, Kind, SOUND, take},
        store::{codec::Reader, ids, meta, read::Snapshot},
    },
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, btree_map::Entry},
    path::Path,
    time::{Duration, Instant},
};

/// What Claude Code used of one model in one run beyond the responses in its logs.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// The number of the run, and when it ended.
    pub run: i64,
    pub time: i64,
    pub project: String,
    pub model: String,
    /// `write_1h` is always known here.
    pub(crate) used: Used,
}

pub struct Unitemized {
    /// When Claude Code first told what a run had used.
    pub since: i64,
    pub pieces: Vec<Piece>,
}

/// Rises when the same records give other rows.
const RULE: i64 = 1;
const STATE: &str = "unitemized";

/// What the rows were derived from, in `meta`.
#[derive(Default, Serialize, Deserialize)]
struct State {
    rule: i64,
    /// Each counted book, its life and when it began to count.
    books: Vec<(i64, i64, i64)>,
    /// The last record of each of them.
    heads: BTreeMap<i64, i64>,
    /// The last change of the events here, and of those in the other books.
    changes: [i64; 2],
    time: i64,
    /// A run ended too shortly before `time`.
    open: bool,
    /// Logs whose runs are to be measured.
    waiting: BTreeSet<String>,
    /// Whether every log was measured once.
    complete: bool,
    /// Rises with every change of the rows.
    version: i64,
    /// When a run of each book first told what it had used.
    since: BTreeMap<i64, i64>,
}

fn state(db: &Connection) -> Result<State> {
    let text = meta::text(db, STATE)?;
    let state: Option<State> = text.map(|text| serde_json::from_str(&text)).transpose()?;
    Ok(state.filter(|state| state.rule == RULE).unwrap_or(State {
        rule: RULE,
        ..State::default()
    }))
}
fn save(db: &Connection, state: &State) -> Result<()> {
    meta::set_text(db, STATE, &serde_json::to_string(state)?)
}

/// The runs that this computer has read, by log and in the order of their rows.
pub(super) fn own(db: &Connection) -> Result<Vec<Total>> {
    let mut statement = db.prepare(&format!(
        "SELECT r.id,r.key,r.body FROM main.record r JOIN main.book b ON b.id=r.book
         WHERE r.book=1 AND r.kind=? AND r.format=1 AND r.body IS NOT NULL AND {SOUND}"
    ))?;
    let mut rows = statement.query([Kind::Run as i64])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let (key, body) = (row.get_ref(1)?.as_blob()?, row.get_ref(2)?.as_blob()?);
        found.push(total(row.get(0)?, key, body)?);
    }
    found.sort_by(|a, b| (&a.log, a.place).cmp(&(&b.log, b.place)));
    Ok(found)
}

/// The run records of the counted books. A log can be on several computers, so the same run counts
/// for the one that read it further, and then for the smaller identifier.
struct Runs {
    /// Sorted by log and place. `id` is the number of the record.
    totals: Vec<Total>,
    books: HashMap<i64, i64>,
    /// Every record of each log, also those that do not count.
    records: HashMap<String, Vec<i64>>,
    /// Logs with a record after the last one that is known of its book.
    fresh: BTreeSet<String>,
}
impl Runs {
    fn read(db: &Connection, heads: &BTreeMap<i64, i64>) -> Result<Self> {
        let mut statement = db.prepare(&format!(
            "SELECT r.id,r.book,b.uid,r.number,r.key,r.body FROM record r JOIN book b ON b.id=r.book
             WHERE r.book=? AND r.kind=? AND r.format=1 AND r.body IS NOT NULL AND {SOUND}"
        ))?;
        let mut found = BTreeMap::<(String, i64), ([u8; 16], i64, Total)>::new();
        let (mut records, mut fresh) = (HashMap::<_, Vec<_>>::new(), BTreeSet::new());
        for counted in books::counted(db)? {
            let mut rows = statement.query(params![counted.id, Kind::Run as i64])?;
            while let Some(row) = rows.next()? {
                let (id, book, uid) = (row.get(0)?, row.get(1)?, row.get(2)?);
                let total = total(id, row.get_ref(4)?.as_blob()?, row.get_ref(5)?.as_blob()?);
                let total = match total {
                    // One of a newer version. The page names it, see `unread`.
                    Err(_) if counted.id != 1 => continue,
                    total => total?,
                };
                if row.get::<_, i64>(3)? > heads.get(&book).copied().unwrap_or(0) {
                    fresh.insert(total.log.clone());
                }
                records.entry(total.log.clone()).or_default().push(id);
                match found.entry((total.log.clone(), total.place)) {
                    Entry::Vacant(place) => {
                        place.insert((uid, book, total));
                    }
                    Entry::Occupied(mut place) => {
                        let (other, _, known) = place.get();
                        if (known.time, uid) < (total.time, *other) {
                            place.insert((uid, book, total));
                        }
                    }
                }
            }
        }
        let mut books = HashMap::new();
        let totals = found.into_values().map(|(_, book, total)| {
            books.insert(total.id, book);
            total
        });
        Ok(Self {
            totals: totals.collect(),
            books,
            records,
            fresh,
        })
    }
}

pub(crate) fn readable(key: &[u8], body: &[u8]) -> bool {
    total(0, key, body).is_ok()
}
fn total(id: i64, key: &[u8], body: &[u8]) -> Result<Total> {
    let mut key = Reader::new(key);
    ensure!(u32::from(key.byte()) == App::Claude.number(), "Unknown run");
    let log = String::from_utf8(take(&mut key)?.to_vec())?;
    let place = i64::try_from(key.unsigned())?;
    key.finish()?;
    let fields = Fields::decode(body)?;
    let field = |tag| fields.0.get(&tag).map(Vec::as_slice).unwrap_or_default();
    let text = |tag| String::from_utf8(field(tag).to_vec());
    let number = |tag| -> Result<i64> {
        let mut value = Reader::new(field(tag));
        let number = i64::try_from(value.unsigned())?;
        value.finish()?;
        Ok(number)
    };
    Ok(Total {
        id,
        log,
        place,
        session: text(1)?,
        project: text(2)?,
        begun: number(3)?,
        lasted: number(4)?,
        time: number(5)?,
        models: serde_json::from_slice(field(6))?,
    })
}

/// Finds the logs whose runs have to be measured: those with a new run, those with events that
/// changed in the time of a run, and those whose last run ended long enough ago by now.
pub(crate) fn look(db: &Connection, now: i64) -> Result<()> {
    let mut known = state(db)?;
    let mut heads = BTreeMap::new();
    let mut counted = Vec::new();
    for book in books::counted(db)? {
        let (life, head) =
            db.query_row("SELECT life,head FROM book WHERE id=?", [book.id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        counted.push((book.id, life, book.since));
        heads.insert(book.id, head);
    }
    let all = known.books != counted;
    let (changes, days) = books::changed(db, if all { [0; 2] } else { known.changes })?;
    if !all && !known.open && known.heads == heads && known.changes == changes {
        return Ok(());
    }
    let found = Runs::read(db, &known.heads)?;
    let begun: HashSet<_> = (found.totals.iter())
        .filter(|total| found.fresh.contains(&total.log))
        .map(|total| total.begun)
        .collect();
    let settled = known.time - SETTLED + 1..now - SETTLED + 1;
    let mut waiting = BTreeSet::new();
    for run in runs(&found.totals) {
        let total = run.total;
        // A client can begin after the last time in its log, when it opened a session again and did
        // nothing. Such a run has no time of its own.
        let span = [ids::day(run.start)?, ids::day(total.time)?];
        let touched = span[0] <= span[1] && days.range(span[0]..=span[1]).next().is_some();
        // A run can go on from one in another log of the same client.
        if all || begun.contains(&total.begun) || settled.contains(&total.time) || touched {
            waiting.insert(total.log.clone());
        }
    }
    let tx = db.unchecked_transaction()?;
    if all {
        tx.execute("DELETE FROM unitemized", [])?;
        known.complete = false;
        known.waiting.clear();
    }
    known.since.clear();
    for total in found.totals.iter().filter(|total| !total.models.is_empty()) {
        let since = known.since.entry(found.books[&total.id]);
        let since = since.or_insert(total.time);
        *since = total.time.min(*since);
    }
    known.open = (found.totals.iter()).any(|total| total.time > now - SETTLED);
    known.version += i64::from(all);
    known.waiting.append(&mut waiting);
    known.complete |= known.waiting.is_empty();
    (known.books, known.heads, known.changes) = (counted, heads, changes);
    known.time = now;
    save(&tx, &known)?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn waiting(db: &Connection) -> Result<bool> {
    Ok(!state(db)?.waiting.is_empty())
}

/// Measures the runs of the logs that wait, one log at least.
pub(crate) fn advance(db: &Connection, limit: Duration) -> Result<()> {
    let end = Instant::now() + limit;
    let mut known = state(db)?;
    if known.waiting.is_empty() {
        return Ok(());
    }
    let file = db.path().context("The history has no file")?;
    let folder = Folder::new(Path::new(file).parent().context("No history directory")?)?;
    let snapshot = folder.snapshot()?.context("Missing history")?;
    let snapshot = snapshot.combined_for(None)?;
    let found = Runs::read(db, &known.heads)?;
    let runs = runs(&found.totals);
    let mut measured = Vec::new();
    let mut pieces = Vec::new();
    while let Some(log) = known.waiting.pop_first() {
        let first = runs.partition_point(|run| run.total.log < log);
        let of = &runs[first..];
        let of = &of[..of.partition_point(|run| run.total.log == log)];
        pieces.extend(rest(&snapshot, of, known.time)?);
        measured.push(log);
        if Instant::now() >= end {
            break;
        }
    }
    let tx = db.unchecked_transaction()?;
    for log in &measured {
        for record in found.records.get(log).into_iter().flatten() {
            tx.prepare_cached("DELETE FROM unitemized WHERE run=?")?
                .execute([record])?;
        }
    }
    for piece in &pieces {
        let used = piece.used;
        tx.prepare_cached("INSERT INTO unitemized VALUES(?,?,?,?,?,?,?,?,?)")?
            .execute(params![
                found.books[&piece.run],
                piece.run,
                piece.model,
                used.input,
                used.output,
                used.read,
                used.write,
                used.write_1h.unwrap_or(0),
                used.searches
            ])?;
    }
    // A record that was replaced can have another number.
    tx.execute(
        "DELETE FROM unitemized WHERE NOT EXISTS(SELECT 1 FROM record WHERE id=run)",
        [],
    )?;
    known.version += 1;
    known.complete |= known.waiting.is_empty();
    save(&tx, &known)?;
    tx.commit()?;
    Ok(())
}

/// The runs of one log beyond its responses. One of which responses are missing would only show those,
/// so it is left out.
fn rest(snapshot: &Snapshot, runs: &[claude::Run], now: i64) -> Result<Vec<Piece>> {
    let start = runs.iter().map(|run| run.start).min();
    let end = runs.iter().map(|run| run.total.time).max();
    let (Some(first), Some(start), Some(end)) = (runs.first(), start, end) else {
        return Ok(Vec::new());
    };
    let responses = responses(snapshot, &first.total.log, [start + 1, end + 1])?;
    let settled = runs.iter().filter(|run| now - run.total.time >= SETTLED);
    let measured = settled.filter_map(|run| measure(run, &responses));
    Ok(measured
        .filter(|run| !run.lacks())
        .flat_map(|run| run.pieces)
        .collect())
}

/// Finishes everything at once, for a caller that needs the rows now.
pub fn settle(db: &Connection, now: i64) -> Result<()> {
    look(db, now)?;
    while waiting(db)? {
        advance(db, Duration::ZERO)?;
    }
    Ok(())
}

pub(crate) fn version(snapshot: &Snapshot) -> Result<Option<i64>> {
    let text = snapshot.meta_text(STATE)?;
    let state: Option<State> = text.map(|text| serde_json::from_str(&text)).transpose()?;
    Ok(state.map(|state| state.version))
}

/// What the runs of the selected books that ended in a range of time used beyond their responses.
/// None before their first run, and until all of them were measured once.
pub(crate) fn unitemized(snapshot: &Snapshot, range: [i64; 2]) -> Result<Option<Unitemized>> {
    let Some(text) = snapshot.meta_text(STATE)? else {
        return Ok(None);
    };
    let state: State = serde_json::from_str(&text)?;
    let chosen: Vec<i64> = match snapshot.has_books() {
        true => snapshot.chosen().map(|(book, _)| book).collect(),
        // This computer alone.
        false => vec![1],
    };
    let since = chosen.iter().filter_map(|book| state.since.get(book)).min();
    let Some(&since) = since.filter(|_| state.complete && state.rule == RULE) else {
        return Ok(None);
    };
    let mut pieces = Vec::new();
    let mut query = snapshot.records().prepare_cached(&format!(
        "SELECT r.id,r.key,r.body,u.model,u.input,u.output,u.read,u.write,u.write_1h,u.searches
         FROM unitemized u JOIN record r ON r.id=u.run JOIN book b ON b.id=r.book
         WHERE u.book=? AND r.body IS NOT NULL AND {SOUND}"
    ))?;
    for book in chosen {
        let mut rows = query.query([book])?;
        while let Some(row) = rows.next()? {
            let run = total(
                row.get(0)?,
                row.get_ref(1)?.as_blob()?,
                row.get_ref(2)?.as_blob()?,
            )?;
            if !(range[0]..range[1]).contains(&run.time) {
                continue;
            }
            pieces.push(Piece {
                run: run.id,
                time: run.time,
                project: run.project,
                model: row.get(3)?,
                used: Used {
                    input: row.get(4)?,
                    output: row.get(5)?,
                    read: row.get(6)?,
                    write: row.get(7)?,
                    write_1h: Some(row.get(8)?),
                    searches: row.get(9)?,
                },
            });
        }
    }
    Ok(Some(Unitemized { since, pieces }))
}
