//! How the derived tables follow the complete books of other computers.
//!
//! ```text
//! a copy is complete -> INDEXING  its sessions one by one, then their keys in order
//!                    -> MATCHING  events and sessions that a counted book has as well
//!                    -> MIXING    those sessions over all books, beside the visible rows
//!                    -> READY     one small transaction makes the book count
//! a later page, a change here, a book that goes -> the sessions it touches, at once
//! ```
//!
//! Each step is one transaction and says in `derived` what comes next, so a restart goes on
//! where the last one ended. One book after the other gets ready. Until then no
//! reader counts it, and its own pages only name the sessions to derive again.
//!
//! A session is stored once: in `block` and `sum` while one book has it alone, else in the
//! `mixed` tables. Its number is the one of `session`, where a session without events on this
//! computer keeps `next` 0 and so stays invisible to the reader of this computer.
mod change;
mod leave;
mod ready;
pub(super) mod unread;

use super::{
    facts::damage,
    keys::{self, Pair},
    mixed::{self, Book, Index},
    replica::{self, Tools},
    *,
};
use crate::history::write::read_runs;

pub(crate) use super::mixed::{origin, shares};
pub(super) use change::again;
pub(crate) use change::{Changes, Held, folded, here};
pub(super) use leave::reset;
pub(crate) use leave::{forget, replace};
pub(crate) use ready::{advance, settle};
pub(crate) use unread::kinds as unread;

const INDEXING: i64 = 0;
const MATCHING: i64 = 1;
const MIXING: i64 = 2;
const READY: i64 = 3;
/// Rises when the same records give other rows. Copies with another one are derived again.
const RULE: i64 = 514;
pub(crate) struct Counted {
    pub id: i64,
    pub uid: [u8; 16],
    /// When it began to count. Another number means that days can be gone without a trace.
    pub since: i64,
    /// The number of its last change. Those of other computers share one sequence.
    pub revision: i64,
}

fn present(db: &Connection) -> Result<bool> {
    Ok(db.table_exists(None, "derived")?)
}

/// This computer first, then every complete copy whose derived tables are complete too.
pub(crate) fn counted(db: &Connection) -> Result<Vec<Counted>> {
    let mut found = vec![Counted {
        id: 1,
        uid: db.query_row("SELECT uid FROM book WHERE id=1", [], |r| r.get(0))?,
        since: 0,
        revision: store::meta::int(db, "revision")?.unwrap_or(0),
    }];
    if present(db)? {
        let mut query = db.prepare_cached(
            "SELECT b.id,b.uid,d.cursor,d.revision FROM derived d JOIN book b ON b.id=d.book
             WHERE b.role=2 AND d.state=? AND d.rule=? ORDER BY b.uid",
        )?;
        let rows = query.query_map([READY, RULE], |r| {
            Ok(Counted {
                id: r.get(0)?,
                uid: r.get(1)?,
                since: r.get(2)?,
                revision: r.get(3)?,
            })
        })?;
        for row in rows {
            found.push(row?);
        }
    }
    Ok(found)
}

pub(crate) fn mixed(db: &Connection) -> Result<Option<i64>> {
    if !present(db)? {
        return Ok(None);
    }
    Ok(db
        .query_row(
            "SELECT revision FROM derived WHERE book=0 AND EXISTS(SELECT 1 FROM mixed)",
            [],
            |r| r.get(0),
        )
        .optional()?)
}

/// The last change of the events here and of those in the other books, with the days that changed
/// after the ones that are known.
pub(crate) fn changed(db: &Connection, known: [i64; 2]) -> Result<([i64; 2], BTreeSet<u32>)> {
    let mut last = known;
    let mut days = BTreeSet::new();
    let tables = [Some("day"), present(db)?.then_some("book_day")];
    for (table, last) in tables.iter().zip(&mut last) {
        let Some(table) = table else { continue };
        let mut query = db.prepare_cached(&format!(
            "SELECT day,revision FROM {table} WHERE revision>?"
        ))?;
        let mut rows = query.query([*last])?;
        while let Some(row) = rows.next()? {
            days.insert(row.get(0)?);
            *last = row.get::<_, i64>(1)?.max(*last);
        }
    }
    Ok((last, days))
}

pub(crate) fn others_with(db: &Connection, key: u64) -> Result<Vec<[u8; 16]>> {
    let owners = BTreeMap::new();
    let mut all = index(db, &owners, None)?;
    all.books.retain(|(book, _)| *book != 1);
    let holders = match all.holders(&[key]) {
        Ok(holders) => holders,
        Err(error) => {
            // The page goes on without this line.
            let what = damage::found(&error).ok_or(error)?;
            damage::note(db, what);
            return Ok(Vec::new());
        }
    };
    let books = all.books.iter();
    let books = books.filter(|(book, _)| holders.iter().any(|holder| holder.book == *book));
    Ok(books.map(|(_, uid)| *uid).collect())
}

pub(crate) fn rule() -> i64 {
    RULE
}

pub(crate) fn waiting(db: &Connection) -> Result<bool> {
    if !present(db)? {
        let sql = "SELECT EXISTS(SELECT 1 FROM book WHERE role=2)";
        return Ok(db.query_row(sql, [], |r| r.get(0))?);
    }
    Ok(db
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM book WHERE role=2
             AND id NOT IN (SELECT book FROM derived WHERE state=? AND rule=?))",
        )?
        .query_row([READY, RULE], |r| r.get(0))?)
}

struct Coming {
    book: i64,
    uid: [u8; 16],
    state: i64,
    cursor: i64,
}
fn coming(db: &Connection) -> Result<Option<Coming>> {
    Ok(db
        .prepare_cached(
            "SELECT b.id,b.uid,d.state,d.cursor FROM derived d JOIN book b ON b.id=d.book
             WHERE d.state<? ORDER BY d.state DESC LIMIT 1",
        )?
        .query_row([READY], |r| {
            Ok(Coming {
                book: r.get(0)?,
                uid: r.get(1)?,
                state: r.get(2)?,
                cursor: r.get(3)?,
            })
        })
        .optional()?)
}

fn move_to(db: &Connection, book: i64, state: i64, cursor: i64) -> Result<()> {
    db.prepare_cached("UPDATE derived SET state=?,cursor=? WHERE book=?")?
        .execute([state, cursor, book])?;
    Ok(())
}

/// The copies with a complete index of keys. One that is damaged while it is made starts over.
pub(super) fn indexed(db: &Connection) -> Result<Vec<i64>> {
    if !present(db)? {
        return Ok(Vec::new());
    }
    Ok(db
        .prepare_cached("SELECT book FROM derived WHERE book>0 AND state>? AND rule=?")?
        .query_map([INDEXING, RULE], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

fn number(db: &Connection, dims: &mut Dims, app: u32, thread: &str) -> Result<u32> {
    let app = App::from_number(app).context("Unknown event client")?;
    Ok(dims.session(db, app, thread)?.id)
}
/// Whether the bytes of a stored record are those that it came with. One that is not there is.
fn intact(db: &Connection, book: i64, kind: i64, key: &[u8]) -> Result<bool> {
    let mut query = db.prepare_cached(
        "SELECT r.month,r.format,r.body,r.life,r.number,r.hash,b.uid
         FROM record r JOIN book b ON b.id=r.book WHERE r.book=? AND r.kind=? AND r.key=?",
    )?;
    let mut rows = query.query(params![book, kind, key])?;
    let Some(r) = rows.next()? else {
        return Ok(true);
    };
    let row = facts::Row {
        kind,
        key,
        month: r.get(0)?,
        format: r.get(1)?,
        body: r.get_ref(2)?.as_blob_or_null()?,
    };
    Ok(row
        .verify(&r.get(6)?, r.get(3)?, r.get(4)?, r.get(5)?)
        .is_ok())
}
fn enqueue(db: &Connection, book: i64, session: u32) -> Result<()> {
    db.prepare_cached("INSERT OR IGNORE INTO deriving VALUES(?,?)")?
        .execute(params![book, session])?;
    Ok(())
}

fn index<'a>(
    db: &'a Connection,
    owners: &'a BTreeMap<u64, Option<u32>>,
    more: Option<&Coming>,
) -> Result<Index<'a>> {
    let mut books: Vec<Book> = counted(db)?.iter().map(|b| (b.id, b.uid)).collect();
    books.extend(more.map(|next| (next.book, next.uid)));
    books.sort_unstable_by_key(|book| book.1);
    Ok(Index { db, books, owners })
}

fn run_id(book: i64, session: u32) -> i64 {
    book << 24 | i64::from(session)
}

/// The days on which a session has rows that are not mixed, with what is still pending here.
fn plain_days(db: &Connection, session: u32) -> Result<BTreeSet<u32>> {
    let mut days = db
        .prepare_cached("SELECT day FROM block WHERE session=?")?
        .query_map([session], |r| r.get(0))?
        .collect::<rusqlite::Result<BTreeSet<u32>>>()?;
    if db.table_exists(None, "preview_sum")? {
        let mut query = db.prepare_cached("SELECT id FROM preview_sum WHERE id>>23&16777215=?")?;
        for id in query.query_map([session], |r| r.get(0))? {
            days.insert(EventId::unpack(id?)?.day);
        }
    }
    Ok(days)
}

fn assembled(db: &Connection, session: u32) -> Result<Option<i64>> {
    Ok(db
        .prepare_cached("SELECT stamp FROM mixed WHERE session=?")?
        .query_row([session], |r| r.get(0))
        .optional()?)
}

fn tick(db: &Connection) -> Result<i64> {
    Ok(db
        .prepare_cached("UPDATE derived SET cursor=cursor+1 WHERE book=0 RETURNING cursor")?
        .query_row([], |r| r.get(0))?)
}

/// Book 0 holds the mixed sessions.
pub(super) fn bump(db: &Connection, book: i64, days: impl IntoIterator<Item = u32>) -> Result<()> {
    let mut days = days.into_iter().peekable();
    if days.peek().is_none() {
        return Ok(());
    }
    let revision = tick(db)?;
    for day in days {
        db.prepare_cached("INSERT OR REPLACE INTO book_day VALUES(?,?,?)")?
            .execute(params![book, day, revision])?;
    }
    db.prepare_cached("UPDATE derived SET revision=? WHERE book=?")?
        .execute([revision, book])?;
    Ok(())
}

fn discard(db: &Connection, stamps: &str, value: impl rusqlite::ToSql) -> Result<()> {
    let stamps: Vec<i64> = db
        .prepare_cached(stamps)?
        .query_map([value], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for stamp in stamps {
        mixed::remove(db, stamp)?;
    }
    Ok(())
}
