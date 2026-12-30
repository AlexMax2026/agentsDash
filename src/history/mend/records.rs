//! Damaged records: which they are, and where a good copy of one is.
use super::*;
use crate::history::{
    derive::session::{Names, header, of_key},
    facts::{
        Dating, Kind, Row,
        events::{self, Codec},
    },
    follow,
};
use rusqlite::{Transaction, params};

type Id = [u8; 16];

#[derive(Clone)]
struct Stored {
    id: i64,
    book: i64,
    uid: Id,
    kind: i64,
    key: Vec<u8>,
    month: i64,
    life: i64,
    number: i64,
    format: u32,
    hash: Id,
    body: Option<Vec<u8>>,
}
const COLUMNS: &str =
    "r.id,r.book,b.uid,r.kind,r.key,r.month,r.life,r.number,r.format,r.hash,r.body
    FROM record r JOIN book b ON b.id=r.book";
impl Stored {
    fn read(r: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get(0)?,
            book: r.get(1)?,
            uid: r.get(2)?,
            kind: r.get(3)?,
            key: r.get(4)?,
            month: r.get(5)?,
            life: r.get(6)?,
            number: r.get(7)?,
            format: r.get(8)?,
            hash: r.get(9)?,
            body: r.get(10)?,
        })
    }
    fn get(db: &Connection, id: i64) -> Result<Option<Self>> {
        let sql = format!("SELECT {COLUMNS} WHERE r.id=?");
        Ok(db
            .prepare_cached(&sql)?
            .query_row([id], Self::read)
            .optional()?)
    }
    fn sound(&self) -> bool {
        let row = Row {
            kind: self.kind,
            key: &self.key,
            month: self.month,
            format: self.format,
            body: self.body.as_deref(),
        };
        let checked = row.verify(&self.uid, self.life, self.number, self.hash);
        checked.is_ok()
    }
    /// Takes the place of the row with this number, which can have another key so far.
    fn write(&self, db: &Connection, held: &Self) -> Result<()> {
        db.prepare_cached(
            "UPDATE record SET kind=?,key=?,month=?,life=?,number=?,format=?,hash=?,body=? WHERE id=?",
        )?
        .execute(params![
            self.kind,
            self.key,
            self.month,
            self.life,
            self.number,
            self.format,
            self.hash,
            self.body,
            held.id
        ])?;
        for row in [self, held] {
            db.prepare_cached("DELETE FROM missing WHERE book=? AND kind=? AND key=?")?
                .execute(params![held.book, row.kind, row.key])?;
        }
        Ok(())
    }
    fn missing(&self, db: &Connection) -> Result<bool> {
        Ok(db
            .prepare_cached("SELECT 1 FROM missing WHERE book=? AND kind=? AND key=?")?
            .exists(params![self.book, self.kind, self.key])?)
    }
}

/// What the month still knows of the one row in it that cannot be read.
fn proven(db: &Connection, row: &Stored) -> Result<Option<Id>> {
    let sum: Option<Id> = db
        .prepare_cached("SELECT sum FROM proof WHERE book=? AND kind=? AND month=?")?
        .query_row(params![row.book, row.kind, row.month], |r| r.get(0))
        .optional()?;
    let Some(sum) = sum else { return Ok(None) };
    let mut query = db.prepare_cached(
        "SELECT hash FROM record r WHERE book=?1 AND kind=?2 AND month=?3 AND id<>?4 AND NOT EXISTS(
           SELECT 1 FROM missing m WHERE m.book=r.book AND m.kind=r.kind AND m.key=r.key)
         UNION ALL SELECT hash FROM missing WHERE book=?1 AND kind=?2 AND month=?3",
    )?;
    let mut left = u128::from_le_bytes(sum);
    for hash in query.query_map(params![row.book, row.kind, row.month, row.id], |r| {
        r.get::<_, Id>(0)
    })? {
        left = left.wrapping_sub(u128::from_le_bytes(hash?));
    }
    Ok(Some(left.to_le_bytes()))
}

/// Repairs a damaged record from what is on this computer, or names it in `missing`. `at` is where
/// its block says that it belongs. True when it is good now.
fn repair(
    db: &Connection,
    backup: Option<&Connection>,
    held: &Stored,
    at: Option<(&[u8], i64, i64)>,
) -> Result<bool> {
    let mut row = held.clone();
    if let Some((key, month, number)) = at {
        (row.kind, row.key, row.month) = (Kind::Events as i64, key.to_vec(), month);
        if !row.sound() {
            row.number = number;
        }
    }
    if !row.sound()
        && let Some(hash) = proven(db, &row)?
    {
        let proven = Stored {
            hash,
            ..row.clone()
        };
        if proven.sound() {
            row = proven;
        }
    }
    if !row.sound()
        && let Some(backup) = backup
        && let Some(saved) = saved(backup, &row)?
    {
        row = saved;
    }
    if row.sound() {
        row.write(db, held)?;
        return Ok(true);
    }
    // Nothing is ever written over its bytes. A key that changed would hide them.
    if row.key != held.key {
        db.prepare_cached("UPDATE OR IGNORE record SET key=? WHERE id=?")?
            .execute(params![row.key, held.id])?;
    }
    db.prepare_cached("INSERT OR IGNORE INTO missing VALUES(?,?,?,?,?,?,?,?)")?
        .execute(params![
            row.book, row.kind, row.key, row.month, row.life, row.number, row.format, row.hash
        ])?;
    Ok(false)
}
/// The same row as the backup has it. Its number tells it apart when the hash changed.
fn saved(backup: &Connection, row: &Stored) -> Result<Option<Stored>> {
    let sql = format!("SELECT {COLUMNS} WHERE b.uid=? AND (r.id=? OR r.kind=? AND r.key=?)");
    let mut query = backup.prepare_cached(&sql)?;
    let mut found = query
        .query_map(params![row.uid, row.id, row.kind, row.key], Stored::read)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut query = backup.prepare_cached(
        "SELECT r.month,r.life,r.number,r.format,r.hash,r.body FROM replaced r JOIN book b ON b.id=r.book
         WHERE b.uid=? AND r.kind=? AND r.key=? AND r.hash=?",
    )?;
    let older = query.query_map(params![row.uid, row.kind, row.key, row.hash], |r| {
        Ok(Stored {
            month: r.get(0)?,
            life: r.get(1)?,
            number: r.get(2)?,
            format: r.get(3)?,
            hash: r.get(4)?,
            body: r.get(5)?,
            ..row.clone()
        })
    })?;
    found.extend(older.collect::<rusqlite::Result<Vec<_>>>()?);
    let same = |saved: &Stored| {
        saved.sound()
            && (saved.hash == row.hash
                || saved.id == row.id && (saved.life, saved.number) == (row.life, row.number))
    };
    Ok(found.into_iter().find(same))
}

pub(super) enum Single {
    /// Good, or already named.
    Known,
    Changed,
    /// It belongs to a session, which is mended as a whole.
    Of(u32),
}
pub(super) fn single(db: &Connection, backup: Option<&Connection>, id: i64) -> Result<Single> {
    let Some(held) = Stored::get(db, id)? else {
        return Ok(Single::Known);
    };
    let block: Option<u32> = db
        .prepare_cached("SELECT session FROM block WHERE id=?")?
        .query_row([id], |r| r.get(0))
        .optional()?;
    if let Some(session) = block {
        return Ok(Single::Of(session));
    }
    if held.kind == Kind::Events as i64
        && let Ok((session, _)) = of_key(&held.key)
        && let Some(id) = number(db, session.app.number(), &session.thread)?
    {
        return Ok(Single::Of(id));
    }
    let known = held.missing(db)?;
    // The rows of a copy come back with an exchange, which knows what they change.
    let backup = backup.filter(|_| held.book == 1 || !known);
    if held.sound() && !known || known && backup.is_none() {
        return Ok(Single::Known);
    }
    let good = repair(db, backup, &held, None)?;
    Ok(match good || !known {
        true => Single::Changed,
        false => Single::Known,
    })
}
fn number(db: &Connection, app: u32, thread: &str) -> Result<Option<u32>> {
    Ok(db
        .prepare_cached("SELECT id FROM session WHERE app=? AND thread=?")?
        .query_row(params![app, thread], |r| r.get(0))
        .optional()?)
}

pub(super) fn missing(db: &Connection) -> Result<Vec<Damaged>> {
    let mut query = db.prepare_cached(
        "SELECT m.kind,m.key,r.id FROM missing m
         LEFT JOIN record r ON r.book=m.book AND r.kind=m.kind AND r.key=m.key WHERE m.book=1",
    )?;
    let mut rows = query.query([])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        if row.get::<_, i64>(0)? == Kind::Events as i64 {
            let Ok((session, _)) = of_key(row.get_ref(1)?.as_blob()?) else {
                continue;
            };
            let id = number(db, session.app.number(), &session.thread)?;
            found.extend(id.map(Damaged::Session));
        } else {
            found.extend(row.get::<_, Option<i64>>(2)?.map(Damaged::Row));
        }
    }
    found.dedup();
    Ok(found)
}

/// Sets aside whatever of this computer's part of a session cannot be read, and repairs what the
/// backup has. True when its logs have to be read again.
pub(super) fn inspect(
    db: &Transaction<'_>,
    backup: Option<&Connection>,
    codec: &mut Codec,
    session: u32,
) -> Result<bool> {
    let header = header(db, session)?;
    let [first, end] = crate::history::derive::span(&header)?;
    let mut query = db.prepare_cached(
        "SELECT id,NULL,NULL,NULL FROM record WHERE book=1 AND kind=1 AND key>=?1 AND key<?2
           AND id NOT IN (SELECT id FROM block WHERE book=1 AND session=?3)
         UNION ALL SELECT id,day,start,number FROM block WHERE book=1 AND session=?3",
    )?;
    let blocks = query
        .query_map(params![first, end, session], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<rusqlite::Result<Vec<(i64, Option<i64>, Option<i64>, Option<i64>)>>>()?;
    let mut again = false;
    let mut names = Names::new(db);
    for (id, day, start, number) in blocks {
        let Some(held) = Stored::get(db, id)?.filter(|row| row.book == 1) else {
            continue;
        };
        if !held.sound() || held.missing(db)? {
            let at = (|| {
                let (day, start) = (day?.try_into().ok()?, start?.try_into().ok()?);
                let key = events::event_key(&header, day, start);
                events::parse_key(&key).ok()?;
                Some((key, Dating::Day.month(day.into()).ok()?, number?))
            })();
            let at = at
                .as_ref()
                .map(|(key, month, number)| (&key[..], *month, *number));
            repair(db, backup, &held, at)?;
        }
        again |= place(db, backup, codec, &mut names, id)?;
    }

    let mut query = db.prepare_cached(
        "SELECT id,day,start,payload,hash FROM pending WHERE book=1 AND session=?",
    )?;
    let mut rows = query.query([session])?;
    let mut gone = Vec::new();
    while let Some(row) = rows.next()? {
        let (id, day, start) = (row.get(0)?, row.get(1)?, row.get(2)?);
        let data = row.get_ref(3)?.as_blob()?;
        let sound = super::super::write::digest(session, day, start, id, data)
            == row.get_ref(4)?.as_blob()?;
        // What was to change a damaged block cannot be told apart from it.
        let lost = db
            .prepare_cached("SELECT 1 FROM missing WHERE book=1 AND kind=1 AND key=?")?
            .exists([events::event_key(&header, day, start)])?;
        if !sound || lost {
            gone.push(id);
        }
    }
    for id in gone {
        db.prepare_cached("DELETE FROM pending WHERE id=?")?
            .execute([id])?;
        again = true;
    }
    Ok(again)
}

/// Makes the positions of a good block readable. True when they are not known any more.
fn place(
    db: &Connection,
    backup: Option<&Connection>,
    codec: &mut Codec,
    names: &mut Names<'_>,
    id: i64,
) -> Result<bool> {
    let Some(row) = Stored::get(db, id)?.filter(|row| row.kind == Kind::Events as i64) else {
        return Ok(false);
    };
    let Some(body) = row.body.as_deref().filter(|_| row.format == 1) else {
        return Ok(false);
    };
    if row.missing(db)? {
        return Ok(false);
    }
    let read = |db: &Connection| -> Result<Option<Vec<u8>>> {
        Ok(db
            .prepare_cached("SELECT data FROM place WHERE id=?")?
            .query_row([id], |r| r.get(0))
            .optional()?
            .flatten())
    };
    let files = |codec: &mut Codec, names: &mut Names<'_>, place: &[u8]| -> Result<bool> {
        for file in follow::event_files(codec, names, &row.key, body, place)? {
            if !db
                .prepare_cached("SELECT 1 FROM file WHERE id=?")?
                .exists([file])?
            {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let mut good = |place: &Option<Vec<u8>>| {
        let place = place.as_deref();
        place.is_some_and(|place| files(codec, names, place).unwrap_or(false))
    };
    if good(&read(db)?) {
        return Ok(false);
    }
    let same = backup.filter(|backup| {
        let saved = Stored::get(backup, id);
        saved.is_ok_and(|saved| saved.is_some_and(|saved| saved.hash == row.hash))
    });
    let saved = same.map(read).transpose()?.flatten();
    let known = good(&saved);
    let data = match saved.filter(|_| known) {
        Some(saved) => saved,
        None => follow::unplaced(codec, names, &follow::logs(db)?, &row.key, body)?,
    };
    db.prepare_cached("INSERT OR REPLACE INTO place VALUES(?,?)")?
        .execute(params![id, data])?;
    Ok(!known)
}

pub(super) fn gaps(db: &Connection, session: u32) -> Result<Vec<(Vec<u8>, i64)>> {
    let [first, end] = crate::history::derive::span(&header(db, session)?)?;
    Ok(db
        .prepare_cached(
            "SELECT key,month FROM missing WHERE book=1 AND kind=1 AND key>=? AND key<? ORDER BY key",
        )?
        .query_map([first, end], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

pub(super) fn keys(db: &Connection, codec: &mut Codec, session: u32) -> Result<Vec<u64>> {
    let header = header(db, session)?;
    let [first, end] = crate::history::derive::span(&header)?;
    let mut names = Names::new(db);
    let mut query = db.prepare_cached(
        "SELECT r.key,r.body FROM record r WHERE r.book=1 AND r.kind=1 AND r.format=1
         AND r.key>=? AND r.key<? AND r.body IS NOT NULL AND NOT EXISTS(
           SELECT 1 FROM missing m WHERE m.book=1 AND m.kind=1 AND m.key=r.key)",
    )?;
    let mut rows = query.query([first, end])?;
    let mut keys = Vec::new();
    while let Some(row) = rows.next()? {
        let (_, day) = of_key(row.get_ref(0)?.as_blob()?)?;
        let body = row.get_ref(1)?.as_blob()?;
        let part = codec.decode(
            body,
            None,
            &header,
            day,
            &mut Default::default(),
            &mut names,
        )?;
        keys.extend(part.facts.iter().map(|fact| fact.key));
    }
    keys.sort_unstable();
    keys.dedup();
    Ok(keys)
}

pub(super) fn reread(db: &Connection, codec: &mut Codec, session: u32) -> Result<()> {
    let header = header(db, session)?;
    db.prepare_cached("UPDATE file SET parser=0 WHERE app=? AND instr(name,?)>0")?
        .execute(params![header.app.number(), header.thread])?;
    for (key, _) in gaps(db, session)? {
        let place: Option<Vec<u8>> = db
            .prepare_cached(
                "SELECT p.data FROM record r JOIN place p ON p.id=r.id
                 WHERE r.book=1 AND r.kind=1 AND r.key=?",
            )?
            .query_row([key], |r| r.get(0))
            .optional()?;
        // Damaged positions name no log.
        for file in place
            .and_then(|place| events::files(codec, &place).ok())
            .unwrap_or_default()
        {
            db.prepare_cached("UPDATE file SET parser=0 WHERE id=?")?
                .execute([file])?;
        }
    }
    Ok(())
}
