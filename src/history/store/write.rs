//! The only writer of the event store. A batch is one transaction that ends with every table in
//! agreement: segments, sums, the index of keys, dictionaries and the positions in the logs.
//!
//! ```text
//! begin -> put(event) ... -> commit
//!            |                 attribute each changed session, encode its changed segments,
//!            |                 add up its changed days, update the index of keys
//!            +-> session in memory (View), read from its segments at first use
//! ```
use super::{
    CALL, Fact, Kind, LINKED, RESPONSE, Session, TURN,
    codec::{Packer, Unpacker},
    dims::Dims,
    files::{self, PRESENT},
    identity,
    ids::{self, EventId},
    link,
    merge::{COUNTER, Relation, Verdict, merge, same_content},
    meta, rollup,
    segment::{self, Scan, Want},
    view::View,
};
use crate::{
    activity::adapters::{App, Author, CURSOR_SCHEMA, Cursor, Event, Usage},
    history::{derive, write::Journal},
};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, Row, ffi, params};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    time::{Duration, Instant, UNIX_EPOCH},
};

/// Events in memory between batches. A session with more stays only while it is the latest.
const CACHED: usize = 16_384;
/// Sessions that nobody wrote to for this long leave the memory.
pub const IDLE: Duration = Duration::from_secs(15 * 60);
/// Calls that wait for the response that made them.
const PENDING: usize = 256;

/// The log that a batch reads.
pub struct Source {
    pub app: App,
    /// Number of its row in `file`.
    pub file: i64,
    /// An event in the store has its text in this log.
    pub owns: bool,
    /// While a known log is read again from the start: keys whose position is up to date.
    placed: Option<HashSet<u64>>,
}
impl Source {
    pub fn new(app: App, file: i64, again: bool) -> Self {
        Self {
            app,
            file,
            owns: false,
            placed: again.then(HashSet::new),
        }
    }
    fn place(&mut self, key: u64) {
        self.owns = true;
        if let Some(placed) = &mut self.placed {
            placed.insert(key);
        }
    }
}

/// An event and what it does not say about its line.
struct Line<'a> {
    event: &'a Event,
    author: Option<Author>,
    pos: i64,
}

struct Cached {
    view: View,
    /// `Writer::clock` and the time of the last use.
    tick: u64,
    used: Instant,
}

/// What the open transaction has changed besides sessions.
#[derive(Default)]
struct Batch {
    /// `Writer::clock` when it began. Sessions used since then stay in memory.
    tick: u64,
    /// The new session of every key that came, moved or left.
    owners: HashMap<u64, Option<u32>>,
    /// Earliest new and earliest removed event of each profile.
    seen: HashMap<u32, i64>,
    unseen: HashMap<u32, i64>,
    logs: HashMap<i64, State>,
    /// When a log was created, in microseconds.
    born: HashMap<i64, Option<i64>>,
}

/// What a batch needs to know about another log.
#[derive(Clone, Copy, Default)]
struct State {
    /// It is on disk.
    present: bool,
    /// An older parser read it, and it is going to be read again. Until then its events are only a
    /// stopgap: a log that has them too takes them, as if this one were empty.
    outdated: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// From BEGIN to the end of COMMIT, with reading and parsing.
    pub total: Duration,
    /// Encoding, writing and COMMIT.
    pub commit: Duration,
    pub events: usize,
}

/// Counted only after `Writer::measure`.
#[derive(Default)]
pub struct Stats {
    pub batches: Vec<Timing>,
    /// Segments encoded, and sessions read from the store.
    pub segments: u64,
    pub loads: u64,
}

pub struct Writer {
    pub(crate) journal: Journal,
    pub db: Connection,
    pub dims: Dims,
    packer: Packer,
    unpacker: Unpacker,
    scan: Scan,
    views: HashMap<u32, Cached>,
    /// Numbers of the sessions in `views` by app and thread.
    threads: [HashMap<String, u32>; 3],
    clock: u64,
    /// `PRAGMA data_version` when the caches were filled.
    version: i64,
    batch: Batch,
    stats: Option<Stats>,
}

impl Writer {
    pub(crate) fn new(db: Connection, journal: Journal) -> Result<Self> {
        db.set_prepared_statement_cache_capacity(64);
        Ok(Self {
            journal,
            version: version(&db)?,
            db,
            dims: Dims::new(),
            packer: Packer::new()?,
            unpacker: Unpacker::new()?,
            scan: Scan::default(),
            views: HashMap::new(),
            threads: Default::default(),
            clock: 0,
            batch: Batch::default(),
            stats: None,
        })
    }
    /// Maintenance between two batches, see `Journal::maintain`.
    pub fn maintain_history(&mut self, all: bool) -> Result<()> {
        self.journal.maintain(&self.db, all)
    }

    pub fn measure(&mut self) {
        self.stats = Some(Stats::default());
    }
    pub fn stats(&self) -> Option<&Stats> {
        self.stats.as_ref()
    }
    /// Pages of 4 KiB that this connection has written to the write-ahead log.
    pub fn pages_written(&self) -> i64 {
        let (mut pages, mut highest) = (0, 0);
        // SAFETY: the handle belongs to an open connection, and both pointers are valid.
        unsafe {
            ffi::sqlite3_db_status(
                self.db.handle(),
                ffi::SQLITE_DBSTATUS_CACHE_WRITE,
                &mut pages,
                &mut highest,
                0,
            );
        }
        pages.into()
    }

    /// Frees the memory that a long import has filled.
    pub fn release(&mut self) -> Result<()> {
        self.forget();
        self.scan = Scan::default();
        self.journal.release()?;
        self.packer = Packer::new()?;
        self.unpacker = Unpacker::new()?;
        self.db.flush_prepared_statement_cache();
        self.db.execute_batch("PRAGMA shrink_memory")?;
        Ok(())
    }

    fn forget(&mut self) {
        self.views = HashMap::new();
        self.threads = Default::default();
        self.dims.clear();
    }

    /// Starts a batch. True when another connection has written since the last one: then every
    /// cache is empty, and the caller has to read its own again.
    pub fn begin(&mut self) -> Result<bool> {
        self.db.prepare_cached("BEGIN IMMEDIATE")?.execute([])?;
        self.clock += 1;
        self.close();
        let version = version(&self.db)?;
        let foreign = version != self.version;
        if foreign {
            self.version = version;
            self.forget();
        }
        self.drop_idle(IDLE);
        Ok(foreign)
    }

    /// Each batch does this too, but without news there is none. Only between batches.
    pub fn drop_idle(&mut self, limit: Duration) {
        self.evict(|cached| cached.used.elapsed() > limit);
    }

    /// Writes what the batch has changed. After an error the caller rolls back.
    /// `started` and `events` are for the statistics.
    pub fn commit(&mut self, started: Instant, events: usize) -> Result<()> {
        let flush = Instant::now();
        self.flush()?;
        self.db.prepare_cached("COMMIT")?.execute([])?;
        if let Some(stats) = &mut self.stats {
            stats.batches.push(Timing {
                total: started.elapsed(),
                commit: flush.elapsed(),
                events,
            });
        }
        self.close();
        self.trim();
        Ok(())
    }

    /// Undoes the open batch, if there is one, and forgets everything that it touched.
    pub fn rollback(&mut self) -> Result<()> {
        let since = self.batch.tick;
        self.close();
        self.evict(|cached| cached.tick >= since);
        self.dims.clear();
        // SQLite may have rolled back by itself, for example when the disk is full.
        if !self.db.is_autocommit() {
            self.db.execute_batch("ROLLBACK")?;
        }
        self.journal.reload(&self.db)
    }

    /// Between batches only the latest session is protected from `trim`.
    fn close(&mut self) {
        self.journal.extras.clear();
        self.batch = Batch {
            tick: self.clock,
            ..Default::default()
        };
    }

    fn evict(&mut self, leaves: impl Fn(&Cached) -> bool) {
        let threads = &mut self.threads;
        self.views.retain(|_, cached| {
            let stays = !leaves(cached);
            if !stays {
                let session = &cached.view.session;
                threads[slot(session.app)].remove(&session.thread);
            }
            stays
        });
    }

    /// Drops the sessions used least recently, but none that the open batch has looked at.
    fn trim(&mut self) {
        let mut size: usize = self.views.values().map(|c| c.view.facts().len()).sum();
        while size > CACHED {
            let Some(oldest) = self.views.values().min_by_key(|c| c.tick) else {
                return;
            };
            let tick = oldest.tick;
            if tick >= self.batch.tick {
                return;
            }
            size -= oldest.view.facts().len();
            self.evict(|cached| cached.tick == tick);
        }
    }

    fn view(&mut self, id: u32) -> Result<&mut View> {
        self.clock += 1;
        if !self.views.contains_key(&id) {
            let session = self
                .db
                .prepare_cached(
                    "SELECT id,app,thread,parent,first,last,next,outcome FROM session WHERE id=?",
                )?
                .query_row([id], |row| Ok(session(row)))
                .optional()?
                .with_context(|| format!("Session {id} is not in the database"))??;
            self.load(session)?;
        }
        let cached = self
            .views
            .get_mut(&id)
            .context("The session was just read")?;
        cached.tick = self.clock;
        cached.used = Instant::now();
        Ok(&mut cached.view)
    }

    /// The number of a session that exists. It is in memory afterwards.
    fn find(&mut self, app: App, thread: &str) -> Result<Option<u32>> {
        if let Some(&id) = self.threads[slot(app)].get(thread) {
            return Ok(Some(id));
        }
        let session = self
            .db
            .prepare_cached(
                "SELECT id,app,thread,parent,first,last,next,outcome FROM session
                 WHERE app=? AND thread=?",
            )?
            .query_row(params![app.number(), thread], |row| Ok(session(row)))
            .optional()?;
        let Some(session) = session else {
            return Ok(None);
        };
        let session = session?;
        let id = session.id;
        self.load(session)?;
        Ok(Some(id))
    }

    fn load(&mut self, session: Session) -> Result<()> {
        let (app, id, thread) = (session.app, session.id, session.thread.clone());
        if let Some(stats) = &mut self.stats {
            stats.loads += u64::from(session.next > 0);
        }
        let codec = &mut self.journal.codec;
        let mut view = derive::session::load(&self.db, session, codec)?.view;
        view.changes = Some(Default::default());
        let cached = Cached {
            view,
            tick: self.clock,
            used: Instant::now(),
        };
        self.threads[slot(app)].insert(thread, id);
        self.views.insert(id, cached);
        self.trim();
        Ok(())
    }

    /// Takes one parsed event from a line at `pos`. The store keeps every key once. False when the
    /// format has no room for the event, for example for its date.
    /// `author` is who wrote a prompt, which only the caller can tell from the line.
    pub fn put(
        &mut self,
        source: &mut Source,
        event: &Event,
        author: Option<Author>,
        pos: i64,
    ) -> Result<bool> {
        let line = Line { event, author, pos };
        let key = ids::key(&event.key);
        let own = self.find(source.app, &event.thread)?;
        let Some(owner) = self.owner(key, own)? else {
            return self.add(None, source, &line);
        };
        let view = self.view(owner)?;
        let stored = view
            .get(key)
            .with_context(|| format!("Session {owner} lost an event that the index names"))?;
        let file = stored.file;
        if file != source.file && self.state(file)?.outdated {
            return self.add(Some(owner), source, &line);
        }
        let born = if source.app == App::Claude && file != source.file {
            self.born(file)?.zip(self.born(source.file)?)
        } else {
            None
        };
        let view = self.view(owner)?;
        let stored = view.get(key).context("The event was just read")?;
        if view.session.app != source.app || stored.kind.label() != event.kind {
            // Two keys with the same hash. The first one stays.
            let count = meta::int(&self.db, "collisions")?.unwrap_or(0);
            meta::set_int(&self.db, "collisions", count + 1)?;
            return Ok(true);
        }
        if own != Some(owner) {
            let relation = Relation::OtherSession { born };
            if merge(source.app, stored, event, relation) == Verdict::Keep {
                return Ok(true);
            }
            return self.add(Some(owner), source, &line);
        }
        let (place, time) = (stored.pos, stored.time);
        // Most repeated lines differ in time already.
        let new = if time == event.time {
            self.fact(owner, source, &line)?
        } else {
            None
        };
        let stale = if file != source.file {
            !self.state(file)?.present
        } else {
            source
                .placed
                .as_ref()
                .is_some_and(|placed| !placed.contains(&key))
        };
        let view = self.view(owner)?;
        let stored = view.get(key).context("The event was just read")?;
        let relation = Relation::SameSession {
            equal: new.as_ref().is_some_and(|new| same_content(stored, new)),
            stale,
            later: file == source.file && pos > place,
            born,
        };
        match merge(source.app, stored, event, relation) {
            Verdict::Keep => {}
            Verdict::Position => {
                let number = event.source_line.map(u32::try_from).transpose()?;
                view.edit(key, |fact| {
                    fact.file = source.file;
                    fact.pos = pos;
                    fact.line = number;
                    fact.author = author;
                    // Its line and position are in the same log.
                    fact.turn_start = event.turn_start.clone().map(Box::new);
                });
                source.place(key);
            }
            Verdict::Replace | Verdict::Move => {
                let (profile, time) = (stored.own, stored.time);
                let new = match new {
                    Some(new) => new,
                    None => match self.fact(owner, source, &line)? {
                        Some(new) => new,
                        None => return Ok(false),
                    },
                };
                lower(&mut self.batch.unseen, profile, time);
                lower(&mut self.batch.seen, new.own, new.time);
                self.view(owner)?.replace(new)?;
                self.parent(owner, event)?;
                source.place(key);
            }
        }
        Ok(true)
    }

    /// None for an event that the format cannot hold.
    fn fact(&mut self, session: u32, source: &Source, line: &Line) -> Result<Option<Fact>> {
        self.view(session)?;
        let cached = self
            .views
            .get_mut(&session)
            .context("The session was just read")?;
        let ids = &mut cached.view.ids;
        match self
            .dims
            .fact(&self.db, line.event, source.file, line.pos, ids)
        {
            Ok(fact) => Ok(Some(Fact {
                author: line.author,
                ..fact
            })),
            Err(error) if error.chain().any(|cause| cause.is::<rusqlite::Error>()) => Err(error),
            Err(_) => Ok(None),
        }
    }

    /// Stores an event in its own session, after taking its key from the session `from`.
    fn add(&mut self, from: Option<u32>, source: &mut Source, line: &Line) -> Result<bool> {
        let event = line.event;
        let session = match self.find(source.app, &event.thread)? {
            Some(session) => session,
            None => {
                let session = self.dims.session(&self.db, source.app, &event.thread)?;
                let id = session.id;
                self.load(session)?;
                id
            }
        };
        let Some(fact) = self.fact(session, source, line)? else {
            return Ok(false);
        };
        if let Some(from) = from {
            self.take(from, fact.key)?;
        }
        self.batch.owners.insert(fact.key, Some(session));
        lower(&mut self.batch.seen, fact.own, fact.time);
        source.place(fact.key);
        self.view(session)?.insert(fact)?;
        self.parent(session, event)?;
        Ok(true)
    }

    /// Complete a session during discovery without rewriting its events. A cached
    /// view must keep the link when the transcript next grows.
    pub(crate) fn fill_parent(&mut self, id: u32, parent: &str) -> Result<()> {
        let mut session = derive::session::header(&self.db, id)?;
        if session.parent != 0 {
            return Ok(());
        }
        self.dims.parent(&self.db, &mut session, parent)?;
        self.dims.save(&self.db, &session)?;
        crate::history::write::source::session_field(&self.db, &session, 1, parent)?;
        if let Some(cached) = self.views.get_mut(&id) {
            cached.tick = self.clock;
            cached.view.session.parent = session.parent;
        }
        Ok(())
    }

    fn parent(&mut self, session: u32, event: &Event) -> Result<()> {
        self.view(session)?;
        let cached = self
            .views
            .get_mut(&session)
            .context("The session was just read")?;
        if cached.view.parent != event.parent {
            cached.view.parent.clone_from(&event.parent);
            self.dims
                .parent(&self.db, &mut cached.view.session, &event.parent)?;
        }
        Ok(())
    }

    fn take(&mut self, session: u32, key: u64) -> Result<()> {
        if let Some(fact) = self.view(session)?.remove(key) {
            self.batch.owners.insert(key, None);
            lower(&mut self.batch.unseen, fact.own, fact.time);
        }
        Ok(())
    }

    /// The session that holds a key. `likely` is looked at before the index.
    fn owner(&mut self, key: u64, likely: Option<u32>) -> Result<Option<u32>> {
        if let Some(&owner) = self.batch.owners.get(&key) {
            return Ok(owner);
        }
        if let Some(session) = likely
            && self.view(session)?.get(key).is_some()
        {
            return Ok(Some(session));
        }
        if let Some(owner) = self.journal.owners.get(&key) {
            return Ok(*owner);
        }
        Ok(identity::find(&self.db, &[key])?.pop().flatten())
    }

    fn state(&mut self, file: i64) -> Result<State> {
        if let Some(&state) = self.batch.logs.get(&file) {
            return Ok(state);
        }
        let state = self
            .db
            .prepare_cached("SELECT flags,parser FROM file WHERE id=?")?
            .query_row([file], |row| {
                let present = row.get::<_, u32>(0)? & PRESENT != 0;
                let parser: u32 = row.get(1)?;
                Ok(State {
                    present,
                    outdated: present && parser != CURSOR_SCHEMA,
                })
            })
            .optional()?
            .unwrap_or_default();
        self.batch.logs.insert(file, state);
        Ok(state)
    }

    /// When a log was created, in microseconds. None when it is gone or its disk does not tell.
    fn born(&mut self, file: i64) -> Result<Option<i64>> {
        if let Some(&born) = self.batch.born.get(&file) {
            return Ok(born);
        }
        let meta = files::get(&self.db, file)?.and_then(|log| fs::metadata(log.path).ok());
        let created = meta.and_then(|meta| meta.created().ok());
        let age = created.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
        let born = age.map(|age| i64::try_from(age.as_micros())).transpose()?;
        self.batch.born.insert(file, born);
        Ok(born)
    }

    /// Which sessions hold events of each log. Reads one column of every segment.
    pub fn holders(&mut self) -> Result<HashMap<i64, Vec<u32>>> {
        let want = Want {
            file: true,
            ..Default::default()
        };
        let mut holders = HashMap::<i64, Vec<u32>>::new();
        let mut select = self.db.prepare("SELECT id,core FROM segment")?;
        let mut rows = select.query([])?;
        while let Some(row) = rows.next()? {
            let id = EventId::unpack(row.get(0)?)?;
            let core = row.get_ref(1)?.as_blob()?;
            // Nothing can be removed from a damaged segment. The writer repairs it on its own.
            if self.scan.read(&mut self.unpacker, id, core, want).is_err() {
                continue;
            }
            let mut files = self.scan.file.clone();
            files.sort_unstable();
            files.dedup();
            for file in files {
                holders.entry(file).or_default().push(id.session);
            }
        }
        for sessions in holders.values_mut() {
            sessions.sort_unstable();
            sessions.dedup();
        }
        Ok(holders)
    }

    /// Removes the events of a log from these sessions, before it is read from the start.
    pub fn clear(&mut self, file: i64, sessions: &[u32]) -> Result<()> {
        for &session in sessions {
            let facts = self.view(session)?.facts().iter();
            let keys: Vec<u64> = facts.filter(|f| f.file == file).map(|f| f.key).collect();
            for key in keys {
                self.take(session, key)?;
            }
        }
        Ok(())
    }
}

mod reconcile;

mod commit;

fn slot(app: App) -> usize {
    app.number() as usize - 1
}

fn event(day: u32, session: u32, seq: u32) -> Result<i64> {
    EventId { day, session, seq }.pack()
}

fn version(db: &Connection) -> Result<i64> {
    Ok(db
        .prepare_cached("PRAGMA data_version")?
        .query_row([], |r| r.get(0))?)
}

fn lower(times: &mut HashMap<u32, i64>, profile: u32, time: i64) {
    let known = times.entry(profile).or_insert(time);
    *known = time.min(*known);
}

fn session(row: &Row) -> Result<Session> {
    let app = row.get(1)?;
    Ok(Session {
        id: row.get(0)?,
        app: App::from_number(app).with_context(|| format!("Unknown app {app}"))?,
        thread: row.get(2)?,
        parent: row.get(3)?,
        first: row.get(4)?,
        last: row.get(5)?,
        next: row.get(6)?,
        outcome: row.get(7)?,
    })
}
