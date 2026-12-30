//! Which session holds an event key. Every key is in the store exactly once.
//!
//! A row of `identity` covers the keys from its `first` up to the next row's `first`, as sorted
//! (key step, session) pairs behind a checksum. Pairs above 2,000 bytes are split, and the row at 0
//! always exists. Every call fails when a row that it reads is damaged.
//! Nothing here opens a transaction: all calls belong to the caller's.
use super::codec::{Reader, Role, Seal, put};
use crate::history::facts::{Damaged, damage::blame};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, Row, params};

const MAX_BYTES: usize = 2000;
/// The size that the parts of a split aim for, which leaves them room to grow.
const PART_BYTES: usize = 1400;
const KEY_END: u64 = 1 << 56;
const MAX_SESSION: u32 = (1 << 24) - 1;

const COVERING: &str = "SELECT first, data,
    (SELECT min(first) FROM identity WHERE first > i.first)
    FROM identity AS i WHERE first <= ?1 ORDER BY first DESC LIMIT 1";
const EVERY: &str = "SELECT first, data,
    (SELECT min(first) FROM identity WHERE first > i.first)
    FROM identity AS i ORDER BY first";

/// Adds the row at 0 to an empty table.
pub fn start(db: &Connection) -> Result<()> {
    save(db, 0, &[])
}

/// The session of each key, in the order of `keys`, which must ascend without duplicates. Reads
/// each touched row once.
pub fn find(db: &Connection, keys: &[u64]) -> Result<Vec<Option<u32>>> {
    check(keys.iter().copied())?;
    let mut found = Vec::with_capacity(keys.len());
    while let Some(&key) = keys.get(found.len()) {
        covering(db, key, |mut row| {
            let end = row.end;
            let mut entry = row.next()?;
            for &key in keys[found.len()..].iter().take_while(|&&key| key < end) {
                while entry.is_some_and(|(other, _)| other < key) {
                    entry = row.next()?;
                }
                let hit = entry.filter(|&(other, _)| other == key);
                found.push(hit.map(|(_, session)| session));
            }
            Ok(())
        })?;
    }
    Ok(found)
}

/// Adds (key, session) pairs, sorted by key without duplicates. A key that exists takes the new
/// session. Fails without a change when the input is not sorted.
pub fn insert(db: &Connection, entries: &[(u64, u32)]) -> Result<()> {
    check(entries.iter().map(|&(key, _)| key))?;
    ensure!(
        entries.iter().all(|&(_, session)| session <= MAX_SESSION),
        "A session number does not fit in 24 bits"
    );
    let mut rest = entries;
    while let Some(&(key, _)) = rest.first() {
        let row = load(db, key)?;
        let (new, later) = rest.split_at(rest.partition_point(|&(key, _)| key < row.end));
        write(db, row.first, &merge(&row.entries, new))?;
        rest = later;
    }
    Ok(())
}

/// Removes keys, sorted without duplicates, and returns how many existed. Fails without a change
/// when the input is not sorted.
pub fn remove(db: &Connection, keys: &[u64]) -> Result<usize> {
    check(keys.iter().copied())?;
    let mut removed = 0;
    let mut rest = keys;
    while let Some(&key) = rest.first() {
        let Loaded {
            first,
            end,
            mut entries,
        } = load(db, key)?;
        let (gone, later) = rest.split_at(rest.partition_point(|&key| key < end));
        let before = entries.len();
        entries.retain(|(key, _)| gone.binary_search(key).is_err());
        rest = later;
        if entries.len() == before {
            continue;
        }
        removed += before - entries.len();
        if entries.is_empty() && first != 0 {
            db.prepare_cached("DELETE FROM identity WHERE first = ?1")?
                .execute([first as i64])?;
        } else {
            write(db, first, &entries)?;
        }
    }
    Ok(removed)
}

/// Visits every (key, session) in ascending key order and stops at the first error.
pub fn each(db: &Connection, mut visit: impl FnMut(u64, u32) -> Result<()>) -> Result<()> {
    let mut statement = db.prepare_cached(EVERY)?;
    let mut rows = statement.query([])?;
    let mut start = true;
    while let Some(row) = rows.next()? {
        let mut row = Entries::new(row)?;
        ensure!(
            !start || row.first == 0,
            "The identity table has no row at 0"
        );
        start = false;
        while let Some((key, session)) = row.next()? {
            visit(key, session)?;
        }
    }
    ensure!(!start, "The identity table has no row at 0");
    Ok(())
}

/// The rows that cannot be read, each from its first key to that of the next row.
pub fn damaged(db: &Connection) -> Result<Vec<[u64; 2]>> {
    let mut statement = db.prepare_cached(EVERY)?;
    let mut rows = statement.query([])?;
    let mut found = Vec::new();
    let mut end = 0;
    while let Some(row) = rows.next()? {
        let first = row.get::<_, i64>(0)?.max(0) as u64;
        if end == 0 && first > 0 {
            found.push([0, first]);
        }
        let next: Option<i64> = row.get(2)?;
        end = next.map_or(KEY_END, |next| (next.max(0) as u64).min(KEY_END));
        let whole = Entries::new(row).and_then(|mut row| {
            while row.next()?.is_some() {}
            Ok(())
        });
        if whole.is_err() {
            found.push([first, end]);
        }
    }
    if end == 0 {
        found.push([0, KEY_END]);
    }
    Ok(found)
}
/// Drops the row at `first` and puts these pairs into its keys. They are sorted.
pub fn replace(db: &Connection, first: u64, entries: &[(u64, u32)]) -> Result<()> {
    db.prepare_cached("DELETE FROM identity WHERE first = ?1")?
        .execute([first as i64])?;
    if first == 0 {
        start(db)?;
    }
    insert(db, entries)
}

fn check(keys: impl Iterator<Item = u64>) -> Result<()> {
    let mut least = 0;
    for key in keys {
        ensure!(
            key >= least && key < KEY_END,
            "Identity keys must ascend without duplicates and fit in 56 bits"
        );
        least = key + 1;
    }
    Ok(())
}

fn covering<T>(db: &Connection, key: u64, read: impl FnOnce(Entries) -> Result<T>) -> Result<T> {
    let mut statement = db.prepare_cached(COVERING)?;
    let mut rows = statement.query([key as i64])?;
    let read = || {
        let row = rows.next()?.context("The identity table has no row at 0")?;
        read(Entries::new(row)?)
    };
    blame(read(), Damaged::Keys)
}

struct Loaded {
    first: u64,
    end: u64,
    entries: Vec<(u64, u32)>,
}
fn load(db: &Connection, key: u64) -> Result<Loaded> {
    covering(db, key, |mut row| {
        let mut entries = Vec::new();
        while let Some(entry) = row.next()? {
            entries.push(entry);
        }
        Ok(Loaded {
            first: row.first,
            end: row.end,
            entries,
        })
    })
}

struct Entries<'a> {
    first: u64,
    /// Where the next row starts.
    end: u64,
    data: Reader<'a>,
    previous: Option<u64>,
}
impl<'a> Entries<'a> {
    fn new(row: &'a Row) -> Result<Self> {
        let id: i64 = row.get(0)?;
        let first = u64::try_from(id).context("Damaged identity table")?;
        let next: Option<i64> = row.get(2)?;
        let data = seal(id)
            .open(row.get_ref(1)?.as_blob()?)
            .with_context(|| format!("Damaged identity row {first}"))?;
        Ok(Self {
            first,
            end: next.map_or(KEY_END, |next| (next as u64).min(KEY_END)),
            data: Reader::new(data),
            previous: None,
        })
    }

    fn next(&mut self) -> Result<Option<(u64, u32)>> {
        if self.data.is_empty() {
            return Ok(None);
        }
        let step = self.data.unsigned();
        let session = self.data.number();
        self.data.finish()?;
        let key = self
            .previous
            .unwrap_or(self.first)
            .checked_add(step)
            // Only the first pair may repeat the number before it, which is `first`.
            .filter(|&key| key < self.end && (step > 0 || self.previous.is_none()))
            .filter(|_| session <= MAX_SESSION)
            .with_context(|| format!("Damaged identity row {}", self.first))?;
        self.previous = Some(key);
        Ok(Some((key, session)))
    }
}

fn merge(old: &[(u64, u32)], new: &[(u64, u32)]) -> Vec<(u64, u32)> {
    let mut merged = Vec::with_capacity(old.len() + new.len());
    let mut old = old.iter().copied().peekable();
    for &(key, session) in new {
        while let Some(entry) = old.next_if(|&(other, _)| other < key) {
            merged.push(entry);
        }
        old.next_if(|&(other, _)| other == key);
        merged.push((key, session));
    }
    merged.extend(old);
    merged
}

fn push(data: &mut Vec<u8>, step: u64, session: u32) {
    put(data, step);
    put(data, session.into());
}

/// Writes the pairs of the row at `first`, in even parts when one row would be too large. Every
/// part but the first is named by its first key.
fn write(db: &Connection, first: u64, entries: &[(u64, u32)]) -> Result<()> {
    let mut data = Vec::new();
    let mut previous = first;
    for &(key, session) in entries {
        push(&mut data, key - previous, session);
        previous = key;
    }
    if data.len() <= MAX_BYTES {
        return save(db, first, &data);
    }
    let share = data.len().div_ceil(data.len().div_ceil(PART_BYTES));
    data.clear();
    let (mut row, mut previous) = (first, first);
    for &(key, session) in entries {
        if data.len() >= share {
            save(db, row, &data)?;
            data.clear();
            (row, previous) = (key, key);
        }
        push(&mut data, key - previous, session);
        previous = key;
    }
    save(db, row, &data)
}

fn seal(id: i64) -> Seal {
    let role = Role::Identity;
    Seal { role, id }
}

fn save(db: &Connection, first: u64, pairs: &[u8]) -> Result<()> {
    let id = first as i64;
    let mut data = Seal::space();
    data.extend_from_slice(pairs);
    seal(id).close(&mut data);
    db.prepare_cached(
        "INSERT INTO identity VALUES(?1, ?2) ON CONFLICT(first) DO UPDATE SET data = ?2",
    )?
    .execute(params![id, data])?;
    Ok(())
}
