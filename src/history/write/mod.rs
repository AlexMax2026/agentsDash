//! Stores what the indexer reads. New events go into a journal of pending rows, which is folded into the
//! blocks of their sessions between two batches.
pub mod observations;
pub(crate) mod queue;
pub(crate) mod source;
use crate::{
    activity::totals::history as totals,
    history::{
        History, derive,
        facts::{
            self, Cause, Removals,
            events::{self, Codec, Input},
        },
        store::{
            self,
            codec::{Reader, put},
            meta,
            view::View,
            write::Writer,
        },
    },
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::{Duration, Instant},
};

pub(crate) fn digest(sid: u32, day: u32, start: u32, n: i64, data: &[u8]) -> [u8; 16] {
    let mut h = blake3::Hasher::new();
    h.update(b"agentsDash pending 1")
        .update(&sid.to_le_bytes())
        .update(&day.to_le_bytes())
        .update(&start.to_le_bytes())
        .update(&n.to_le_bytes())
        .update(data);
    h.finalize().as_bytes()[..16].try_into().unwrap()
}
/// How long the maintenance between two tasks may take.
const SLICE: Duration = Duration::from_millis(30);

pub(crate) struct Journal {
    pub codec: Codec,
    pub extras: HashMap<u64, events::Extra>,
    pub owners: BTreeMap<u64, Option<u32>>,
    /// Sessions with new pending rows in the open batch.
    changed: Vec<u32>,
    pub cause: Cause,
    _lease: super::folder::Lease,
    next: Instant,
}

impl History {
    pub fn writer(self) -> Result<Writer> {
        let mut journal = Journal {
            codec: Codec::new()?,
            extras: HashMap::new(),
            owners: BTreeMap::new(),
            changed: Vec::new(),
            cause: Cause::Normal,
            _lease: self._lease,
            next: Instant::now() + Duration::from_secs(30),
        };
        self.db.execute_batch(include_str!("preview.sql"))?;
        journal.reload(&self.db)?;
        super::read::install_live(&self.db)?;
        Writer::new(self.db, journal)
    }
    pub fn fold_all(&mut self) -> Result<()> {
        let mut codec = Codec::new()?;
        while fold_one(&self.db, &mut codec)? {}
        let keys = read_runs(&self.db)?;
        merge_keys(&self.db, &keys)
    }
}
impl Journal {
    /// Keep unmerged key owners. Everything else here is per-batch scratch.
    pub(crate) fn release(&mut self) -> Result<()> {
        self.extras = HashMap::new();
        self.codec = Codec::new()?;
        Ok(())
    }

    pub fn reload(&mut self, db: &Connection) -> Result<()> {
        self.owners = read_runs(db)?;
        self.changed.clear();
        Ok(())
    }
    /// `all` is for whoever needs every change of this computer in its records now. Copies of
    /// others never hold that up: they get ready in the calls without it.
    pub fn maintain(&mut self, db: &Connection, all: bool) -> Result<()> {
        if !all {
            derive::books::advance(db, SLICE)?;
            totals::advance(db, SLICE)?;
        }
        if !all && self.next > Instant::now() {
            return Ok(());
        }
        let clock = Instant::now();
        while fold_one(db, &mut self.codec)? {
            if !all && clock.elapsed() >= SLICE {
                return Ok(());
            }
        }
        if all || self.owners.len() > 32768 {
            merge_keys(db, &self.owners)?;
            self.owners.clear();
        }
        if !all {
            totals::look(db, crate::infra::now())?;
        }
        self.next = Instant::now() + Duration::from_secs(30);
        Ok(())
    }
    /// The end of a batch: which session has each new, moved or withdrawn event.
    pub fn record_keys(
        &mut self,
        db: &Connection,
        changes: HashMap<u64, Option<u32>>,
    ) -> Result<()> {
        let mut changes = changes.into_iter().collect::<Vec<_>>();
        changes.sort_unstable();
        if !changes.is_empty() {
            self.count_keys(db, &changes)?;
        }
        let keys = changes.into_iter().map(|(key, _)| key).collect();
        let sessions = std::mem::take(&mut self.changed);
        derive::books::here(db, &self.owners, &sessions, keys)
    }
    fn count_keys(&mut self, db: &Connection, changes: &[(u64, Option<u32>)]) -> Result<()> {
        let mut removed = Removals::default();
        let mut data = vec![];
        let before = meta::int(db, "events")?.unwrap_or(0);
        let mut total = before;
        for &(key, owner) in changes {
            let found = match self.owners.get(&key) {
                Some(owner) => owner.is_some(),
                None => store::identity::find(db, &[key])?[0].is_some(),
            };
            if let Some(_id) = owner {
                removed.retain(key);
                total += i64::from(!found);
            } else if found {
                removed.remove(key);
                total -= 1;
            }
            put(&mut data, key);
            put(&mut data, owner.unwrap_or_default().into());
            self.owners.insert(key, owner);
        }
        removed.check(db, crate::infra::now(), before, self.cause)?;
        meta::set_int(db, "events", total)?;
        db.prepare_cached("INSERT INTO run_key(data) VALUES(?)")?
            .execute([data])?;
        Ok(())
    }
    /// Puts right after a repair which events there are. A named repair is exempt from the brake.
    pub fn correct(&mut self, db: &Connection, changes: &[(u64, Option<u32>)]) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let cause = std::mem::replace(&mut self.cause, Cause::Recovery);
        let result = self.count_keys(db, changes);
        self.cause = cause;
        result
    }
    /// The session of each key. They ascend without duplicates.
    pub fn owned(&self, db: &Connection, keys: &[u64]) -> Result<Vec<Option<u32>>> {
        let stored = store::identity::find(db, keys)?;
        let all = keys.iter().zip(stored);
        Ok(all
            .map(|(key, stored)| self.owners.get(key).copied().unwrap_or(stored))
            .collect())
    }
    pub fn held(&self, db: &Connection, session: u32) -> Result<HashSet<u64>> {
        let mut found = HashSet::new();
        store::identity::each(db, |key, owner| {
            if owner == session {
                found.insert(key);
            }
            Ok(())
        })?;
        for (&key, &owner) in &self.owners {
            if owner == Some(session) {
                found.insert(key);
            } else {
                found.remove(&key);
            }
        }
        Ok(found)
    }
    pub fn append(&mut self, db: &Connection, view: &mut View) -> Result<()> {
        let changes = view.changes.take().context("Missing history change set")?;
        let days = view.days().collect::<Vec<_>>();
        for day in days {
            view.cut(day);
        }
        let mut groups = BTreeMap::<(u32, u32), Vec<(u32, u64)>>::new();
        for (day, seq, key) in changes {
            if let Some(segment) = view.segment(day, seq) {
                groups.entry(segment).or_default().push((seq, key));
            }
        }
        view.changes = Some(Default::default());
        let sid = view.session.id;
        if !groups.is_empty() {
            self.changed.push(sid);
        }
        let now = crate::infra::now();
        for ((day, start), items) in groups {
            let mut changes = vec![];
            let mut deleted = vec![];
            for (seq, key) in items {
                match view.get(key) {
                    Some(f) if f.seq == seq && store::ids::day(f.time)? == day => {
                        changes.push(f.clone())
                    }
                    _ => deleted.push((key, seq)),
                }
            }
            let mut raw = vec![];
            put(&mut raw, deleted.len() as u64);
            for (key, seq) in deleted {
                put(&mut raw, key);
                put(&mut raw, seq.into());
            }
            let (body, place) = if changes.is_empty() {
                (vec![], vec![])
            } else {
                changes.sort_unstable_by_key(|f| (f.time, f.seq));
                let source = derive::Source::new(db, &changes)?;
                self.codec.encode(Input {
                    source: &source,
                    session: &view.session,
                    ids: &view.ids,
                    facts: &changes,
                    extra: &changes
                        .iter()
                        .filter_map(|f| self.extras.get(&f.key).map(|e| (f.seq, *e)))
                        .collect(),
                    local: true,
                })?
            };
            facts::field(&mut raw, &body);
            facts::field(&mut raw, &place);
            let n: i64 = db
                .prepare_cached("UPDATE book SET head=head+1 WHERE id=1 RETURNING head")?
                .query_row([], |r| r.get(0))?;
            let hash = digest(sid, day, start, n, &raw);
            db.prepare_cached("INSERT INTO pending VALUES(?,1,?,?,?,?,?,?)")?
                .execute(params![n, sid, day, start, now, raw, hash])?;
            // The affected blocks and sums are written in this same transaction,
            // after attribution has marked all indirectly changed segments.
            db.prepare_cached("INSERT INTO previewed VALUES(?,?)")?
                .execute(params![n, hash])?;
        }
        source::session(db, view)?;
        Ok(())
    }
}
pub(crate) fn read_runs(db: &Connection) -> Result<BTreeMap<u64, Option<u32>>> {
    let mut owners = BTreeMap::new();
    let mut q = db.prepare("SELECT data FROM run_key ORDER BY id")?;
    let mut rows = q.query([])?;
    while let Some(row) = rows.next()? {
        let mut r = Reader::new(row.get_ref(0)?.as_blob()?);
        while !r.is_empty() {
            let k = r.unsigned();
            let id = r.number();
            owners.insert(k, (id != 0).then_some(id));
        }
        facts::end(&r)?;
    }
    Ok(owners)
}
fn merge_keys(db: &Connection, keys: &BTreeMap<u64, Option<u32>>) -> Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    // Leave the complete run available until the last commit. Applying any
    // prefix twice is safe, including after process termination between leaves.
    let mut pairs = keys.iter().peekable();
    while pairs.peek().is_some() {
        let mut added = Vec::new();
        let mut removed = Vec::new();
        for (&key, &owner) in pairs.by_ref().take(256) {
            if let Some(sid) = owner {
                added.push((key, sid));
            } else {
                removed.push(key);
            }
        }
        let tx = db.unchecked_transaction()?;
        store::identity::remove(&tx, &removed)?;
        store::identity::insert(&tx, &added)?;
        if pairs.peek().is_none() {
            tx.execute("DELETE FROM run_key", [])?;
        }
        tx.commit()?;
    }
    Ok(())
}
fn fold_one(db: &Connection, codec: &mut Codec) -> Result<bool> {
    use rusqlite::OptionalExtension;
    ensure!(db.is_autocommit(), "Cannot fold an active collection batch");
    let Some(id) = db
        .query_row("SELECT session FROM pending ORDER BY id LIMIT 1", [], |r| {
            r.get::<_, u32>(0)
        })
        .optional()?
    else {
        return Ok(false);
    };
    let tx = db.unchecked_transaction()?;
    let session = derive::session::header(&tx, id)?;
    let emptied = session.next == 0;
    let mut loaded = derive::session::load(&tx, session, codec)?;
    derive::persist(&tx, codec, &mut loaded, false)?;
    tx.execute("DELETE FROM pending WHERE book=1 AND session=?", [id])?;
    derive::books::folded(&tx, id, emptied)?;
    derive::again::folded_to(&tx)?;
    tx.commit()?;
    Ok(true)
}
