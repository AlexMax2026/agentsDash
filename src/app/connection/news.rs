//! What the last exchange with one computer did not bring. The rows of the own
//! book are told apart by when they go.
use super::{cadence::News, *};
use crate::history::{facts::Kind, follow};
use rusqlite::{Connection, OptionalExtension, params};

/// Where the history was when both sides had everything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Cursor {
    book: Id,
    life: i64,
    head: i64,
    statement: i64,
    /// The books of further computers that this one passes on.
    others: i64,
    /// Damaged rows, which any holder can bring back.
    missing: i64,
}
#[derive(Clone)]
pub(super) struct Reader {
    pub book: Id,
    pub refused: Vec<Id>,
    /// The key of the own session that is open there.
    pub session: Option<Vec<u8>>,
}
impl Cursor {
    pub fn read(db: &Connection, reader: &Reader) -> Result<Self> {
        let (own, life, head) = db
            .prepare_cached("SELECT uid,life,head FROM book WHERE id=1")?
            .query_row([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let mut others = 0i64;
        let mut q = db.prepare_cached("SELECT uid,head FROM book WHERE role=2")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let book: Id = r.get(0)?;
            if book != reader.book && !reader.refused.contains(&book) {
                others = others.saturating_add(r.get(1)?);
            }
        }
        Ok(Self {
            book: own,
            life,
            head,
            statement: follow::stated_db(db)?,
            others,
            missing: db
                .prepare_cached("SELECT count(*) FROM missing")?
                .query_row([], |r| r.get(0))?,
        })
    }
    pub fn news(old: Option<&Self>, db: &Connection, reader: &Reader) -> Result<News> {
        let new = Self::read(db, reader)?;
        let same = |old: &&Self| (old.book, old.life) == (new.book, new.life);
        let Some(old) = old.filter(same) else {
            // Another book or generation comes from a pairing or from an answer of
            // the user, which goes at once.
            return Ok(News {
                choice: old.is_some(),
                records: true,
                statement: true,
                ..News::default()
            });
        };
        let any = |sql: &str, params: &[&dyn rusqlite::ToSql]| -> Result<bool> {
            Ok(db.prepare_cached(sql)?.exists(params)?)
        };
        let written = any(
            "SELECT 1 FROM record WHERE book=1 AND number>? LIMIT 1",
            &[&old.head],
        )?;
        let journal = any("SELECT 1 FROM pending WHERE book=1 LIMIT 1", &[])?;
        let mut open = false;
        if let Some(key) = reader.session.as_ref().filter(|_| written || journal) {
            open = any(
                "SELECT 1 FROM record WHERE book=1 AND number>?1 AND kind IN(?2,?3)
                 AND substr(key,1,length(?4))=?4 LIMIT 1",
                &[
                    &old.head,
                    &(Kind::Events as i64),
                    &(Kind::Session as i64),
                    key,
                ],
            )?;
            if !open
                && journal
                && let Some(id) = local(db, key)?
            {
                open = any(
                    "SELECT 1 FROM pending WHERE book=1 AND session=? LIMIT 1",
                    &[&id],
                )?;
            }
        }
        Ok(News {
            // Numbers are wrong until such a row is back, so nobody waits for more news.
            choice: new.missing > old.missing
                || written
                    && any(
                        "SELECT 1 FROM record WHERE book=1 AND number>? AND kind=? LIMIT 1",
                        &[&old.head, &(Kind::Choice as i64)],
                    )?,
            open,
            records: written || journal || new.others != old.others || new.missing != old.missing,
            statement: new.statement != old.statement,
        })
    }
}
fn local(db: &Connection, key: &[u8]) -> Result<Option<i64>> {
    let mut r = crate::history::store::codec::Reader::new(key);
    let app = r.number();
    let thread = std::str::from_utf8(crate::history::facts::take(&mut r)?)?;
    Ok(db
        .prepare_cached("SELECT id FROM session WHERE app=? AND thread=?")?
        .query_row(params![app, thread], |r| r.get(0))
        .optional()?)
}
/// The computers whose history has the session that is open here.
pub(super) fn homes(db: &Connection, key: &[u8]) -> Result<Vec<Id>> {
    Ok(db
        .prepare_cached(
            "SELECT b.uid FROM book b WHERE b.role=2 AND EXISTS(SELECT 1 FROM record r
             WHERE r.book=b.id AND r.kind=? AND r.key=? AND r.body IS NOT NULL)",
        )?
        .query_map(params![Kind::Session as i64, key], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
