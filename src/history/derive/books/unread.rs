//! Records of a copy that this version keeps and passes on, but cannot read: of a newer format or
//! client, or with contents that mean nothing here. They do not count, and a page names them. A
//! version that reads them has another `RULE`, so it looks at every one again.
use super::*;
use crate::history::facts::{choices, damage};

/// None for what cannot be read. A failure of the database stays one.
pub(in crate::history::derive) fn known<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if damage::failed(&error) => Err(error),
        Err(_) => Ok(None),
    }
}

pub(in crate::history::derive) fn set(
    db: &Connection,
    book: i64,
    kind: i64,
    key: &[u8],
    unread: bool,
) -> Result<()> {
    let sql = match unread {
        true => "INSERT OR IGNORE INTO unread VALUES(?,?,?)",
        false => "DELETE FROM unread WHERE book=? AND kind=? AND key=?",
    };
    db.prepare_cached(sql)?.execute(params![book, kind, key])?;
    Ok(())
}

/// Whether this version can use a record. The body of one with events tells `replica::load`.
/// A kind that is unknown here is in the sums of the book already.
pub(in crate::history::derive) fn readable(
    kind: i64,
    key: &[u8],
    format: u32,
    body: Option<&[u8]>,
) -> bool {
    let (Ok(kind), Some(body)) = (Kind::try_from(kind), body) else {
        return true;
    };
    let client = || App::from_number(Reader::new(key).number()).is_some();
    format == 1
        && match kind {
            Kind::Events => session::of_key(key).is_ok(),
            Kind::Session => of_session(key).is_ok() && session::Metadata::read(Some(body)).is_ok(),
            Kind::Run => crate::activity::totals::history::readable(key, body),
            Kind::Choice => choices::readable(key, body),
            Kind::Limits | Kind::Signin | Kind::Account => client(),
            _ => true,
        }
}

/// The client and the thread at the start of a key.
pub(in crate::history::derive) fn of_session(key: &[u8]) -> Result<(u32, String)> {
    let mut reader = Reader::new(key);
    let app = reader.number();
    let thread = std::str::from_utf8(facts::take(&mut reader)?)?;
    App::from_number(app).context("Unknown client")?;
    Ok((app, thread.into()))
}

/// Looks at everything but events.
pub(in crate::history::derive) fn others(db: &Connection, book: i64) -> Result<()> {
    db.execute("DELETE FROM unread WHERE book=? AND kind<>1", [book])?;
    let mut query =
        db.prepare("SELECT kind,key,format,body FROM record WHERE book=? AND kind<>1")?;
    let mut rows = query.query([book])?;
    while let Some(row) = rows.next()? {
        let (kind, key) = (row.get(0)?, row.get_ref(1)?.as_blob()?);
        if !readable(kind, key, row.get(2)?, row.get_ref(3)?.as_blob_or_null()?) {
            set(db, book, kind, key, true)?;
        }
    }
    Ok(())
}

pub(crate) fn kinds(db: &Connection, book: i64) -> Result<BTreeSet<i64>> {
    if !db.table_exists(None, "unread")? {
        return Ok(BTreeSet::new());
    }
    Ok(db
        .prepare_cached("SELECT DISTINCT kind FROM unread WHERE book=?")?
        .query_map([book], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
