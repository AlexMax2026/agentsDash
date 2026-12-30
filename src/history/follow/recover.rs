//! Recovery preserves the live writer (book 1) until the final transaction.
//! Move local IDs rather than re-numbering individual record IDs or places.
use super::*;
use crate::{
    history::store::{
        codec::{Reader, put},
        meta,
    },
    history::{
        facts::{Choice, Fields, Kind, choices},
        local::fingerprint,
    },
    infra::now,
};
use serde_json::json;
use std::collections::BTreeSet;

fn relocate(db: &Connection, from: i64, to: i64) -> Result<()> {
    for table in [
        "record",
        "start",
        "settled",
        "coverage",
        "proof",
        "missing",
        "follow_state",
        "follow_seen",
    ] {
        db.execute(
            &format!("UPDATE {table} SET book=? WHERE book=?"),
            params![to, from],
        )?;
    }
    db.execute("UPDATE book SET id=? WHERE id=?", params![to, from])?;
    Ok(())
}
/// Revokes a key replaced by a new one so it is refused from now on. No end
/// is recorded for it because the book continues under its new owner.
pub(super) fn revoke(db: &Connection, book: Id, owner: &Owner) -> Result<()> {
    if *owner == [0; 32] {
        return Ok(());
    }
    let key = fingerprint(&crate::infra::net::tls::public_key(owner));
    choices::save(
        db,
        Choice::Removed,
        &key,
        json!({"book":book,"until":null}),
        now(),
    )?;
    Ok(())
}
fn ended(db: &Connection, book: Id, until: Option<i64>) -> Result<()> {
    choices::save(
        db,
        Choice::Removed,
        &book,
        json!({"book":book,"until":until.unwrap_or(0)}),
        now(),
    )?;
    Ok(())
}
pub(super) fn finish(db: &Connection, stage: i64, h: &Have, action: TakeBack) -> Result<()> {
    ensure!(
        !db.query_row("SELECT EXISTS(SELECT 1 FROM pending)", [], |r| r
            .get::<_, bool>(0))?,
        "Pending journal before recovery"
    );
    let (uid, life, head): (Id, i64, i64) = db.query_row(
        "SELECT uid,life,head FROM book WHERE id=1 AND role=4",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let common:bool=uid==h.book && db.query_row("SELECT EXISTS(SELECT 1 FROM start a JOIN start b ON a.mark=b.mark AND a.number=b.number WHERE a.book=1 AND b.book=?)",[stage],|r|r.get(0))?;
    let boundary = if common {
        db.query_row("SELECT min(number) FROM start a WHERE book=1 AND NOT EXISTS(SELECT 1 FROM start b WHERE b.book=? AND b.mark=a.mark)",[stage],|r|r.get::<_,Option<i64>>(0))?.unwrap_or(i64::MAX)
    } else {
        1
    };
    // The derived tables know the book by its place until they are built again below.
    let end = coverage::end(db, 1)?;
    let old: i64 = db.query_row("SELECT max(id)+1 FROM book", [], |r| r.get(0))?;
    db.execute("UPDATE book SET role=5 WHERE id=1", [])?;
    relocate(db, 1, old)?;
    let extra = matches!(action, TakeBack::Additional { .. });
    let dest = match action {
        TakeBack::Replace(owner) => {
            let generation = life
                .max(h.life)
                .checked_add(1)
                .context("History generation overflow")?;
            // The rows of a followed copy of this very book now count as own ones.
            db.execute(
                "UPDATE book SET role=5 WHERE uid=? AND id<>?",
                params![h.book, stage],
            )?;
            relocate(db, stage, 1)?;
            db.execute(
                "UPDATE book SET role=1,life=?,head=?,safe=0,owner=nullif(?,zeroblob(32)) WHERE id=1",
                params![generation, head.max(h.to), owner],
            )?;
            db.execute("INSERT INTO settled SELECT 1,mark,upto FROM settled WHERE book=? ON CONFLICT(book,mark) DO UPDATE SET upto=max(upto,excluded.upto)",[old])?;
            db.execute("INSERT INTO settled SELECT 1,mark,? FROM start WHERE book=? AND number>=? AND number<=? ON CONFLICT(book,mark) DO UPDATE SET upto=max(upto,excluded.upto)",params![head,old,boundary,head])?;
            db.execute(
                "INSERT INTO start VALUES(1,?,?,randomblob(16))",
                params![
                    h.to.checked_add(1).context("History sequence overflow")?,
                    generation
                ],
            )?;
            db.execute(
                "DELETE FROM follow_recovery WHERE at<?",
                [now() - crate::history::store::DAY],
            )?;
            db.execute("INSERT INTO follow_recovery VALUES(?)", [now()])?;
            if owner != h.owner {
                revoke(db, h.book, &h.owner)?;
            }
            if uid != h.book {
                if holder::shared_db(db)? {
                    // Other computers hold the book ending here while this key stays in use,
                    // so record the end against the book instead of the key.
                    ended(db, uid, end)?;
                }
                meta::set_int(db, "shared", 1)?;
            }
            h.book
        }
        TakeBack::Additional { book, owner } => {
            ensure!(book != h.book, "A copy needs a distinct book");
            db.execute(
                "UPDATE book SET role=? WHERE id=?",
                params![if h.complete { 2 } else { 3 }, stage],
            )?;
            db.execute(
                "INSERT INTO book(id,uid,role,life,head,safe,owner) VALUES(1,?,1,1,0,0,?)",
                params![book, owner],
            )?;
            db.execute("INSERT INTO start VALUES(1,1,1,randomblob(16))", [])?;
            meta::set_int(db, "shared", 0)?;
            book
        }
    };
    holder::decided(db)?;
    if !extra {
        db.execute(
            "INSERT INTO meta SELECT 'salvaged_back',? FROM meta WHERE key='salvaged' ON CONFLICT(key) DO NOTHING",
            [now()],
        )?;
    }
    if uid != dest {
        // An earlier backup of this computer is still recognised as one.
        db.execute(
            "INSERT OR IGNORE INTO meta VALUES('former:'||hex(?),1)",
            [uid],
        )?;
    }
    db.execute("INSERT OR REPLACE INTO coverage SELECT 1,source,0,format,body FROM coverage WHERE book=? AND source LIKE 'account:%'",[old])?;
    db.execute(
        "DELETE FROM coverage WHERE book=1 AND source NOT LIKE 'account:%'",
        [],
    )?;
    let named = [&[Choice::Name as u8][..], &h.book].concat();
    let mut q = db.prepare(&format!("{} WHERE book=? ORDER BY number", rows::QUERY))?;
    let mut input = q.query([old])?;
    while let Some(row) = input.next()? {
        let r = rows::read(row)?;
        // A copied installation must not publish a hostname for its original owner.
        if !r.valid(&uid) || extra && r.kind == Kind::Choice as i64 && r.key == named {
            continue;
        }
        let held = rows::lookup(db, if extra { stage } else { 1 }, r.kind, &r.key)?;
        if r.number < boundary {
            if held
                .as_ref()
                .is_some_and(|v| extra || (v.life, v.number) >= (r.life, r.number))
            {
                continue;
            }
            if !extra {
                rows::store(db, 1, &dest, &r, true)?;
                continue;
            }
        }
        merge(db, &dest, r, if extra { None } else { held })?;
    }
    drop(input);
    drop(q);
    events::restore(db, old, common)?;
    db.execute("UPDATE meta SET value=value+1 WHERE key='generation'", [])?;
    Ok(())
}

fn number(body: &[u8], tag: u32) -> u64 {
    Fields::decode(body)
        .ok()
        .and_then(|f| f.0.get(&tag).map(|b| Reader::new(b).unsigned()))
        .unwrap_or_default()
}
fn union(kind: Kind, a: &[u8], b: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![];
    if kind == Kind::Limits {
        use crate::history::write::observations::{encode, readings};
        let mut values = readings(a)?;
        values.extend(readings(b)?);
        out = encode(&values);
    } else {
        let mut values = BTreeSet::new();
        for body in [a, b] {
            let raw = facts::decompress(body)?;
            let mut reader = Reader::new(&raw);
            while !reader.is_empty() {
                values.insert((
                    reader.unsigned(),
                    facts::take(&mut reader)?.to_vec(),
                    reader.byte(),
                ));
            }
            facts::end(&reader)?;
        }
        for (time, id, source) in values {
            put(&mut out, time);
            facts::field(&mut out, &id);
            out.push(source);
        }
    }
    Ok(zstd::bulk::compress(&out, 3)?)
}
fn merge(db: &Connection, uid: &Id, mut r: WireRow, held: Option<WireRow>) -> Result<()> {
    let kind = Kind::try_from(r.kind).ok();
    if r.withdrawn && !matches!(kind, Some(Kind::Evaluation | Kind::Reference)) {
        return Ok(());
    }
    if let Some(h) = held {
        if r.body == h.body && h.format == r.format && h.month == r.month {
            return Ok(());
        }
        if let (Some(a), Some(b)) = (&r.body, &h.body) {
            match kind {
                Some(k @ (Kind::Limits | Kind::Signin)) if r.format == 1 && h.format == 1 => {
                    let data = union(k, a, b)?;
                    if facts::decompress(&data)? == facts::decompress(b)? {
                        return Ok(());
                    }
                    r.body = Some(data);
                }
                Some(Kind::Traffic) if r.format == 1 && h.format == 1 => {
                    let data = crate::history::traffic::maximum(a, b)?;
                    if data == *b {
                        return Ok(());
                    }
                    r.body = Some(data);
                }
                Some(Kind::Choice) if r.format == 1 && h.format == 1 => {
                    if !crate::history::facts::choices::prefer(&r.key, a, b)? {
                        return Ok(());
                    }
                }
                Some(Kind::Evaluation)
                    if (r.format, number(a, 11), number(a, 8))
                        < (h.format, number(b, 11), number(b, 8)) =>
                {
                    return Ok(());
                }
                Some(Kind::Run) if number(a, 5) < number(b, 5) => return Ok(()),
                Some(Kind::Account | Kind::ListPrice | Kind::Choice)
                    if number(a, 1) < number(b, 1) =>
                {
                    return Ok(());
                }
                Some(Kind::Events) if r.format == 1 && h.format == 1 => return Ok(()),
                _ => {}
            }
        }
    }
    assign(db, uid, &mut r)?;
    Ok(())
}
pub(super) fn assign(db: &Connection, uid: &Id, r: &mut WireRow) -> Result<i64> {
    (r.life, r.number) = db.query_row(
        "UPDATE book SET head=head+1 WHERE id=1 RETURNING life,head",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    r.hash = r.digest(uid);
    rows::store(db, 1, uid, r, true)?.context("Could not store recovered row")
}
pub(super) fn offer(db: &Connection, p: &Page) -> Result<()> {
    let uid: Id = db.query_row("SELECT uid FROM book WHERE id=1 AND role=1", [], |r| {
        r.get(0)
    })?;
    if uid != p.book || p.target != Some(rows::total(db, 1)?) {
        return Ok(());
    }
    for r in &p.rows {
        if !r.valid(&uid) {
            continue;
        }
        let h = rows::lookup(db, 1, r.kind, &r.key)?;
        if h.as_ref()
            .is_none_or(|v| (v.life, v.number) < (r.life, r.number))
        {
            merge(db, &uid, r.clone(), h)?;
            db.prepare_cached("INSERT OR IGNORE INTO follow_seen VALUES(1,?)")?
                .execute([r.hash])?;
        }
    }
    Ok(())
}
