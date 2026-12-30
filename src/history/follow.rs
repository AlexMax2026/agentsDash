//! Durable history exchange. Only the host writer can enter these functions.
//! No SQLite transaction crosses the network boundary.
use super::{History, facts};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
mod compare;
mod compared;
mod coverage;
mod events;
mod holder;
mod page;
mod project;
mod recover;
mod rows;
pub(crate) use compare::{Apart, apart_db, braked, copied};
pub(crate) use compared::{confirm_db, force_db, state_db};
pub use coverage::Statement;
pub(crate) use coverage::{compared_db, end_db, flush_db, observed_db, own_db, said_db, stated_db};
pub(crate) use holder::{
    advance_db, begin_db, behind_db, consult_db, event_files, fails_db, logs, purge_db, release_db,
    shared_db, split_db, unplaced,
};
use page::Mode;
pub use page::{Page, WireRow};

pub type Id = [u8; 16];
pub type Owner = [u8; 32];
type Mark = (i64, i64, Id);
type Cell = (i64, i64, i64, Id);
type Key = (i64, Vec<u8>, Id);
const PAGE: usize = 1 << 20;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum TakeBack {
    Replace(Owner),
    Additional { book: Id, owner: Owner },
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
struct Search {
    target: Id,
    cursor: i64,
    proofs: Vec<Cell>,
    keys: Vec<Key>,
    offered: Vec<Id>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Have {
    pub book: Id,
    pub owner: Owner,
    pub life: i64,
    pub to: i64,
    pub mark: Option<Id>,
    pub want: bool,
    pub complete: bool,
    pub taking: bool,
    pub original: bool,
    /// Compared today because of a difference, so a new comparison has to wait.
    #[serde(default)]
    pub calm: bool,
    pub total: Id,
    pub missing: Vec<Key>,
    pub coverage: Vec<(String, (i64, i64))>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    search: Option<Search>,
}

impl Have {
    /// A state that can be the source of a take-back right now.
    pub(crate) fn ready(&self) -> bool {
        self.life > 0 && !self.taking && self.search.is_none()
    }
}

pub fn bind(h: &mut History, owner: Owner) -> Result<()> {
    bind_db(&h.db, owner)
}
pub(crate) fn tables_db(db: &Connection) -> Result<()> {
    Ok(db.execute_batch(include_str!("follow/schema.sql"))?)
}
pub(crate) fn bind_db(db: &Connection, owner: Owner) -> Result<()> {
    tables_db(db)?;
    db.execute(
        "INSERT OR IGNORE INTO meta SELECT 'shared',0 FROM book WHERE id=1 AND owner IS NULL",
        [],
    )?;
    ensure!(
        db.execute(
            "UPDATE book SET owner=?1 WHERE id=1 AND (owner IS NULL OR owner=?1)",
            [owner]
        )? == 1,
        "A new owner requires a new generation"
    );
    Ok(())
}
pub fn have(h: &History) -> Result<Vec<Have>> {
    have_db(&h.db)
}
pub(crate) fn have_db(db: &Connection) -> Result<Vec<Have>> {
    // A snapshot is a transaction already.
    let tx = db
        .is_autocommit()
        .then(|| db.unchecked_transaction())
        .transpose()?;
    let mut result = vec![];
    for (id, h) in inventory(db)? {
        if result.iter().any(|v: &Have| v.book == h.book) {
            continue;
        }
        if let Some(mut request) = compare::request(db, id)? {
            // The peer authenticates this writer before processing any recovery request.
            // When replacing a lost folder, the desired old UID is still a distinct book.
            if id == 1 {
                if request.book == h.book {
                    request.owner = h.owner;
                } else {
                    result.push(h);
                    request.original = false;
                }
            }
            result.push(request);
        } else {
            result.push(h);
        }
    }
    if let Some(tx) = tx {
        tx.commit()?;
    }
    Ok(result)
}
fn inventory(db: &Connection) -> Result<Vec<(i64, Have)>> {
    let ids = db
        .prepare_cached(
            "SELECT id FROM book WHERE (role<5 OR id IN (SELECT original FROM follow_job))
             AND id NOT IN (SELECT stage FROM follow_job) ORDER BY id",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    ids.into_iter()
        .map(|id| {
            let mut h = describe(db, id)?;
            h.calm = id != 1 && compared::calm(db, h.book)?;
            Ok((id, h))
        })
        .collect()
}
/// One book as its holder describes it. A backup has the same tables.
fn describe(db: &Connection, id: i64) -> Result<Have> {
    let mut h = db
        .prepare_cached(
            "SELECT uid,coalesce(owner,zeroblob(32)),life,head,role,
            (SELECT mark FROM start WHERE book=b.id AND number<=b.head ORDER BY number DESC LIMIT 1)
         FROM book b WHERE id=?",
        )?
        .query_row([id], |r| {
            let role: i64 = r.get(4)?;
            Ok(Have {
                book: r.get(0)?,
                owner: r.get(1)?,
                life: r.get(2)?,
                to: r.get(3)?,
                mark: r.get(5)?,
                want: true,
                complete: role <= 2,
                taking: role == 4,
                original: id == 1,
                ..Default::default()
            })
        })?;
    h.total = rows::total(db, id)?;
    h.missing = db
        .prepare_cached(
            "SELECT kind,key,hash FROM missing WHERE book=? ORDER BY kind,key LIMIT 1024",
        )?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    h.coverage = coverage::list(db, id, h.to)?
        .into_iter()
        .map(|s| {
            let version = s.version();
            (s.source, version)
        })
        .collect();
    Ok(h)
}
pub fn take_back(h: &mut History, holder: &Have, action: TakeBack) -> Result<()> {
    h.fold_all()?;
    take_back_db(&h.db, holder, action)
}
pub(crate) fn take_back_db(db: &Connection, holder: &Have, action: TakeBack) -> Result<()> {
    begin_db(db, holder, action)?;
    Ok(())
}

pub fn send(h: &mut History, remote: &[Have]) -> Result<Option<Page>> {
    send_limit(h, remote, PAGE)
}
pub fn send_limit(h: &mut History, remote: &[Have], bytes: usize) -> Result<Option<Page>> {
    if h.db
        .query_row("SELECT EXISTS(SELECT 1 FROM pending)", [], |r| {
            r.get::<_, bool>(0)
        })?
    {
        h.fold_all()?;
    }
    prepare(&h.db, remote, bytes.min(PAGE), || Ok(()))
}
pub(crate) fn send_db(db: &Connection, remote: &[Have]) -> Result<Option<Page>> {
    prepare(db, remote, PAGE, || Ok(()))
}
fn prepare(
    db: &Connection,
    remote: &[Have],
    limit: usize,
    after: impl FnOnce() -> Result<()>,
) -> Result<Option<Page>> {
    let tx = db.unchecked_transaction()?;
    // The other side has to hear of a new source before it can answer from it.
    let changed = compare::prefer(&tx, remote)?;
    let mut outgoing = None;
    for (id, local) in inventory(&tx)? {
        if changed && id == 1 {
            outgoing = Some((id, Page::new(&local, Mode::Taking)));
            break;
        }
        if let Some(page) = next(
            &tx,
            id,
            &local,
            remote.iter().find(|v| v.book == local.book),
            limit,
        )? {
            outgoing = Some((id, page));
            break;
        }
    }
    tx.commit()?;
    let Some((id, page)) = outgoing else {
        return Ok(None);
    };
    after()?;
    // A page comes from a single snapshot. Moving a block before the barrier
    // cannot remove it from the bytes already selected for this page.
    if id == 1 && page.mode != Mode::Taking {
        let first = holder::share(db)?;
        let safe: i64 = db.query_row("SELECT safe FROM book WHERE id=1", [], |r| r.get(0))?;
        if first || page.to > safe {
            ensure!(facts::sync(db)? >= page.to, "History sync failed");
        }
    }
    Ok(Some(page))
}

fn next(
    db: &Connection,
    id: i64,
    local: &Have,
    remote: Option<&Have>,
    limit: usize,
) -> Result<Option<Page>> {
    if let Some(p) = compare::offers(db, id, local, remote, limit)? {
        return Ok(Some(p));
    }
    if local.taking || remote.is_some_and(|h| !h.want) {
        return Ok(None);
    }
    let mut from = 0;
    if let Some(h) = remote {
        ensure!(h.life > 0 && h.to >= 0, "Invalid history cursor");
        if let Some(search) = &h.search {
            if !local.original && (local.total != search.target || !search.offered.is_empty()) {
                return Ok(None);
            }
            return compare::serve(db, id, local, search, limit);
        }
        if let Some(p) = repair(db, id, local, h, limit)? {
            return Ok(Some(p));
        }
        if h.original || h.taking {
            return Ok(None);
        }
        match compare::check(db, id, local, h)? {
            compare::Decision::Take if id == 1 => {
                if compare::braked(db)? {
                    compare::ask(db)?;
                    return Ok(None);
                }
                compare::begin(db, 1, h, Some(TakeBack::Replace(local.owner)), false)?;
                return Ok(Some(Page::new(local, Mode::Taking)));
            }
            compare::Decision::Take => return compare::inherit(db, local, h),
            compare::Decision::Compare(agreed) => {
                if !local.complete {
                    return Ok(None);
                }
                let mut p = Page::new(local, Mode::Compare);
                p.agreed = agreed;
                p.target = Some(local.total);
                if !agreed && h.life == local.life && rows::reprove(db, id)? {
                    // Headers can be equal while this sum was wrong.
                    p.target = Some(rows::total(db, id)?);
                }
                return Ok(Some(p));
            }
            compare::Decision::Follow => {}
        }
        from = h.to;
        if h.calm && from == local.to && h.total != local.total {
            return Ok(None);
        }
        if from == local.to
            && (!local.complete
                || h.complete
                    && !local
                        .coverage
                        .iter()
                        .any(|(name, v)| !h.coverage.iter().any(|(n, t)| n == name && t >= v)))
        {
            return Ok(None);
        }
    }
    if !local.complete && from >= local.to {
        return Ok(None);
    }
    let mut p = Page::new(local, Mode::Follow);
    p.from = from;
    let mut cost = 0;
    let mut query = db.prepare_cached(
        "SELECT kind,key,month,life,number,format,hash,body,0 FROM record r
         WHERE book=?1 AND number>?2 AND number<=?3 AND NOT EXISTS(
           SELECT 1 FROM missing m WHERE m.book=r.book AND m.kind=r.kind AND m.key=r.key)
         UNION ALL SELECT kind,key,month,life,number,format,hash,NULL,1 FROM missing
         WHERE book=?1 AND number>?2 AND number<=?3 ORDER BY number",
    )?;
    let mut input = query.query(params![id, from, local.to])?;
    while let Some(r) = input.next()? {
        let mut row = rows::read(r)?;
        if (cost > limit || p.rows.len() >= 4096)
            && p.rows.last().is_some_and(|last| last.number != row.number)
        {
            p.to = p.rows.last().unwrap().number;
            break;
        }
        if r.get::<_, bool>(8)? {
            row.bad = true;
            row.withdrawn = row.digest(&local.book) == row.hash;
        } else {
            row.check(&local.book);
        }
        cost += row.cost();
        p.rows.push(row);
    }
    drop(input);
    drop(query);
    rows::note_bad(db, id, &p.rows)?;
    let full = local.complete && p.to == local.to;
    if !full {
        p.left=db.prepare_cached("SELECT coalesce(sum(length(body)),0)+coalesce((SELECT remaining FROM follow_state WHERE book=?1),0) FROM record WHERE book=?1 AND number>?2")?
            .query_row(params![id,p.to],|r|r.get(0))?;
    }
    rows::finish(db, id, &mut p, full)?;
    Ok(Some(p))
}
fn repair(db: &Connection, id: i64, local: &Have, h: &Have, limit: usize) -> Result<Option<Page>> {
    let mut p = Page::new(local, Mode::Repair);
    let mut size = 0;
    for (kind, key, hash) in &h.missing {
        if let Some(row) = rows::lookup(db, id, *kind, key)?
            && row.hash == *hash
            && row.valid(&local.book)
        {
            size += row.cost();
            p.rows.push(row);
            if size > limit {
                break;
            }
        }
    }
    Ok((!p.rows.is_empty()).then_some(p))
}
pub fn receive(h: &mut History, page: Page) -> Result<()> {
    if page.mode != Mode::Follow {
        h.fold_all()?;
    }
    receive_db(&h.db, page)?;
    // The resident does this in slices between its other work.
    super::derive::books::settle(&h.db)
}
pub(crate) fn receive_db(db: &Connection, p: Page) -> Result<()> {
    ensure!(
        p.from >= 0
            && p.to >= p.from
            && p.life > 0
            && p.last == p.total.is_some()
            && (p.last || p.coverage.is_empty()),
        "Invalid exchange header"
    );
    for r in &p.rows {
        ensure!(
            (1..=p.to).contains(&r.number)
                && (1..=p.life).contains(&r.life)
                && r.kind > 0
                && r.format > 0
                && !r.key.is_empty()
                && r.key.len() <= facts::MAX_BODY,
            "Invalid row header"
        );
    }
    // A relay can be asked for this page as soon as the commit returns.
    db.execute_batch("PRAGMA synchronous=FULL; PRAGMA fullfsync=ON")?;
    let result = (|| -> Result<()> {
        let tx = db.unchecked_transaction()?;
        match p.mode {
            Mode::Follow => follow(&tx, &p)?,
            Mode::Repair => repair_page(&tx, &p)?,
            Mode::Compare | Mode::Index | Mode::Keys | Mode::Offer => compare::accept(&tx, &p)?,
            Mode::Taking => {}
        }
        tx.commit()?;
        Ok(())
    })();
    db.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA fullfsync=OFF")?;
    result
}
fn repair_page(db: &Connection, p: &Page) -> Result<()> {
    let Some((id, _)) = inventory(db)?.into_iter().find(|(_, h)| h.book == p.book) else {
        return Ok(());
    };
    let mut changes = project::Changes::new(db, id)?;
    let mut dims = crate::history::store::dims::Dims::new();
    for r in &p.rows {
        if r.valid(&p.book) && db.prepare_cached("SELECT EXISTS(SELECT 1 FROM missing WHERE book=? AND kind=? AND key=? AND hash=?)")?.query_row(params![id,r.kind,r.key,r.hash],|v|v.get::<_,bool>(0))? {
            changes.store(&p.book,r,true)?.context("Repair failed")?;
            if id == 1 && r.kind == facts::Kind::Events as i64 {
                // A copy derives its sessions below. The own ones have an index of their own.
                let (session, _) = project::session(&r.key)?;
                let session = dims.session(db, session.app, &session.thread)?.id;
                super::mend::arrived(db, session)?;
            }
        }
    }
    changes.derive()
}
fn follow(db: &Connection, p: &Page) -> Result<()> {
    let row: Option<(i64, i64, i64, Owner)> = db
        .prepare_cached(
            "SELECT id,life,head,owner FROM book WHERE uid=? AND role<5 ORDER BY id LIMIT 1",
        )?
        .query_row([p.book], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()?;
    let (id, head) = if let Some((id, life, head, owner)) = row {
        if id == 1 || p.life != life || p.to < head || p.from > head {
            return Ok(());
        }
        ensure!(
            p.owner == owner,
            "Book owner changed without a new generation"
        );
        (id, head)
    } else {
        if p.from != 0 {
            return Ok(());
        }
        db.execute(
            "INSERT INTO book(uid,life,head,safe,role,owner) VALUES(?,?,0,0,3,?)",
            params![p.book, p.life, p.owner],
        )?;
        (db.last_insert_rowid(), 0)
    };
    ensure!(
        p.rows.is_sorted_by_key(|r| r.number),
        "Unordered history page"
    );
    let mut changes = project::Changes::new(db, id)?;
    for r in &p.rows {
        ensure!(r.number > p.from, "Out-of-window record");
        changes.store(&p.book, r, false)?;
    }
    changes.derive()?;
    rows::stamp(db, id, p)?;
    let mut complete = false;
    if p.last && p.total == Some(rows::total(db, id)?) {
        coverage::store(db, id, p)?;
        compared::equal(db, p.book)?;
        complete = true;
    }
    if head != p.to || complete {
        db.execute(
            "UPDATE book SET head=?,safe=?,role=CASE WHEN ? THEN 2 ELSE role END WHERE id=?",
            params![p.to, p.to, complete, id],
        )?;
    }
    db.execute("INSERT INTO follow_state(book,remaining) VALUES(?,?) ON CONFLICT(book) DO UPDATE SET remaining=excluded.remaining WHERE remaining<>excluded.remaining",params![id,p.left])?;
    Ok(())
}

/// The sums of a book whose rows were put in one by one.
pub(crate) fn reprove_db(db: &Connection, id: i64) -> Result<Id> {
    rows::reprove(db, id)?;
    rows::total(db, id)
}

pub(crate) fn rebuild_db(db: &Connection) -> Result<()> {
    tables_db(db)?;
    let mut q=db.prepare("SELECT r.kind,r.key,r.month,r.life,r.number,r.format,r.hash,r.body,r.book,r.id,b.uid FROM record r JOIN book b ON b.id=r.book WHERE b.role=2 AND r.kind=1 AND r.body IS NOT NULL")?;
    let mut scan = q.query([])?;
    while let Some(r) = scan.next()? {
        let row = rows::read(r)?;
        ensure!(row.valid(&r.get(10)?), "Damaged backup record");
    }
    Ok(())
}

/// The caller has already saved the local "unwanted" choice. A repeated
/// deletion after a restart is safe, including a half-received first copy.
pub(crate) fn discard_db(db: &Connection, uid: Id) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    ensure!(!tx.query_row("SELECT EXISTS(SELECT 1 FROM book WHERE uid=?1 AND (id=1 OR role IN (1,4))) OR EXISTS(SELECT 1 FROM follow_job WHERE uid=?1 AND original=1)",[uid],|r|r.get::<_,bool>(0))?,"Cannot remove local history");
    let ids = tx
        .prepare("SELECT id FROM book WHERE uid=?")?
        .query_map([uid], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in ids {
        compare::drop_stage(&tx, id)?;
    }
    tx.commit()?;
    Ok(())
}
