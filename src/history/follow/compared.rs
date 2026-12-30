//! Last comparison result per replica (for settings) and the daily limit on
//! mismatch-triggered comparisons.
use super::*;
use crate::{history::store::DAY, infra::now};
use serde_json::{Value, json};

pub(super) fn calm(db: &Connection, uid: Id) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT difference>? AND NOT forced FROM follow_compared WHERE uid=?")?
        .query_row(params![now() - DAY, uid], |r| r.get(0))
        .optional()?
        .unwrap_or(false))
}
pub(super) fn difference(db: &Connection, uid: Id) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO follow_compared(uid,difference) VALUES(?,?) ON CONFLICT(uid)
         DO UPDATE SET difference=excluded.difference,forced=0,equal=0",
    )?
    .execute(params![uid, now()])?;
    Ok(())
}
/// Every last page carries the sum of the source from the same transaction.
pub(super) fn equal(db: &Connection, uid: Id) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO follow_compared(uid,at,equal) VALUES(?,?,1) ON CONFLICT(uid)
         DO UPDATE SET at=excluded.at,equal=1,forced=0",
    )?
    .execute(params![uid, now()])?;
    Ok(())
}
pub(super) fn done(db: &Connection, old: i64, stage: i64) -> Result<()> {
    let (uid, same): (Id, bool) = db.query_row(
        "SELECT n.uid,n.life=o.life FROM book n,book o WHERE n.id=? AND o.id=?",
        [stage, old],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    equal(db, uid)?;
    if same {
        // Rows that were wrong or lacking here, and rows that the source never had.
        let mut changed = 0;
        let mut cells = std::collections::BTreeSet::new();
        for (from, other, sql) in [(stage, old, "AND b.hash=a.hash"), (old, stage, "")] {
            let mut q = db.prepare(&format!(
                "SELECT kind,month,count(*) FROM record a WHERE book=?1 AND NOT EXISTS(
                   SELECT 1 FROM record b WHERE b.book=?2 AND b.kind=a.kind AND b.key=a.key {sql})
                 GROUP BY kind,month"
            ))?;
            let mut scan = q.query([from, other])?;
            while let Some(r) = scan.next()? {
                cells.insert((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?));
                changed += r.get::<_, i64>(2)?;
            }
        }
        db.execute(
            "UPDATE follow_compared SET repaired=?,repaired_at=at,cells=? WHERE uid=?",
            params![changed, serde_json::to_string(&cells)?, uid],
        )?;
    }
    Ok(())
}

/// `Compare now`. Reads every row of the replica here first, because a stored
/// sum stays equal when bytes on this disk change.
pub(crate) fn force_db(db: &Connection, uid: Id) -> Result<usize> {
    let tx = db.unchecked_transaction()?;
    let Some(id) = tx
        .query_row(
            "SELECT id FROM book WHERE uid=? AND id<>1 AND role<5",
            [uid],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
    else {
        return Ok(0);
    };
    let mut damaged = 0;
    {
        let mut q = tx.prepare(&format!(
            "{} r WHERE book=?1 AND NOT EXISTS(SELECT 1 FROM missing m
             WHERE m.book=r.book AND m.kind=r.kind AND m.key=r.key)",
            rows::QUERY
        ))?;
        let mut scan = q.query([id])?;
        while let Some(r) = scan.next()? {
            let mut row = rows::read(r)?;
            row.check(&uid);
            if row.bad {
                rows::note_bad(&tx, id, &[row])?;
                damaged += 1;
            }
        }
    }
    tx.execute(
        "INSERT INTO follow_compared(uid,forced) VALUES(?,1) ON CONFLICT(uid) DO UPDATE SET forced=1",
        [uid],
    )?;
    tx.commit()?;
    Ok(damaged)
}
/// Nothing moves between two books at the same number, so an asked comparison
/// ends here, and a second difference within a day is only noted.
pub(crate) fn confirm_db(db: &Connection, remote: &[Have]) -> Result<()> {
    for h in remote
        .iter()
        .filter(|h| h.want && h.complete && h.search.is_none())
    {
        let state: Option<(i64, bool, bool)> = db
            .prepare_cached(
                "SELECT b.id,c.forced,coalesce(c.equal,0) FROM follow_compared c JOIN book b ON b.uid=c.uid
                 WHERE b.uid=? AND b.role=2 AND b.life=? AND b.head=?",
            )?
            .query_row(params![h.book, h.life, h.to], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let Some((id, forced, equal_before)) = state else {
            continue;
        };
        if !forced && !equal_before {
            continue;
        }
        if rows::total(db, id)? != h.total {
            db.prepare_cached("UPDATE follow_compared SET equal=0 WHERE uid=? AND equal=1")?
                .execute([h.book])?;
        } else if forced && describe(db, id)?.missing.is_empty() {
            equal(db, h.book)?;
        }
    }
    Ok(())
}
pub(crate) fn state_db(db: &Connection, uid: Id) -> Result<Option<Value>> {
    Ok(db
        .query_row(
            "SELECT at,coalesce(equal,0),difference,repaired,repaired_at,cells,
               (SELECT count(*) FROM missing m JOIN book b ON b.id=m.book WHERE b.uid=c.uid AND b.role IN(2,3))
             FROM follow_compared c WHERE uid=?",
            [uid],
            |r| {
                let at: Option<i64> = r.get(0)?;
                let equal: bool = r.get(1)?;
                let difference: i64 = r.get(2)?;
                // A second difference within the day is named and not compared again.
                Ok(json!({"at":at,"equal":equal,"different":(!equal && difference>0).then_some(difference),
                    "repaired":r.get::<_,Option<i64>>(3)?,"repairedAt":r.get::<_,Option<i64>>(4)?,
                    "cells":r.get::<_,Option<String>>(5)?.and_then(|c|serde_json::from_str::<Value>(&c).ok()),
                    "damaged":r.get::<_,i64>(6)?}))
            },
        )
        .optional()?)
}
