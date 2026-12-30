//! Salvages rows from a history file that SQLite cannot read. The own book gets
//! rows and never marks, so that every holder, including the backup, fails the
//! check and the book is taken back from it. With old marks half a file would
//! look complete, and other computers would delete what it has lost.
use super::*;
use crate::{
    history::store::dims::Dims,
    history::{derive::session::Names, facts::events::Codec, follow::Owner},
};
use rusqlite::{OptionalExtension, Row, types::Value};
use std::collections::{HashMap, HashSet};

struct Book {
    id: i64,
    uid: Id,
    role: i64,
    life: i64,
    head: i64,
    owner: Option<Owner>,
    hint: Option<Id>,
}

/// Before anything else opens the history. `fallback` names this computer when
/// neither the damaged file nor the backup can.
pub(crate) fn rescue(
    folder: &Folder,
    lease: &Lease,
    fallback: impl FnOnce() -> Result<Id>,
) -> Result<bool> {
    let Some(src) = folder.set_aside(lease)? else {
        return Ok(false);
    };
    let archive = location(folder).and_then(|place| place.archive(false)).ok();
    let books = books(&src).unwrap_or_default();
    let uid = match books.iter().find(|b| b.id == 1) {
        Some(own) => own.uid,
        None => match archive.as_ref().map(owner).transpose()?.flatten() {
            Some(uid) => uid,
            None => fallback()?,
        },
    };
    folder.initialize(uid, lease.clone(), |db| {
        let tx = db.transaction()?;
        fill(&src, archive.as_ref(), &books, uid, &tx)?;
        tx.commit()?;
        Ok(())
    })?;
    drop(src);
    folder.keep_damaged()?;
    Ok(true)
}

fn books(src: &Connection) -> Result<Vec<Book>> {
    // A staging book of an unfinished comparison is not a copy of anything.
    let staged = src
        .prepare("SELECT stage FROM follow_job")
        .and_then(|mut q| {
            q.query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<HashSet<i64>>>()
        })
        .unwrap_or_default();
    let mut q = src.prepare("SELECT id,uid,role,life,head,owner,hint FROM book WHERE role<5")?;
    let all = q
        .query_map([], |r| {
            Ok(Book {
                id: r.get(0)?,
                uid: r.get(1)?,
                role: r.get(2)?,
                life: r.get(3)?,
                head: r.get(4)?,
                owner: r.get(5)?,
                hint: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(all
        .into_iter()
        .filter(|b| !staged.contains(&b.id) && b.life > 0 && b.head >= 0)
        .collect())
}

fn records(src: &Connection, mut visit: impl FnMut(&Row<'_>) -> Result<()>) -> Result<()> {
    const COLUMNS: &str =
        "SELECT id,book,kind,key,month,life,number,format,hash,body FROM record WHERE id";
    let last: i64 = [
        "SELECT max(id) FROM record",
        "SELECT max(id) FROM record INDEXED BY record_number",
        "SELECT 64*page_count FROM pragma_page_count",
    ]
    .iter()
    .find_map(|sql| {
        src.query_row(sql, [], |r| r.get::<_, Option<i64>>(0))
            .ok()
            .map(Option::unwrap_or_default)
    })
    .unwrap_or_default();
    let (Ok(mut range), Ok(mut one)) = (
        src.prepare(&format!("{COLUMNS}>? ORDER BY id LIMIT 512")),
        src.prepare(&format!("{COLUMNS}=?")),
    ) else {
        return Ok(());
    };
    let mut at = 0;
    while at < last {
        let mut count = 0;
        let failed = {
            let mut rows = range.query([at])?;
            loop {
                match rows.next() {
                    Ok(Some(r)) => match r.get::<_, i64>(0) {
                        Ok(id) if id > at => {
                            visit(r)?;
                            at = id;
                            count += 1;
                        }
                        _ => break true,
                    },
                    Ok(None) => break false,
                    Err(_) => break true,
                }
            }
        };
        if failed {
            for id in at + 1..=(at + 512).min(last) {
                if let Ok(mut rows) = one.query([id])
                    && let Ok(Some(r)) = rows.next()
                {
                    visit(r)?;
                }
            }
            at += 512;
        } else if count == 0 {
            break;
        }
    }
    Ok(())
}

fn both_ends(src: &Connection, sql: &str, mut visit: impl FnMut(&Row<'_>) -> Result<()>) {
    for order in ["ASC", "DESC"] {
        let Ok(mut q) = src.prepare(&format!("{sql} {order}")) else {
            return;
        };
        let Ok(mut rows) = q.query([]) else { return };
        loop {
            match rows.next() {
                Ok(Some(r)) => {
                    if visit(r).is_err() {
                        continue;
                    }
                }
                Ok(None) => return,
                Err(_) => break,
            }
        }
    }
}

fn fill(
    src: &Connection,
    archive: Option<&Connection>,
    books: &[Book],
    uid: Id,
    tx: &Connection,
) -> Result<()> {
    let owners: HashMap<i64, Id> = books
        .iter()
        .map(|b| (b.id, b.uid))
        .chain([(1, uid)])
        .collect();
    let (mut life, mut head) = (1, 0);
    let mut kept = 0;
    records(src, |r| {
        let book: i64 = r.get(1)?;
        let Some(uid) = owners.get(&book) else {
            return Ok(());
        };
        // Any field of a damaged row can have the wrong type.
        let row = || -> rusqlite::Result<_> {
            Ok((
                r.get::<_, i64>(2)?,
                r.get::<_, Vec<u8>>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, u32>(7)?,
                r.get::<_, Id>(8)?,
                r.get::<_, Option<Vec<u8>>>(9)?,
            ))
        };
        let Ok((kind, key, month, born, number, format, hash, body)) = row() else {
            return Ok(());
        };
        let record = facts::Row {
            kind,
            key: &key,
            month,
            format,
            body: body.as_deref(),
        };
        if record.verify(uid, born, number, hash).is_err() {
            return Ok(());
        }
        tx.prepare_cached("INSERT OR IGNORE INTO record VALUES(?,?,?,?,?,?,?,?,?,?)")?
            .execute(params![
                r.get::<_, i64>(0)?,
                book,
                kind,
                key,
                month,
                born,
                number,
                format,
                hash,
                body
            ])?;
        if book == 1 {
            kept += 1;
            life = life.max(born);
            head = head.max(number);
        }
        Ok(())
    })?;
    let own = books.iter().find(|b| b.id == 1);
    tx.execute("DELETE FROM start WHERE book=1", [])?;
    tx.execute(
        "UPDATE book SET life=?1,head=?2,safe=?2,owner=?3,hint=?4 WHERE id=1",
        params![
            own.map_or(life, |b| b.life.max(life)),
            own.map_or(head, |b| b.head.max(head)),
            own.and_then(|b| b.owner),
            own.and_then(|b| b.hint)
        ],
    )?;
    follow::reprove_db(tx, 1)?;
    for book in books.iter().filter(|b| b.id != 1) {
        replica(src, archive, book, tx)?;
    }
    let mut dims = Dims::new();
    places(src, tx, &mut dims)?;
    both_ends(
        src,
        "SELECT key,value FROM meta WHERE key IN('adopted','shared','claim')
         OR key LIKE 'former:%' ORDER BY key",
        |r| {
            tx.execute(
                "INSERT OR REPLACE INTO meta VALUES(?,?)",
                [r.get::<_, Value>(0)?, r.get(1)?],
            )?;
            Ok(())
        },
    );
    // Told until the user has read it in Settings. The file itself is kept next to the new one.
    meta::set_int(tx, "salvaged", now())?;
    meta::set_int(tx, "salvaged_rows", kept)?;
    settle(tx, &mut dims)
}

/// A copy of another computer stays complete only when it is. Otherwise the
/// backup has the better one, and without a backup it is received again.
fn replica(
    src: &Connection,
    archive: Option<&Connection>,
    book: &Book,
    tx: &Connection,
) -> Result<()> {
    let mut intact = book.role == 2;
    let state = |from: &Connection, id: i64| -> Result<()> {
        for (table, columns) in [
            ("start", 4),
            ("settled", 3),
            ("coverage", 5),
            ("missing", 8),
        ] {
            let mut read = from.prepare(&format!("SELECT * FROM {table} WHERE book=?"))?;
            let mut rows = read.query([id])?;
            let mut write = tx.prepare(&format!(
                "INSERT INTO {table} VALUES({})",
                vec!["?"; columns].join(",")
            ))?;
            while let Some(r) = rows.next()? {
                let mut values = (0..columns)
                    .map(|n| r.get::<_, Value>(n))
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                values[0] = book.id.into();
                write.execute(params_from_iter(values))?;
            }
        }
        Ok(())
    };
    let clear = |rows: bool| -> Result<()> {
        for table in ["start", "settled", "coverage", "missing", "proof", "record"] {
            if rows || table != "record" {
                tx.execute(&format!("DELETE FROM {table} WHERE book=?"), [book.id])?;
            }
        }
        Ok(())
    };
    let insert = |role: i64, life: i64, head: i64, owner: Option<Owner>| {
        tx.execute(
            "INSERT OR REPLACE INTO book VALUES(?,?,?,?,?,?,?,?)",
            params![book.id, book.uid, role, life, head, head, owner, book.hint],
        )
    };
    if intact {
        intact = state(src, book.id).is_ok()
            && stored(src, book.id).ok() == Some(follow::reprove_db(tx, book.id)?);
    }
    if intact {
        insert(2, book.life, book.head, book.owner)?;
        return Ok(());
    }
    if let Some(archive) = archive
        && let Some((id, life, head, owner)) = archive
            .query_row(
                "SELECT id,life,head,owner FROM book WHERE uid=? AND role=2",
                [book.uid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
    {
        clear(true)?;
        state(archive, id)?;
        copy_book(archive, tx, id, book.id)?;
        follow::reprove_db(tx, book.id)?;
        insert(2, life, head, owner)?;
        return Ok(());
    }
    // From number 0 again. Rows that are already here do not change.
    clear(false)?;
    insert(3, book.life, 0, book.owner)?;
    follow::reprove_db(tx, book.id)?;
    Ok(())
}
fn copy_book(from: &Connection, tx: &Connection, id: i64, book: i64) -> Result<()> {
    let mut read = from
        .prepare("SELECT kind,key,month,life,number,format,hash,body FROM record WHERE book=?")?;
    let mut rows = read.query([id])?;
    while let Some(r) = rows.next()? {
        let mut values = vec![Value::Integer(book)];
        for n in 0..8 {
            values.push(r.get(n)?);
        }
        tx.prepare_cached(
            "INSERT INTO record(book,kind,key,month,life,number,format,hash,body) VALUES(?,?,?,?,?,?,?,?,?)",
        )?
        .execute(params_from_iter(values))?;
    }
    Ok(())
}
fn stored(src: &Connection, id: i64) -> Result<Id> {
    let mut q = src.prepare("SELECT sum FROM proof WHERE book=?")?;
    let mut rows = q.query([id])?;
    let mut total = 0u128;
    while let Some(r) = rows.next()? {
        total = total.wrapping_add(u128::from_le_bytes(r.get(0)?));
    }
    Ok(total.to_le_bytes())
}

/// Logs are read again from the start: events of a lost row can still be in
/// them. Until then an event keeps the position that was saved for it.
fn places(src: &Connection, tx: &Connection, dims: &mut Dims) -> Result<()> {
    both_ends(
        src,
        "SELECT id,app,(SELECT text FROM name WHERE id=file.dir),name,size,stamp,offset,guard,reader,bad,flags,born,reason
         FROM file ORDER BY id",
        |r| {
            let mut values = (0..13)
                .map(|n| r.get::<_, Value>(n))
                .collect::<rusqlite::Result<Vec<_>>>()?;
            values[2] = Value::Integer(dims.name(tx, r.get_ref(2)?.as_str()?)?.into());
            tx.prepare_cached("INSERT OR IGNORE INTO file(id,app,dir,name,size,stamp,offset,guard,reader,bad,flags,born,reason,parser) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,0)")?
                .execute(params_from_iter(values))?;
            Ok(())
        },
    );
    let known = tx
        .prepare("SELECT id FROM file")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<HashSet<i64>>>()?;
    let logs = follow::logs(tx)?;
    let mut codec = Codec::new()?;
    let mut names = Names::new(tx);
    let mut q = tx.prepare(
        "SELECT id,key,body FROM record WHERE book=1 AND kind=1 AND format=1 AND body IS NOT NULL",
    )?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let (id, key, body): (i64, Vec<u8>, Vec<u8>) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let saved: Option<Vec<u8>> = src
            .prepare_cached("SELECT data FROM place WHERE id=?")
            .and_then(|mut q| q.query_row([id], |r| r.get(0)))
            .ok();
        let good = saved.filter(|place| {
            follow::event_files(&mut codec, &mut names, &key, &body, place)
                .is_ok_and(|files| files.iter().all(|f| known.contains(f)))
        });
        let place = match good {
            Some(place) => place,
            None => follow::unplaced(&mut codec, &mut names, &logs, &key, &body)?,
        };
        tx.prepare_cached("INSERT OR REPLACE INTO place VALUES(?,?)")?
            .execute(params![id, place])?;
    }
    Ok(())
}
