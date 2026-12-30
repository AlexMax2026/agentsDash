//! Whom the own book is taken back from. The local backup is asked like any
//! other holder, and a book that nobody holds is divided right here.
use super::*;
use crate::{
    history::store::{Ids, meta},
    history::{derive::session::Names, facts::events::Codec},
};
use std::collections::HashMap;

/// Marks the own book as received by (or about to be sent to) another computer;
/// from then on, the book records an end if this computer gives it up. True the first time.
pub(super) fn share(db: &Connection) -> Result<bool> {
    let first = !shared_db(db)?;
    if first {
        meta::set_int(db, "shared", 1)?;
    }
    Ok(first)
}
/// A book that was bound before this was noted may be on another computer.
pub(crate) fn shared_db(db: &Connection) -> Result<bool> {
    Ok(meta::int(db, "shared")? != Some(0))
}
/// Clears pending ownership or duplicate-copy prompts. Runs in the same transaction
/// as the step it leads to so a crash cannot re-prompt or skip the step.
pub(super) fn decided(db: &Connection) -> Result<()> {
    db.execute("DELETE FROM meta WHERE key IN('claim','leave','copy')", [])?;
    Ok(())
}

/// Starts to take the own book back, or to leave it to its owner. The answer
/// for the other computer says that nothing of the own book follows for now.
pub(crate) fn begin_db(db: &Connection, holder: &Have, action: TakeBack) -> Result<Page> {
    let tx = db.unchecked_transaction()?;
    let own = describe(&tx, 1)?;
    let mut target = holder.clone();
    // The described state is the source. Who asks for it does not matter here.
    (target.search, target.taking) = (None, false);
    compare::begin(&tx, 1, &target, Some(action), false)?;
    decided(&tx)?;
    tx.commit()?;
    Ok(Page::new(&own, Mode::Taking))
}
pub(crate) fn fails_db(db: &Connection, holder: &Have) -> Result<bool> {
    let own = describe(db, 1)?;
    Ok(!own.taking && compare::check(db, 1, &own, holder)? == compare::Decision::Take)
}
/// The holder is gone for good. The own state was never touched.
pub(crate) fn release_db(db: &Connection) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    let stage: Option<i64> = tx
        .query_row("SELECT stage FROM follow_job WHERE original=1", [], |r| {
            r.get(0)
        })
        .optional()?;
    if let Some(stage) = stage {
        compare::drop_stage(&tx, stage)?;
        tx.execute("UPDATE book SET role=1 WHERE id=1", [])?;
    }
    tx.commit()?;
    Ok(())
}

/// Advances to a new key on the same book in a generation above `life`.
/// `previous` is the owner another computer knows when it differs from the local one.
pub(crate) fn advance_db(
    db: &Connection,
    owner: Owner,
    hint: Id,
    previous: Option<Owner>,
    life: i64,
) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    let (uid, own): (Id, Option<Owner>) = tx.query_row(
        "SELECT uid,owner FROM book WHERE id=1 AND role=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    tx.execute(
        "UPDATE book SET owner=?,hint=?,life=max(life,?)+1,safe=0 WHERE id=1",
        params![owner, hint, life],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO start SELECT 1,head+1,life,randomblob(16) FROM book WHERE id=1",
        [],
    )?;
    for key in [own, previous]
        .into_iter()
        .flatten()
        .filter(|p| *p != owner)
    {
        recover::revoke(&tx, uid, &key)?;
    }
    decided(&tx)?;
    tx.commit()?;
    Ok(())
}

/// Splits when no holder is reachable: rows that no holder has become the first
/// rows of the new book. If the old book arrives later, both are counted once.
pub(crate) fn split_db(db: &Connection, book: Id, owner: Owner) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    let own = describe(&tx, 1)?;
    let nobody = Have {
        book: own.book,
        owner: own.owner,
        life: own.life,
        ..Default::default()
    };
    let action = TakeBack::Additional { book, owner };
    compare::begin(&tx, 1, &nobody, Some(action.clone()), false)?;
    let stage = tx.query_row("SELECT stage FROM follow_job WHERE original=1", [], |r| {
        r.get(0)
    })?;
    recover::finish(&tx, stage, &nobody, action)?;
    compare::drop_stage(&tx, stage)?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn behind_db(db: &Connection, backup: &Connection) -> Result<bool> {
    let empty: bool = backup.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM book WHERE id=1)",
        [],
        |r| r.get(0),
    )?;
    if empty {
        return Ok(false);
    }
    let held = describe(backup, 1)?;
    Ok(describe(db, 1)?.book == held.book && fails_db(db, &held)?)
}
/// The backup answers the questions of a take-back from its own snapshot. Every
/// page is stored like a received one, so a kill continues where it stopped.
pub(crate) fn consult_db(db: &Connection, backup: &Connection) -> Result<bool> {
    tables_db(db)?;
    let held = describe(backup, 1)?;
    let own = describe(db, 1)?;
    if own.book == held.book
        && let Some(page) = repair(backup, 1, &held, &own, usize::MAX)?
    {
        receive_db(db, page)?;
    }
    let target: Option<Vec<u8>> = db
        .query_row("SELECT target FROM follow_job WHERE original=1", [], |r| {
            r.get(0)
        })
        .optional()?;
    if let Some(target) = target {
        if serde_json::from_slice::<Have>(&target)?.total != held.total {
            return Ok(false);
        }
    } else {
        if own.book != held.book || !fails_db(db, &held)? {
            return Ok(false);
        }
        begin_db(db, &held, TakeBack::Replace(own.owner))?;
    }
    while let Some(request) = compare::request(db, 1)? {
        let search = request.search.context("Missing recovery request")?;
        let page = compare::serve(backup, 1, &held, &search, PAGE)?.context("Backup changed")?;
        receive_db(db, page)?;
    }
    // The daily take-back brake counts other computers, not a local backup restore.
    db.execute(
        "DELETE FROM follow_recovery WHERE rowid=(SELECT max(rowid) FROM follow_recovery)",
        [],
    )?;
    Ok(true)
}

/// Retains the superseded state as a safety copy until a complete backup holds
/// the new one. Small batches keep the write-ahead log small.
pub(crate) fn purge_db(db: &Connection) -> Result<()> {
    if !db.table_exists(None, "follow_job")? {
        return Ok(());
    }
    let old = db
        .prepare(
            "SELECT id FROM book WHERE role=5 AND id<>1
             AND id NOT IN (SELECT original FROM follow_job UNION SELECT stage FROM follow_job)",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    for id in old {
        loop {
            let tx = db.unchecked_transaction()?;
            tx.execute(
                "DELETE FROM place WHERE id IN (SELECT id FROM record WHERE book=? LIMIT 2000)",
                [id],
            )?;
            let n = tx.execute(
                "DELETE FROM record WHERE id IN (SELECT id FROM record WHERE book=? LIMIT 2000)",
                [id],
            )?;
            tx.commit()?;
            if n == 0 {
                break;
            }
        }
        let tx = db.unchecked_transaction()?;
        compare::drop_stage(&tx, id)?;
        tx.commit()?;
    }
    Ok(())
}

/// The logs of this computer by the hash that an event row has of their names.
pub(crate) fn logs(db: &Connection) -> Result<HashMap<[u8; 8], i64>> {
    let mut logs = HashMap::new();
    let mut query = db.prepare("SELECT id,name FROM file")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        logs.insert(
            crate::history::derive::session::log_hash(row.get_ref(1)?.as_str()?)?,
            row.get(0)?,
        );
    }
    Ok(logs)
}
/// Positions of an event row whose own ones are lost. Its logs are read again. One that is not
/// known here keeps the number from the row, see `Source::with_logs`.
pub(crate) fn unplaced(
    codec: &mut Codec,
    names: &mut Names<'_>,
    logs: &HashMap<[u8; 8], i64>,
    key: &[u8],
    body: &[u8],
) -> Result<Vec<u8>> {
    let (session, day) = project::session(key)?;
    let mut part = codec.decode(body, None, &session, day, &mut Ids::new(), names)?;
    for fact in &mut part.facts {
        let log = logs.get(&fact.file.to_le_bytes());
        fact.file = log.copied().unwrap_or(fact.file);
    }
    events::positions(codec, &part.facts)
}
pub(crate) fn event_files(
    codec: &mut Codec,
    names: &mut Names<'_>,
    key: &[u8],
    body: &[u8],
    place: &[u8],
) -> Result<std::collections::BTreeSet<i64>> {
    let (session, day) = project::session(key)?;
    let part = codec.decode(body, Some(place), &session, day, &mut Ids::new(), names)?;
    Ok(part.facts.iter().map(|f| f.file).collect())
}
