//! Which sessions of another computer hold an event key.
//!
//! `identity` gives a key of this computer one owner. A copy can hold one twice between the
//! two pages that move an event, so this index keeps every (key, session) pair. A row
//! covers the keys from its first one up to the next row's, and equal keys share a row. The
//! row number is the book above the 56 bits of a key, and the row at key 0 always exists.
use super::facts::{Damaged, damage::blame};
use crate::history::store::codec::{Reader, Role, Seal, put};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};

pub(super) type Pair = (u64, u32);

const KEY_BITS: u32 = 56;
/// Sessions of a book are divided among this many groups by the first bits of a key.
pub(super) const GROUPS: i64 = 16;
/// A row with more bytes of pairs is split.
const MAX_BYTES: usize = 2000;
/// The size of a new row, which leaves it room to grow.
const PART_BYTES: usize = 1400;

pub(super) fn group(key: u64) -> i64 {
    (key >> (KEY_BITS - GROUPS.ilog2())) as i64
}

fn number(book: i64, key: u64) -> Result<i64> {
    ensure!(
        (2..128).contains(&book) && key >> KEY_BITS == 0,
        "Invalid key of another computer"
    );
    Ok(book << KEY_BITS | key as i64)
}

pub(super) fn rows(book: i64) -> Result<[i64; 2]> {
    Ok([number(book, 0)?, number(book, (1 << KEY_BITS) - 1)?])
}

/// The keys of one session, until `book_key` has them.
pub(super) fn pack(keys: &[u64]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut last = 0;
    for &key in keys {
        put(&mut data, key - last);
        last = key;
    }
    data
}
pub(super) fn unpack(data: &[u8]) -> Result<Vec<u64>> {
    let mut reader = Reader::new(data);
    let mut keys = Vec::new();
    let mut last = 0u64;
    while !reader.is_empty() {
        last = last
            .checked_add(reader.unsigned())
            .context("Damaged key run")?;
        keys.push(last);
    }
    reader.finish()?;
    Ok(keys)
}

struct Row {
    first: u64,
    /// The first key of the next row.
    end: u64,
    pairs: Vec<Pair>,
}

fn decode(book: i64, id: i64, data: &[u8]) -> Result<Vec<Pair>> {
    let data = seal(id).open(data).context("Damaged key index")?;
    let mut reader = Reader::new(data);
    let mut key = (id - number(book, 0)?) as u64;
    let mut pairs = Vec::new();
    while !reader.is_empty() {
        key = key
            .checked_add(reader.unsigned())
            .context("Damaged key index")?;
        pairs.push((key, reader.number()));
    }
    reader.finish()?;
    Ok(pairs)
}

fn load(db: &Connection, book: i64, key: u64) -> Result<Row> {
    blame(read(db, book, key), Damaged::Keys)
}
fn read(db: &Connection, book: i64, key: u64) -> Result<Row> {
    let [start, last] = rows(book)?;
    let (id, data, next): (i64, Vec<u8>, Option<i64>) = db
        .prepare_cached(
            "SELECT id,data,(SELECT min(id) FROM book_key WHERE id>k.id AND id<=?3)
             FROM book_key k WHERE id BETWEEN ?1 AND ?2 ORDER BY id DESC LIMIT 1",
        )?
        .query_row(params![start, number(book, key)?, last], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?
        .context("The key index has no first row")?;
    Ok(Row {
        first: (id - start) as u64,
        end: next.map_or(1 << KEY_BITS, |next| (next - start) as u64),
        pairs: decode(book, id, &data)?,
    })
}

/// Calls `visit` with every holder of these keys, which must ascend without duplicates.
pub(super) fn find(
    db: &Connection,
    book: i64,
    keys: &[u64],
    mut visit: impl FnMut(u64, u32),
) -> Result<()> {
    let mut rest = keys;
    while let Some(&key) = rest.first() {
        let row = load(db, book, key)?;
        let (here, later) = rest.split_at(rest.partition_point(|&key| key < row.end));
        let mut pairs = row.pairs.iter().peekable();
        for &key in here {
            while pairs.next_if(|pair| pair.0 < key).is_some() {}
            while let Some(&(_, session)) = pairs.next_if(|pair| pair.0 == key) {
                visit(key, session);
            }
        }
        rest = later;
    }
    Ok(())
}

/// Takes pairs out and puts others in. Both lists ascend. A pair counts as often as it is there.
pub(super) fn change(db: &Connection, book: i64, removed: &[Pair], added: &[Pair]) -> Result<()> {
    let (mut removed, mut added) = (removed, added);
    while let Some(&(key, _)) = [removed.first(), added.first()].into_iter().flatten().min() {
        let mut row = load(db, book, key)?;
        let take = |list: &mut &[Pair]| {
            let (here, later) = list.split_at(list.partition_point(|&(key, _)| key < row.end));
            *list = later;
            here.to_vec()
        };
        let (gone, new) = (take(&mut removed), take(&mut added));
        for pair in gone {
            let place = row.pairs.binary_search(&pair);
            row.pairs
                .remove(place.ok().context("A key is not in the index")?);
        }
        row.pairs.extend(new);
        row.pairs.sort_unstable();
        let id = number(book, row.first)?;
        if row.pairs.is_empty() && row.first != 0 {
            db.prepare_cached("DELETE FROM book_key WHERE id=?")?
                .execute([id])?;
        } else {
            write(db, book, row.first, &row.pairs, MAX_BYTES)?;
        }
    }
    Ok(())
}

/// The rows of a complete index that cannot be read, each from its first key to that of the next row.
pub(super) fn damaged(db: &Connection, book: i64) -> Result<Vec<[u64; 2]>> {
    let start = number(book, 0)?;
    let mut query =
        db.prepare_cached("SELECT id,data FROM book_key WHERE id BETWEEN ? AND ? ORDER BY id")?;
    let mut input = query.query(rows(book)?)?;
    let mut found = Vec::<[u64; 2]>::new();
    // A row that is not there counts as well.
    let mut open = Some(0);
    while let Some(row) = input.next()? {
        let id: i64 = row.get(0)?;
        let first = (id - start) as u64;
        found.extend(open.filter(|&open| open < first).map(|open| [open, first]));
        let whole = decode(book, id, row.get_ref(1)?.as_blob()?);
        open = whole.is_err().then_some(first);
    }
    found.extend(open.map(|open| [open, 1 << KEY_BITS]));
    Ok(found)
}
/// Drops the row at `first` and puts these pairs into its keys. They are sorted.
pub(super) fn replace(db: &Connection, book: i64, first: u64, pairs: &[Pair]) -> Result<()> {
    db.prepare_cached("DELETE FROM book_key WHERE id=?")?
        .execute([number(book, first)?])?;
    if first == 0 {
        save(db, book, 0, vec![])?;
    }
    change(db, book, &[], pairs)
}

/// Adds one group of sorted keys to an index that has only lower ones.
pub(super) fn append(db: &Connection, book: i64, group: i64, pairs: &[Pair]) -> Result<()> {
    if let Some(&(key, _)) = pairs.first() {
        write(
            db,
            book,
            if group == 0 { 0 } else { key },
            pairs,
            PART_BYTES,
        )
    } else if group == 0 {
        save(db, book, 0, vec![])
    } else {
        Ok(())
    }
}

/// Every pair of one group, ascending.
pub(super) fn each(db: &Connection, book: i64, group: i64) -> Result<Vec<Pair>> {
    let width = 1u64 << (KEY_BITS - GROUPS.ilog2());
    let (from, until) = (group as u64 * width, (group as u64 + 1) * width);
    let mut found = Vec::new();
    let mut key = from;
    while key < until {
        let row = load(db, book, key)?;
        found.extend(row.pairs.iter().filter(|p| (from..until).contains(&p.0)));
        key = row.end;
    }
    Ok(found)
}

fn write(db: &Connection, book: i64, first: u64, pairs: &[Pair], limit: usize) -> Result<()> {
    let mut whole = Vec::new();
    let mut last = first;
    for &(key, session) in pairs {
        put(&mut whole, key - last);
        put(&mut whole, session.into());
        last = key;
    }
    if whole.len() <= limit {
        return save(db, book, first, whole);
    }
    let share = whole.len().div_ceil(whole.len().div_ceil(PART_BYTES));
    let mut data = Vec::new();
    let (mut row, mut last) = (first, first);
    for &(key, session) in pairs {
        if data.len() >= share && key != last {
            save(db, book, row, std::mem::take(&mut data))?;
            (row, last) = (key, key);
        }
        put(&mut data, key - last);
        put(&mut data, session.into());
        last = key;
    }
    save(db, book, row, data)
}

fn seal(id: i64) -> Seal {
    Seal {
        role: Role::Identity,
        id,
    }
}

fn save(db: &Connection, book: i64, first: u64, pairs: Vec<u8>) -> Result<()> {
    let id = number(book, first)?;
    let mut data = Seal::space();
    data.extend(pairs);
    seal(id).close(&mut data);
    db.prepare_cached("INSERT OR REPLACE INTO book_key VALUES(?,?)")?
        .execute(params![id, data])?;
    Ok(())
}
