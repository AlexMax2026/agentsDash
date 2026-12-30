//! Comparison is a durable sequence of cell proofs, headers, then requested
//! bodies. A staging book is never advertised as a usable copy.
use super::*;
use crate::history::store::{DAY, meta};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Follow,
    Compare(bool),
    Take,
}

pub(super) fn check(db: &Connection, id: i64, h: &Have, other: &Have) -> Result<Decision> {
    if other.life > h.life {
        return Ok(Decision::Take);
    }
    let safe: i64 = db
        .prepare_cached("SELECT safe FROM book WHERE id=?")?
        .query_row([id], |r| r.get(0))?;
    let known = if let Some(mark) = other.mark {
        let next: Option<(i64, Option<i64>)> = db
            .prepare_cached(
                "SELECT number,(SELECT min(number) FROM start WHERE book=?1 AND number>s.number)
             FROM start s WHERE s.book=?1 AND s.mark=?2",
            )?
            .query_row(params![id, mark], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        next.is_some_and(|(start, next)| {
            start <= other.to && next.map_or(other.to <= safe, |n| other.to < n)
        })
    } else {
        let first: Option<i64> = db
            .prepare_cached("SELECT min(number) FROM start WHERE book=?")?
            .query_row([id], |r| r.get(0))?;
        other.to == 0 || other.life == h.life && first.is_some_and(|n| other.to < n)
    };
    if !known {
        if let Some(mark) = other.mark
            && db
                .prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM settled WHERE book=? AND mark=? AND upto>=?)",
                )?
                .query_row(params![id, mark, other.to], |r| r.get::<_, bool>(0))?
        {
            return Ok(Decision::Compare(true));
        }
        return Ok(Decision::Take);
    }
    if other.life < h.life || other.to == h.to && other.total != h.total && !other.calm {
        return Ok(Decision::Compare(false));
    }
    // A backup from before the pairing has no owner. It is an older state of this very book.
    ensure!(
        other.owner == h.owner || other.owner == [0; 32],
        "Conflicting owners in one generation"
    );
    Ok(Decision::Follow)
}

/// The owner was removed, so nobody can decide between two copies any more.
/// A replaced key does not end the book.
fn orphaned(db: &Connection, book: Id, owner: &Owner) -> Result<bool> {
    let key = crate::history::local::fingerprint(&crate::infra::net::tls::public_key(owner));
    for subject in [key, book] {
        if let Some(removal) = facts::choices::read(db, facts::Choice::Removed, &subject)?
            && removal["until"].is_i64()
            && serde_json::from_value::<Id>(removal["book"].clone())? == book
        {
            return Ok(true);
        }
    }
    Ok(false)
}
/// Of two copies on different branches, the higher one counts and the other
/// compares; its rows stay in its backup for 60 days.
pub(super) fn inherit(db: &Connection, h: &Have, other: &Have) -> Result<Option<Page>> {
    let rank = |h: &Have| (h.life, h.to, h.total);
    if !h.complete || !other.complete || other.taking || rank(h) <= rank(other) {
        return Ok(None);
    }
    Ok(orphaned(db, h.book, &h.owner)?.then(|| {
        let mut p = Page::new(h, Mode::Compare);
        p.orphan = true;
        p.agreed = true;
        p.target = Some(h.total);
        p
    }))
}

/// The states of two copies of one book: the last mark and the head of the other one, and the head here.
pub(crate) type Apart = (Option<Id>, i64, i64);
/// Copies here that the holder of `remote` does not extend, although it has other records of the
/// same owner. One that is only further along the same path sends its rows, so ask when neither side has
/// anything to send.
pub(crate) fn apart_db(db: &Connection, remote: &[Have]) -> Result<Vec<(Id, Apart)>> {
    let mut found = Vec::new();
    for (id, local) in inventory(db)? {
        let other = remote.iter().find(|h| h.book == local.book);
        let Some(other) = other.filter(|h| h.want && h.complete && !h.original && h.ready()) else {
            continue;
        };
        if id != 1
            && local.complete
            && check(db, id, &local, other)? == Decision::Take
            && !orphaned(db, local.book, &local.owner)?
        {
            found.push((local.book, (other.mark, other.to, local.to)));
        }
    }
    Ok(found)
}

pub(super) fn begin(
    db: &Connection,
    old: i64,
    h: &Have,
    action: Option<TakeBack>,
    agreed: bool,
) -> Result<()> {
    ensure!(
        h.life > 0 && h.to >= 0 && h.search.is_none(),
        "Invalid comparison source"
    );
    if old == 1 {
        ensure!(action.is_some(), "Missing recovery choice");
        db.execute("UPDATE book SET role=4 WHERE id=1", [])?;
    }
    // A first-copy recipient may already have role 3. The job owns its old
    // rows until the switch, even if no complete replica exists yet.
    db.execute("UPDATE book SET role=5 WHERE uid=? AND role=3", [h.book])?;
    db.execute(
        "INSERT INTO book(uid,role,life,head,safe,owner) VALUES(?,3,?,0,0,?)",
        params![h.book, h.life, h.owner],
    )?;
    let stage = db.last_insert_rowid();
    db.execute(
        "INSERT INTO follow_job VALUES(?,?,?,?,?,0,0,?)",
        params![
            h.book,
            old,
            stage,
            serde_json::to_vec(&action)?,
            serde_json::to_vec(h)?,
            agreed
        ],
    )?;
    Ok(())
}

/// After three take-backs in a day, two copies are assumed to be in use with one key.
/// The next one waits for an answer or until the day is over.
pub(crate) fn braked(db: &Connection) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT count(*)>=3 FROM follow_recovery WHERE at>=?")?
        .query_row([crate::infra::now() - DAY], |r| r.get(0))?)
}
/// Whether a duplicate-copy confirmation prompt is pending.
pub(crate) fn copied(db: &Connection) -> Result<bool> {
    Ok(meta::int(db, "copy")?.is_some() && braked(db)?)
}
pub(super) fn ask(db: &Connection) -> Result<()> {
    if meta::int(db, "copy")?.is_none() {
        meta::set_int(db, "copy", crate::infra::now())?;
    }
    Ok(())
}

/// The source moved on, or a holder with a later state answered. Rows that
/// already arrived stay in the stage, so a live source cannot restart it.
fn retarget(db: &Connection, stage: i64, target: &Have) -> Result<()> {
    db.execute("DELETE FROM follow_need WHERE stage=?", [stage])?;
    db.execute(
        "UPDATE follow_job SET target=?,cursor=0,indexed=0 WHERE stage=?",
        params![serde_json::to_vec(target)?, stage],
    )?;
    db.execute(
        "UPDATE book SET life=?,owner=? WHERE id=?",
        params![target.life, target.owner, stage],
    )?;
    db.execute("INSERT OR IGNORE INTO follow_moved VALUES(?)", [stage])?;
    Ok(())
}
/// Of the holders that fail the check, picks the highest generation and number to take
/// the own book from (a copy of the present state can rank higher while having nothing
/// to give). Returns true when the source changed.
pub(super) fn prefer(db: &Connection, remote: &[Have]) -> Result<bool> {
    let job: Option<(Id, i64, Vec<u8>)> = db
        .prepare_cached("SELECT uid,stage,target FROM follow_job WHERE original=1")?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    let Some((uid, stage, target)) = job else {
        return Ok(false);
    };
    let target: Have = serde_json::from_slice(&target)?;
    let Some(h) = remote
        .iter()
        .find(|h| h.book == uid && h.ready() && (h.life, h.to) > (target.life, target.to))
    else {
        return Ok(false);
    };
    let own = describe(db, 1)?;
    if own.book == uid && check(db, 1, &own, h)? != Decision::Take {
        return Ok(false);
    }
    retarget(db, stage, h)?;
    Ok(true)
}

pub(super) fn request(db: &Connection, old: i64) -> Result<Option<Have>> {
    let mut q =
        db.prepare_cached("SELECT stage,target,cursor,indexed FROM follow_job WHERE original=?")?;
    let mut rows = q.query([old])?;
    let Some(r) = rows.next()? else {
        return Ok(None);
    };
    let mut h: Have = serde_json::from_slice(r.get_ref(1)?.as_blob()?)?;
    let stage: i64 = r.get(0)?;
    let keys: Vec<Key> = db
        .prepare_cached(
            "SELECT kind,key,hash FROM follow_need WHERE stage=? ORDER BY kind,key LIMIT 1024",
        )?
        .query_map([stage], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    h.search = Some(Search {
        target: h.total,
        cursor: r.get(2)?,
        proofs: if keys.is_empty() {
            rows::proofs(db, old)?
        } else {
            vec![]
        },
        keys,
        offered: if r.get::<_, i64>(3)? == 2 {
            offer_hashes(db, old, stage)?
        } else {
            vec![]
        },
    });
    h.want = true;
    h.taking = old == 1;
    h.original = old == 1;
    h.complete = false;
    Ok(Some(h))
}

pub(super) fn serve(
    db: &Connection,
    id: i64,
    h: &Have,
    s: &Search,
    limit: usize,
) -> Result<Option<Page>> {
    if h.total != s.target {
        let mut p = Page::new(h, Mode::Compare);
        p.target = Some(h.total);
        return Ok(Some(p));
    }
    if !s.offered.is_empty() {
        ensure!(id == 1 && s.offered.len() <= 1024, "Invalid offer receipt");
        let mut p = Page::new(h, Mode::Keys);
        p.target = Some(h.total);
        for hash in &s.offered {
            if db
                .prepare_cached("SELECT EXISTS(SELECT 1 FROM follow_seen WHERE book=1 AND hash=?)")?
                .query_row([hash], |r| r.get::<_, bool>(0))?
            {
                p.seen.push(*hash);
            }
        }
        if p.seen.is_empty() {
            return Ok(None);
        }
        rows::finish(db, id, &mut p, true)?;
        return Ok(Some(p));
    }
    if s.keys.is_empty() && s.cursor == 0 && rows::reprove(db, id)? {
        // The sum announced so far was wrong. No set of rows would ever match it.
        let mut p = Page::new(h, Mode::Compare);
        p.target = Some(rows::total(db, id)?);
        return Ok(Some(p));
    }
    let mut p = Page::new(
        h,
        if s.keys.is_empty() {
            Mode::Index
        } else {
            Mode::Keys
        },
    );
    p.target = Some(h.total);
    if s.keys.is_empty() {
        let all = rows::proofs(db, id)?;
        let shared: std::collections::HashSet<_> = all
            .iter()
            .filter(|c| s.proofs.contains(c))
            .map(|c| (c.0, c.1))
            .collect();
        if s.cursor == 0 {
            p.proofs = all;
        }
        p.cursor = s.cursor;
        p.done = true;
        let mut q=db.prepare_cached("SELECT kind,key,month,life,number,format,hash,body IS NULL,id FROM record WHERE book=? AND id>? ORDER BY id")?;
        let mut scan = q.query(params![id, s.cursor])?;
        let mut n = 0;
        while let Some(r) = scan.next()? {
            let kind = r.get(0)?;
            let month = r.get(2)?;
            if shared.contains(&(kind, month)) {
                continue;
            }
            if n > PAGE {
                p.done = false;
                break;
            }
            p.cursor = r.get(8)?;
            let key: Vec<u8> = r.get(1)?;
            n += key.len() + 100;
            p.rows.push(WireRow {
                kind,
                key,
                month,
                life: r.get(3)?,
                number: r.get(4)?,
                format: r.get(5)?,
                hash: r.get(6)?,
                withdrawn: r.get(7)?,
                body: None,
                size: None,
                bad: false,
            });
        }
    } else {
        let mut n = 0;
        for (kind, key, hash) in &s.keys {
            if let Some(mut r) = rows::lookup(db, id, *kind, key)?
                && r.hash == *hash
            {
                r.check(&h.book);
                n += r.cost();
                p.rows.push(r);
                if n > limit {
                    break;
                }
            }
        }
        ensure!(!p.rows.is_empty(), "Comparison source changed");
        rows::note_bad(db, id, &p.rows)?;
    }
    rows::finish(db, id, &mut p, h.complete)?;
    Ok(Some(p))
}

fn copy(
    db: &Connection,
    old: i64,
    stage: i64,
    uid: &Id,
    kind: i64,
    key: &[u8],
    hash: Id,
) -> Result<()> {
    // An earlier target may already have brought this very row.
    if let Some(r) = rows::lookup(db, stage, kind, key)?
        && r.hash == hash
        && !rows::missing(db, stage, kind, key)?
    {
        return Ok(());
    }
    if let Some(r) = rows::lookup(db, old, kind, key)?
        && r.hash == hash
        && r.valid(uid)
    {
        put(db, stage, uid, &r)?;
    } else {
        db.prepare_cached("INSERT OR IGNORE INTO follow_need VALUES(?,?,?,?)")?
            .execute(params![stage, kind, key, hash])?;
    }
    Ok(())
}
fn put(db: &Connection, stage: i64, uid: &Id, r: &WireRow) -> Result<()> {
    rows::store(db, stage, uid, r, true)?;
    Ok(())
}
pub(super) fn drop_stage(db: &Connection, stage: i64) -> Result<()> {
    crate::history::derive::books::forget(db, stage)?;
    db.execute(
        "DELETE FROM place WHERE id IN (SELECT id FROM record WHERE book=?)",
        [stage],
    )?;
    for t in [
        "record",
        "proof",
        "coverage",
        "settled",
        "start",
        "missing",
        "follow_state",
        "follow_seen",
    ] {
        db.execute(&format!("DELETE FROM {t} WHERE book=?"), [stage])?;
    }
    for t in ["follow_need", "follow_job", "follow_moved"] {
        db.execute(&format!("DELETE FROM {t} WHERE stage=?"), [stage])?;
    }
    db.execute("DELETE FROM book WHERE id=?", [stage])?;
    Ok(())
}

pub(super) fn accept(db: &Connection, p: &Page) -> Result<()> {
    let job = db
        .query_row(
            "SELECT original,stage,target,action,settled FROM follow_job WHERE uid=?",
            [p.book],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                    r.get::<_, Vec<u8>>(3)?,
                    r.get::<_, bool>(4)?,
                ))
            },
        )
        .optional()?;
    if p.mode == Mode::Compare {
        let target = Have {
            book: p.book,
            owner: p.owner,
            to: p.to,
            life: p.life,
            total: p.target.context("Missing comparison target")?,
            complete: true,
            original: p.source,
            want: true,
            ..Default::default()
        };
        if let Some((_, stage, raw, ..)) = job {
            let h: Have = serde_json::from_slice(&raw)?;
            if h.total == target.total || (h.life, h.to) > (target.life, target.to) {
                return Ok(());
            }
            return retarget(db, stage, &target);
        }
        let Some((old, h)) = inventory(db)?.into_iter().find(|(_, h)| h.book == p.book) else {
            return Ok(());
        };
        if old == 1
            || h.life > p.life
            || h.life == p.life && h.to == p.to && Some(h.total) == p.target
        {
            return Ok(());
        }
        if p.orphan && !orphaned(db, h.book, &h.owner)? {
            // The removal itself has not arrived here yet.
            return Ok(());
        }
        if h.life == p.life && !p.agreed {
            // A new generation is always compared. A difference is once a day.
            if h.calm {
                return Ok(());
            }
            compared::difference(db, p.book)?;
        }
        return begin(db, old, &target, None, p.agreed);
    }
    if p.mode == Mode::Offer {
        return recover::offer(db, p);
    }
    let Some((old, stage, raw, action, agreed)) = job else {
        return Ok(());
    };
    let h: Have = serde_json::from_slice(&raw)?;
    if p.target != Some(h.total) || p.life != h.life || p.to != h.to || h.owner != p.owner {
        return Ok(());
    }
    if !p.seen.is_empty() {
        ensure!(
            old != 1 && p.source && p.mode == Mode::Keys && p.seen.len() <= 1024,
            "Invalid offer acknowledgment"
        );
        for hash in &p.seen {
            db.prepare_cached("INSERT OR IGNORE INTO follow_seen VALUES(?,?)")?
                .execute(params![old, hash])?;
        }
    }
    if p.mode == Mode::Index {
        let local = rows::proofs(db, old)?;
        for c in p.proofs.iter().filter(|c| local.contains(c)) {
            let mut q = db.prepare_cached(
                "SELECT key,hash FROM record WHERE book=? AND kind=? AND month=?",
            )?;
            let mut keys = q.query(params![old, c.0, c.1])?;
            while let Some(r) = keys.next()? {
                copy(
                    db,
                    old,
                    stage,
                    &p.book,
                    c.0,
                    r.get_ref(0)?.as_blob()?,
                    r.get(1)?,
                )?;
            }
        }
        for r in &p.rows {
            copy(db, old, stage, &p.book, r.kind, &r.key, r.hash)?;
        }
        db.execute(
            "UPDATE follow_job SET cursor=max(cursor,?),indexed=max(indexed,?) WHERE stage=?",
            params![p.cursor, p.done, stage],
        )?;
    } else {
        for r in &p.rows {
            if db
                .prepare_cached(
                    "DELETE FROM follow_need WHERE stage=? AND kind=? AND key=? AND hash=?",
                )?
                .execute(params![stage, r.kind, r.key, r.hash])?
                == 1
            {
                put(db, stage, &p.book, r)?;
            }
        }
    }
    let ready:bool=db.query_row("SELECT indexed AND NOT EXISTS(SELECT 1 FROM follow_need WHERE stage=?1) FROM follow_job WHERE stage=?1",[stage],|r|r.get(0))?;
    if !ready {
        return Ok(());
    }
    if rows::total(db, stage)? != h.total {
        ensure!(
            db.query_row(
                "SELECT EXISTS(SELECT 1 FROM follow_moved WHERE stage=?)",
                [stage],
                |r| r.get::<_, bool>(0)
            )?,
            "Source changed during comparison"
        );
        drop_stage(db, stage)?;
        return begin(db, old, &h, serde_json::from_slice(&action)?, agreed);
    }
    rows::stamp(db, stage, p)?;
    if p.last {
        coverage::store(db, stage, p)?;
    }
    db.execute(
        "UPDATE book SET head=?1,safe=?1 WHERE id=?2",
        params![p.to, stage],
    )?;
    if old == 1 {
        recover::finish(
            db,
            stage,
            &h,
            serde_json::from_slice::<Option<TakeBack>>(&action)?.context("Recovery choice")?,
        )?;
    } else {
        ensure!(p.last, "Incomplete repair source");
        if !agreed && !offer_hashes(db, old, stage)?.is_empty() {
            // Keep both states intact until the owner acknowledges the offer.
            db.execute("UPDATE follow_job SET indexed=2 WHERE stage=?", [stage])?;
            return Ok(());
        }
        compared::done(db, old, stage)?;
        db.execute("UPDATE book SET role=5 WHERE id=?", [old])?;
        db.execute("UPDATE book SET role=2 WHERE id=?", [stage])?;
        crate::history::derive::books::replace(db, old, stage)?;
        drop_stage(db, old)?;
    }
    for t in ["follow_job", "follow_moved"] {
        db.execute(&format!("DELETE FROM {t} WHERE stage=?"), [stage])?;
    }
    Ok(())
}
const OFFERS: &str =
    "FROM record a LEFT JOIN record b ON b.book=?2 AND b.kind=a.kind AND b.key=a.key
    WHERE a.book=?1 AND (b.id IS NULL OR (a.life,a.number)>(b.life,b.number))
    AND NOT EXISTS (SELECT 1 FROM follow_seen f WHERE f.book=a.book AND f.hash=a.hash)
    ORDER BY a.number LIMIT 1024";

fn offer_hashes(db: &Connection, old: i64, stage: i64) -> Result<Vec<Id>> {
    Ok(db
        .prepare_cached(&format!("SELECT a.hash {OFFERS}"))?
        .query_map(params![old, stage], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

pub(super) fn offers(
    db: &Connection,
    id: i64,
    local: &Have,
    remote: Option<&Have>,
    limit: usize,
) -> Result<Option<Page>> {
    let Some(remote) = remote.filter(|h| h.original && !h.taking && h.want) else {
        return Ok(None);
    };
    let mut q =
        db.prepare_cached("SELECT stage,target FROM follow_job WHERE original=? AND indexed=2")?;
    let mut row = q.query([id])?;
    let Some(job) = row.next()? else {
        return Ok(None);
    };
    let target: Have = serde_json::from_slice(job.get_ref(1)?.as_blob()?)?;
    if target.total != remote.total {
        return Ok(None);
    }
    let stage: i64 = job.get(0)?;
    let mut p = Page::new(local, Mode::Offer);
    p.target = Some(target.total);
    let mut q = db.prepare_cached(&format!(
        "SELECT a.kind,a.key,a.month,a.life,a.number,a.format,a.hash,a.body {OFFERS}"
    ))?;
    let mut scan = q.query(params![id, stage])?;
    let mut bytes = 0;
    while let Some(r) = scan.next()? {
        let row = rows::read(r)?;
        if !row.valid(&local.book) {
            continue;
        }
        bytes += row.cost();
        p.rows.push(row);
        if bytes > limit {
            break;
        }
    }
    Ok((!p.rows.is_empty()).then_some(p))
}
