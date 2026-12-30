//! Recovery points are the local generation and high-water mark at publication.
//! A superseded row's expiry records the first backup that no longer had it.
use super::*;
use crate::history::facts::{Choice, Kind};
use serde_json::{Value as Json, json};
use std::path::Path;

const DESTINATION: &str = "backup.folder";

pub(super) fn track(tx: &Connection, time: i64) -> Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS version(time INTEGER PRIMARY KEY,life INTEGER,head INTEGER);
        CREATE TABLE IF NOT EXISTS old_place(hash BLOB PRIMARY KEY,data BLOB NOT NULL,until INTEGER NOT NULL) WITHOUT ROWID;
        INSERT OR IGNORE INTO version SELECT time,life,head FROM saved,book WHERE book.id=1;")?;
    tx.execute("DELETE FROM version WHERE time<=?", [time - KEEP])?;
    tx.execute("DELETE FROM old_place WHERE until<=?", [time])?;
    tx.execute(
        "INSERT OR IGNORE INTO old_place SELECT hash,data,? FROM record JOIN place USING(id)
        WHERE book=1 AND (id IN (SELECT id FROM stage) OR id NOT IN (SELECT id FROM present))",
        [time + KEEP],
    )?;
    Ok(())
}

fn setting(folder: &Folder) -> Result<String> {
    Ok(folder
        .local_snapshot()?
        .map(|l| l.get(DESTINATION))
        .transpose()?
        .flatten()
        .unwrap_or_default())
}
fn resolve(folder: &Folder, path: &str) -> Result<Folder> {
    if path.is_empty() {
        return Ok(folder.clone());
    }
    Folder::new(Path::new(path)).context("Backup folder is unavailable")
}
pub(crate) fn location(folder: &Folder) -> Result<Folder> {
    resolve(folder, &setting(folder)?)
}

pub(crate) fn select(folder: &Folder, db: &Connection, path: &str) -> Result<()> {
    let dest = resolve(folder, path)?;
    if dest.backup().try_exists()? {
        let uid = db.query_row("SELECT uid FROM book WHERE id=1", [], |r| {
            r.get::<_, [u8; 16]>(0)
        })?;
        check_owner(&dest.archive(false)?, &uid)?;
    }
    folder.local()?.set(DESTINATION, &path)?;
    meta::set_int(db, "last_backup", 0)?;
    Ok(())
}

fn check_owner(src: &Connection, uid: &[u8; 16]) -> Result<()> {
    let saved: [u8; 16] = src.query_row("SELECT uid FROM book WHERE id=1 AND role=1", [], |r| {
        r.get(0)
    })?;
    ensure!(*uid == saved, "Backup belongs to another computer");
    Ok(())
}

pub(crate) fn available(db: &Connection) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM record) OR EXISTS(SELECT 1 FROM pending)
        OR EXISTS(SELECT 1 FROM file) OR EXISTS(SELECT 1 FROM book WHERE id<>1 OR role<>1 OR owner IS NOT NULL OR head<>0)",[],|r|r.get(0))?)
}

pub(crate) fn status(folder: &Folder, db: Option<&Connection>) -> Result<Json> {
    let available = db.map(available).transpose()?.unwrap_or(false);
    let path = setting(folder)?;
    let mut result = json!({"folder":path,"available":available,"times":[]});
    let dates = || -> Result<Vec<i64>> {
        let archive = resolve(folder, &path)?;
        if !archive.backup().try_exists()? {
            return Ok(vec![]);
        }
        let src = archive.archive(false)?;
        let mut q = if crate::infra::has_table(&src, "version")? {
            src.prepare("SELECT time FROM version ORDER BY time DESC")?
        } else {
            src.prepare("SELECT time FROM saved ORDER BY time DESC")?
        };
        Ok(q.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    };
    match dates() {
        Ok(times) => result["times"] = json!(times),
        Err(_) => result["problem"] = json!("Cannot read the selected backup folder or file"),
    }
    Ok(result)
}

pub(crate) fn take(db: &mut Connection, file: &str) -> Result<()> {
    let file = Path::new(file);
    let source = Folder::new(file.parent().context("Select a backup file")?)?;
    ensure!(
        file.file_name() == source.backup().file_name(),
        "Choose backup.sqlite3"
    );
    let src = source.archive(false)?;
    facts::verify(&src)?;
    ensure!(
        src.query_row("SELECT EXISTS(SELECT 1 FROM saved)", [], |r| r
            .get::<_, bool>(0))?,
        "Incomplete backup"
    );
    let tx = db.transaction()?;
    ensure!(!available(&tx)?, "Takeover requires an empty computer");
    populate(&src, &tx)?;
    tx.execute_batch(
        "UPDATE book SET life=life+1,owner=NULL,hint=NULL WHERE id=1;
        INSERT OR REPLACE INTO start SELECT 1,head+1,life,randomblob(16) FROM book WHERE id=1;",
    )?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn rewind(folder: &Folder, writer: &mut Connection, time: i64) -> Result<usize> {
    let src = location(folder)?.archive(false)?;
    let uid = writer.query_row("SELECT uid FROM book WHERE id=1 AND role=1", [], |r| {
        r.get::<_, [u8; 16]>(0)
    })?;
    check_owner(&src, &uid)?;
    let (life, head): (i64, i64) = if crate::infra::has_table(&src, "version")? {
        src.query_row("SELECT life,head FROM version WHERE time=?", [time], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
    } else {
        src.query_row(
            "SELECT life,head FROM book,saved WHERE book.id=1 AND time=?",
            [time],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?
    };
    let tx = writer.transaction()?;
    ensure!(
        !tx.query_row("SELECT EXISTS(SELECT 1 FROM pending)", [], |r| r
            .get::<_, bool>(0))?,
        "History is busy"
    );
    let mut changed = 0;
    let mut rebuild = false;
    let mut q=src.prepare("SELECT kind,key,month,life,number,format,hash,body,p.data FROM record r LEFT JOIN place p ON r.id=p.id
        WHERE book=1 AND (life,number)<=(?1,?2)")?;
    let mut rows = q.query(params![life, head])?;
    let mut replay = |r: &rusqlite::Row<'_>| -> Result<()> {
        let key: Vec<u8> = r.get(1)?;
        let kind = Kind::try_from(r.get::<_, i64>(0)?)?;
        // Revocations are permanent. A restore cannot grant a former peer access.
        if kind == Kind::Choice && key.first() == Some(&(Choice::Removed as u8)) {
            return Ok(());
        }
        let mut entry = facts::Record {
            change: facts::Change {
                kind,
                key,
                month: r.get(2)?,
                format: r.get(5)?,
                body: r.get(7)?,
            },
            life: r.get(3)?,
            number: r.get(4)?,
            hash: r.get(6)?,
        };
        entry.verify(&uid)?;
        if kind == Kind::Choice
            && let Some(body) = &mut entry.change.body
        {
            let mut decision: Json = serde_json::from_slice(body)?;
            ensure!(decision.get("at").is_some(), "Invalid saved decision");
            decision["at"] = json!(now());
            *body = serde_json::to_vec(&decision)?;
        }
        let (id, updated) = facts::put_record(&tx, &entry.change)?;
        if updated {
            changed += 1;
            if kind == Kind::Events {
                rebuild = true;
                if entry.change.body.is_some() {
                    let position = r.get_ref(8)?.as_blob()?;
                    tx.execute(
                        "INSERT OR REPLACE INTO place VALUES(?,?)",
                        params![id, position],
                    )?;
                } else {
                    tx.execute("DELETE FROM place WHERE id=?", [id])?;
                }
            }
        }
        Ok(())
    };
    while let Some(r) = rows.next()? {
        replay(r)?;
    }
    if crate::infra::has_table(&src, "old_place")? {
        let mut past=src.prepare("SELECT kind,key,month,life,number,format,hash,body,p.data FROM replaced r LEFT JOIN old_place p USING(hash)
            WHERE r.book=1 AND (life,number)<=(?1,?2) AND r.until>?3 AND r.until>?4
            AND NOT EXISTS(SELECT 1 FROM record c WHERE c.book=1 AND c.kind=r.kind AND c.key=r.key AND (c.life,c.number)<=(?1,?2))
            AND NOT EXISTS(SELECT 1 FROM replaced c WHERE c.book=1 AND c.kind=r.kind AND c.key=r.key
               AND (c.life,c.number)<=(?1,?2) AND (c.life,c.number)>(r.life,r.number))")?;
        let mut earlier = past.query(params![
            life,
            head,
            time.checked_add(KEEP).context("Invalid backup time")?,
            now()
        ])?;
        while let Some(r) = earlier.next()? {
            replay(r)?;
        }
    }
    if rebuild {
        derive::rebuild::build(&tx)?;
    }
    facts::verify(&tx)?;
    tx.commit()?;
    Ok(changed)
}
