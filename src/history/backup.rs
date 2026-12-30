//! Copy one pinned snapshot, including its local positions, after the durability
//! barrier. Incomplete pages never replace the last verified backup.
mod dates;
mod salvage;
use super::{Folder, History, Snapshot, derive, facts, folder::Lease, follow, local::Id};
use crate::{
    history::store::{DAY, codec::Reader, dims::Dims, meta},
    infra::now,
};
use anyhow::{Context, Result, ensure};
pub(crate) use dates::{location, rewind, select, status, take};
use rusqlite::{Connection, params, params_from_iter, types::Value};
pub(crate) use salvage::rescue;

pub(crate) const SCHEMA:&str="
CREATE TABLE replaced(book,kind,key,month,life,number,format,hash,body,until,
 PRIMARY KEY(book,kind,key,life,number,hash)) WITHOUT ROWID;
CREATE TABLE log(id INTEGER PRIMARY KEY,app,dir,name,size,stamp,offset,guard,reader,bad,flags,born,reason);
CREATE TABLE saved(time INTEGER NOT NULL, checked INTEGER NOT NULL);
CREATE TABLE stage AS SELECT * FROM record WHERE 0;
";
const KEEP: i64 = 60 * DAY;
const PAGE: usize = 4 << 20;

pub(crate) fn copy(
    source: &Connection,
    dest: &Connection,
    select: &str,
    insert: &str,
) -> Result<usize> {
    let mut scan = source.prepare(select)?;
    let cols = scan.column_count();
    let mut rows = scan.query([])?;
    let mut write = dest.prepare(insert)?;
    let mut count = 0;
    while let Some(r) = rows.next()? {
        let values = (0..cols)
            .map(|i| r.get::<_, Value>(i))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        count += write.execute(params_from_iter(values))?;
    }
    Ok(count)
}

fn stage(snapshot: &Snapshot, dest: &Connection, weekly: bool) -> Result<usize> {
    let db = &snapshot.db;
    let uid: [u8; 16] = db.query_row("SELECT uid FROM book WHERE id=1 AND role=1", [], |r| {
        r.get(0)
    })?;
    let compatible: bool = dest.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM book WHERE id=1 AND uid<>?)",
        [uid],
        |r| r.get(0),
    )?;
    ensure!(compatible, "Backup belongs to another computer");
    let (life, head): (i64, i64) =
        db.query_row("SELECT life,head FROM book WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let newer: bool = dest.query_row(
        "SELECT EXISTS(SELECT 1 FROM book WHERE id=1 AND (life,head)>(?,?))",
        params![life, head],
        |r| r.get(0),
    )?;
    ensure!(!newer, "History is behind its backup");
    if weekly {
        snapshot.verify()?;
    }
    dest.execute_batch("DELETE FROM stage;CREATE TEMP TABLE present(id INTEGER PRIMARY KEY);")?;
    let mut scan=db.prepare("SELECT r.id,r.kind,r.key,r.month,r.life,r.number,r.format,r.hash,r.book,b.uid
        FROM record r JOIN book b ON b.id=r.book WHERE b.role IN(1,2) ORDER BY r.book,r.number,r.id")?;
    let mut rows = scan.query([])?;
    let mut page = 0;
    let mut changed = 0;
    let mut tx = dest.unchecked_transaction()?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let hash: [u8; 16] = r.get(7)?;
        tx.prepare_cached("INSERT INTO present VALUES(?)")?
            .execute([id])?;
        let same: bool = tx
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM record WHERE id=? AND hash=?)")?
            .query_row(params![id, hash], |r| r.get(0))?;
        if same {
            continue;
        }
        let kind: i64 = r.get(1)?;
        let body: Option<Vec<u8>> = db
            .prepare_cached("SELECT body FROM record WHERE id=?")?
            .query_row([id], |r| r.get(0))?;
        let row = facts::Row {
            kind,
            key: r.get_ref(2)?.as_blob()?,
            month: r.get(3)?,
            format: r.get(6)?,
            body: body.as_deref(),
        };
        let book: i64 = r.get(8)?;
        let life: i64 = r.get(4)?;
        let number: i64 = r.get(5)?;
        let damaged: bool = db
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM missing WHERE book=? AND kind=? AND key=?)",
            )?
            .query_row(params![book, kind, row.key], |r| r.get(0))?;
        if !damaged {
            let checked = row.verify(&r.get(9)?, life, number, hash);
            facts::damage::blame(checked, facts::Damaged::Row(id))?;
        }
        tx.prepare_cached("INSERT INTO stage VALUES(?,?,?,?,?,?,?,?,?,?)")?
            .execute(params![
                id, book, kind, row.key, row.month, life, number, row.format, hash, row.body
            ])?;
        page += row.body.map_or(0, <[u8]>::len) + row.key.len() + 96;
        changed += 1;
        if page >= PAGE {
            tx.commit()?;
            tx = dest.unchecked_transaction()?;
            page = 0;
        }
    }
    tx.commit()?;
    Ok(changed)
}
fn update(snapshot: &Snapshot, backup: &Connection, time: i64) -> Result<usize> {
    let src = &snapshot.db;
    let checked: i64 = backup.query_row("SELECT coalesce(max(checked),0) FROM saved", [], |r| {
        r.get(0)
    })?;
    let weekly = checked == 0 || time.saturating_sub(checked) >= 7 * DAY;
    let changed = stage(snapshot, backup, weekly)?;
    let previous: i64 =
        backup.query_row("SELECT coalesce(max(time),0) FROM saved", [], |r| r.get(0))?;
    let time = time.max(previous.saturating_add(1));
    let tx = backup.unchecked_transaction()?;
    dates::track(&tx, time)?;
    tx.execute("DELETE FROM replaced WHERE until<=?", [time])?;
    tx.execute("INSERT OR IGNORE INTO replaced SELECT book,kind,key,month,life,number,format,hash,body,? FROM record WHERE id IN (SELECT id FROM stage) OR id NOT IN (SELECT id FROM present)",[time+KEEP])?;
    tx.execute_batch("DELETE FROM record WHERE id IN (SELECT id FROM stage) OR id NOT IN (SELECT id FROM present);
        INSERT INTO record SELECT * FROM stage;DELETE FROM stage;
        DELETE FROM place WHERE id NOT IN (SELECT id FROM record WHERE kind=1 AND body IS NOT NULL);
        DELETE FROM log;DELETE FROM saved;")?;
    for (table, cols) in [
        ("book", 8),
        ("proof", 5),
        ("missing", 8),
        ("coverage", 5),
        ("settled", 3),
        ("start", 4),
    ] {
        tx.execute(&format!("DELETE FROM {table}"), [])?;
        let slots = vec!["?"; cols].join(",");
        // Do not save an unfinished first transfer or a comparison staging book.
        let id = if table == "book" { "id" } else { "book" };
        copy(
            src,
            &tx,
            &format!(
                "SELECT * FROM {table} WHERE {id} IN (SELECT id FROM book WHERE role IN (1,2))"
            ),
            &format!("INSERT INTO {table} VALUES({slots})"),
        )?;
    }
    copy(
        src,
        &tx,
        "SELECT id,data FROM place WHERE id IN (SELECT id FROM record WHERE book=1)",
        "INSERT INTO place VALUES(?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data WHERE data IS NOT excluded.data",
    )?;
    copy(
        src,
        &tx,
        "SELECT f.id,f.app,n.text,f.name,f.size,f.stamp,f.offset,f.guard,f.reader,f.bad,f.flags,f.born,f.reason FROM file f JOIN name n ON n.id=f.dir",
        "INSERT INTO log VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
    )?;
    tx.execute(
        "INSERT INTO saved VALUES(?,?)",
        params![time, if weekly { time } else { checked }],
    )?;
    tx.execute(
        "INSERT INTO version SELECT ?,life,head FROM book WHERE id=1",
        [time],
    )?;
    facts::verify(&tx)?;
    tx.commit()?;
    Ok(changed)
}
pub(crate) fn save(folder: &Folder, writer: &Connection) -> Result<usize> {
    // During take-back the previous complete backup must remain recoverable.
    if writer.query_row("SELECT role FROM book WHERE id=1", [], |r| {
        r.get::<_, i64>(0)
    })? == 4
    {
        return Ok(0);
    }
    let snap = folder.snapshot()?.context("Missing history")?;
    ensure!(
        facts::sync(writer)? >= snap.head()?,
        "Incomplete backup barrier"
    );
    let dest = location(folder)?;
    if given_up(&dest, writer)? {
        dest.retire_backup()?;
    }
    let db = dest.archive(true)?;
    // It follows a book only while that passes the check of any other holder.
    // The next start takes the later state back from it.
    ensure!(
        !follow::behind_db(writer, &db)?,
        "History is behind its backup"
    );
    let changed = update(&snap, &db, now()).inspect_err(|error| folder.suspect(error))?;
    drop(db);
    follow::purge_db(writer)?;
    dest.expire_backup(std::time::Duration::from_millis(KEEP as u64))?;
    Ok(changed)
}
/// A book that this computer wrote before it took over, or started, another one.
fn given_up(dest: &Folder, writer: &Connection) -> Result<bool> {
    if !dest.backup().try_exists()? {
        return Ok(false);
    }
    Ok(match owner(&dest.archive(false)?)? {
        Some(uid) => writer.query_row(
            "SELECT EXISTS(SELECT 1 FROM meta WHERE key='former:'||hex(?1))
                 AND NOT EXISTS(SELECT 1 FROM book WHERE id=1 AND uid=?1)",
            [uid],
            |r| r.get(0),
        )?,
        None => false,
    })
}
fn owner(backup: &Connection) -> Result<Option<Id>> {
    use rusqlite::OptionalExtension;
    Ok(backup
        .query_row(
            "SELECT uid FROM book WHERE id=1 AND role=1 AND EXISTS(SELECT 1 FROM saved)",
            [],
            |r| r.get(0),
        )
        .optional()?)
}
impl History {
    pub fn backup(&mut self) -> Result<usize> {
        self.fold_all()?;
        save(&self.folder, &self.db)
    }
    /// Checks the backup at every start, even when another computer was already used.
    /// Returns true when this file is older or from another branch.
    pub fn consult_backup(&mut self) -> Result<bool> {
        let place = location(&self.folder)?;
        if !place.backup().try_exists()? {
            return Ok(false);
        }
        let backup = place.archive(false)?;
        if owner(&backup)?.is_none() {
            return Ok(false);
        }
        self.fold_all()?;
        follow::consult_db(&self.db, &backup)
    }
    pub fn backup_due(&self, time: i64) -> Result<bool> {
        if !location(&self.folder)?.backup().try_exists()? {
            return Ok(true);
        }
        let db = location(&self.folder)?.archive(false)?;
        let last: i64 =
            db.query_row("SELECT coalesce(max(time),0) FROM saved", [], |r| r.get(0))?;
        Ok(time.saturating_sub(last) >= DAY)
    }
    pub fn undo_replacement(&mut self, kind: facts::Kind, key: &[u8]) -> Result<()> {
        let db = location(&self.folder)?.archive(false)?;
        let row=db.query_row("SELECT month,life,number,format,hash,body FROM replaced WHERE book=1 AND kind=? AND key=? AND until>? ORDER BY until DESC,life DESC,number DESC LIMIT 1",params![kind as i64,key,now()],|r|Ok(facts::Record{
            change:facts::Change{kind,key:key.to_vec(),month:r.get(0)?,format:r.get(3)?,body:r.get(5)?},
            life:r.get(1)?,number:r.get(2)?,hash:r.get(4)?
        }))?;
        row.verify(
            &self
                .db
                .query_row("SELECT uid FROM book WHERE id=1", [], |r| r.get(0))?,
        )?;
        self.apply(&[row.change])?;
        Ok(())
    }
}
impl Folder {
    /// The book that the backup of this folder belongs to.
    pub(crate) fn saved(&self) -> Result<Option<Id>> {
        let place = location(self)?;
        if !place.backup().try_exists()? {
            return Ok(None);
        }
        owner(&place.archive(false)?)
    }

    pub fn recover(&self) -> Result<History> {
        self.recover_with(self.lease()?)
    }
    pub(crate) fn recover_with(&self, lease: Lease) -> Result<History> {
        ensure!(
            !self.path().try_exists()?,
            "Restore requires an empty history destination"
        );
        let src = location(self)?.archive(false)?;
        facts::verify(&src)?;
        let uid = src.query_row("SELECT uid FROM book WHERE id=1", [], |r| r.get(0))?;
        self.initialize(uid, lease, |db| restore(&src, db))
    }
}

fn restore(src: &Connection, db: &mut Connection) -> Result<()> {
    let tx = db.transaction()?;
    populate(src, &tx)?;
    tx.commit()?;
    Ok(())
}

fn populate(src: &Connection, tx: &Connection) -> Result<()> {
    tx.execute_batch("DELETE FROM book; DELETE FROM start; DELETE FROM coverage;")?;
    for (table, cols) in [
        ("book", 8),
        ("record", 10),
        ("proof", 5),
        ("missing", 8),
        ("start", 4),
        ("settled", 3),
        ("coverage", 5),
        ("place", 2),
    ] {
        copy(
            src,
            tx,
            &format!("SELECT * FROM {table}"),
            &format!("INSERT INTO {table} VALUES({})", vec!["?"; cols].join(",")),
        )?;
    }
    let mut dims = Dims::new();
    // Restore local positions and file identity. No parser cursor is
    // backed up, so the next scan must explicitly reconstruct one.
    let mut logs=src.prepare("SELECT id,app,dir,name,size,stamp,offset,guard,reader,bad,flags,born,reason FROM log ORDER BY id")?;
    let mut rows = logs.query([])?;
    while let Some(r) = rows.next()? {
        let mut values = (0..13)
            .map(|n| r.get::<_, Value>(n))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        values[2] = Value::Integer(dims.name(tx, r.get_ref(2)?.as_str()?)?.into());
        tx.prepare_cached("INSERT INTO file(id,app,dir,name,size,stamp,offset,guard,reader,bad,flags,born,reason,parser) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,0)")?
                    .execute(params_from_iter(values))?;
    }
    settle(tx, &mut dims)
}

/// Everything that is derived from rows, after they were put into an empty file.
fn settle(tx: &Connection, dims: &mut Dims) -> Result<()> {
    let mut scan =
        tx.prepare("SELECT key FROM record WHERE book=1 AND kind=1 AND body IS NOT NULL")?;
    let mut rows = scan.query([])?;
    while let Some(r) = rows.next()? {
        let (app, thread, ..) = facts::events::parse_key(r.get_ref(0)?.as_blob()?)?;
        let app = crate::activity::adapters::App::from_number(app).context("Invalid session")?;
        dims.session(tx, app, thread)?;
    }
    drop(rows);
    let mut scan = tx.prepare(
        "SELECT key,body FROM record WHERE book=1 AND kind=2 AND body IS NOT NULL ORDER BY key",
    )?;
    let mut rows = scan.query([])?;
    while let Some(r) = rows.next()? {
        let mut key = Reader::new(r.get_ref(0)?.as_blob()?);
        let app =
            crate::activity::adapters::App::from_number(key.number()).context("Invalid session")?;
        let thread = std::str::from_utf8(facts::take(&mut key)?)?;
        facts::end(&key)?;
        let fields = facts::Fields::decode(r.get_ref(1)?.as_blob()?)?;
        let mut s = dims.session(tx, app, thread)?;
        derive::session::apply_metadata(tx, dims, &mut s, &fields)?;
    }
    derive::rebuild::build(tx)?;
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM book WHERE role=2)", [], |r| {
        r.get::<_, bool>(0)
    })? {
        follow::rebuild_db(tx)?;
    }
    meta::set_int(tx, "imported", 1)?;
    facts::verify(tx)?;
    Ok(())
}
