//! Queries over the event store. A page opens one `Snapshot`, says which events it wants with a
//! `Selection`, and gets sums or events. It never runs SQL and never writes.
//!
//! ```text
//! Snapshot::open -> select(Filter) -> Selection
//!   parts, spread_parts   sums of runs of events                totals, bars, sessions, prices
//!   session_sums          everything that one session ever used
//!   each_session          statistic columns of whole sessions   search, requests, live
//!   events, event, each_event, last, tail, each_fact        every field and the third-party IDs
//!   steps                 the fields of `events` that a live view needs, in less time
//!   newest_days           sessions for a list in the order of time
//!   numbers               events by key, for other databases, which keep keys and never numbers
//! ```
//!
//! **Computers.** `open` and `open_wide` read this computer alone. `open_for` reads the history of the
//! computers that a `Reach` selects, and an event has the same number whichever these are.
//!
//! **Snapshot.** One read transaction, so everything read through it belongs to one `revision`.
//! A file that does not exist reads as an empty store. Lookups of names, profiles and sessions are
//! remembered. All methods take `&self`, and a visitor may call any of them.
//!
//! **Selection.** An event is selected when any profile that it counts toward fits the filter.
//! Project, app and window come from the event itself, model and evidence from the responses.
//!
//! **Parts.** `parts` is the only place that decides between sums and segments. The caller gives
//! ascending `cuts`, whose first and last value are the range, and gets each selected event in
//! exactly one `Part`. No part reaches across a cut or a quarter hour, so its first event tells in
//! which bar it belongs. The rules of adding up:
//! - A total takes each part once. A split by model, effort or evidence takes it once for each
//!   different value among `Part::profiles`.
//! - The first token and the speed describe a whole turn. Leave them out of a split in which the
//!   part has more than one value. When the filter hides one of its profiles, they are gone.
//! - Sessions, models and minutes are sets. A session or minute can come in several parts.
//! - A response has one profile. When the sums cannot tell its price, ask `usages` for the part.
//!
//! **Long ranges.** `open_wide` opens a snapshot with helpers on the same revision, and `spread`
//! shares the days among them. Use both for reports that need every event of a long range, or with
//! `spread_parts` all of its sums.
//!
//! **Damage.** A segment or a row of sums that cannot be read is skipped, and `lost` counts its
//! events. Pages report that number. The writer repairs what another place still has, see `mend`.
mod books;
mod events;
mod hints;
mod origin;
pub(crate) use books::Books;
pub(crate) use origin::Labels;
mod parts;
mod reach;
mod scan;
mod select;

pub use events::{Events, One, Step, Steps};
pub use parts::{Adder, Kept, Part, Query};
pub use reach::{Computer, Moment, Reach, computers};
pub use scan::{Row, Segment, rows};
pub use select::{Filter, Selection, evidence};

use super::{
    App, DAY, Fact, Ids, Profile, Session,
    codec::Unpacker,
    dims::Dims,
    files::{self, File},
    ids::EventId,
    meta,
    segment::Scan,
};
use crate::{
    activity::adapters::Event,
    history::{
        facts::{Damaged, damage},
        read,
    },
};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

/// Snapshots of one wide query, and so its threads. Each installs a private projection, so more of them
/// would delay the start of a short query.
const THREADS: usize = 4;
/// Groups of days for each thread. Small ones, because recent days hold more than old ones.
const GROUPS: usize = 16;
/// How often `open_wide` tries to get them all on one revision.
const ATTEMPTS: usize = 3;
/// After this many single lookups it is faster to read every profile at once.
const LOOKUPS: usize = 64;
/// One more than the last day that an event ID can hold.
const DAYS: u32 = 1 << 16;

pub struct Snapshot {
    /// Which books of the history count. None for this computer alone.
    books: Option<Books>,
    db: Connection,
    /// A random number that every new store gets, 0 for a missing one.
    pub generation: i64,
    /// Rises with every commit that changes an event.
    pub revision: i64,
    names: RefCell<HashMap<u32, Arc<str>>>,
    profiles: RefCell<Known>,
    sessions: RefCell<HashMap<u32, Arc<Session>>>,
    dims: RefCell<Dims>,
    /// Buffers that no reader holds. A visitor that reads again takes others.
    buffers: RefCell<Vec<Buffers>>,
    /// Events in damaged rows, by the row number. A report can come across a row more than once.
    lost: RefCell<HashMap<i64, i64>>,
    helpers: RefCell<Vec<Snapshot>>,
}

#[derive(Default)]
struct Known {
    list: Vec<Option<Profile>>,
    lookups: usize,
    complete: bool,
}
impl Known {
    fn find(known: &RefCell<Self>, db: &Connection, id: u32) -> Result<Profile> {
        let get = || known.borrow().list.get(id as usize).copied().flatten();
        if let Some(profile) = get() {
            return Ok(profile);
        }
        if known.borrow().lookups < LOOKUPS {
            let known = &mut *known.borrow_mut();
            known.load(db, "WHERE id=?", [id])?;
            known.lookups += 1;
        } else {
            Self::all(known, db)?;
        }
        get().with_context(|| format!("Unknown profile {id}"))
    }

    fn all(known: &RefCell<Self>, db: &Connection) -> Result<()> {
        if !known.borrow().complete {
            let known = &mut *known.borrow_mut();
            known.load(db, "", [])?;
            known.complete = true;
        }
        Ok(())
    }

    fn load(&mut self, db: &Connection, rest: &str, values: impl rusqlite::Params) -> Result<()> {
        let mut statement = db.prepare_cached(&format!(
            "SELECT project,model,app,effort,requested,returned,observed,version,provider,
             fingerprint,window,id FROM profile {rest}"
        ))?;
        let mut rows = statement.query(values)?;
        while let Some(row) = rows.next()? {
            let id: u32 = row.get(11)?;
            let id = id as usize;
            if self.list.len() <= id {
                self.list.resize(id + 1, None);
            }
            self.list[id] = Some(super::dims::profile(row)?);
        }
        Ok(())
    }

    fn each(&self) -> impl Iterator<Item = (u32, &Profile)> {
        let list = self.list.iter().enumerate();
        list.filter_map(|(id, profile)| Some((id as u32, profile.as_ref()?)))
    }
}

struct Buffers {
    unpacker: Unpacker,
    scan: Scan,
}

impl Snapshot {
    /// A store that does not exist or is just being created has no events.
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with(path, None)
    }
    fn open_with(path: &Path, main: Option<&Self>) -> Result<Self> {
        let found = read::open(path, main.map(|main| &main.db))?;
        let missing = found.is_none();
        let db = match found {
            Some(db) => db,
            None => read::empty()?,
        };
        Self::from_connection(db, missing)
    }

    pub(crate) fn from_connection(db: Connection, missing: bool) -> Result<Self> {
        db.set_prepared_statement_cache_capacity(64);
        // The first read below fixes what the transaction sees.
        if db.is_autocommit() {
            db.execute_batch("BEGIN")?;
        }
        Ok(Self {
            books: None,
            revision: meta::int(&db, "revision")?.unwrap_or(0),
            generation: match missing {
                true => 0,
                false => meta::int(&db, "generation")?.context("The store has no generation")?,
            },
            db,
            names: RefCell::default(),
            profiles: RefCell::default(),
            sessions: RefCell::default(),
            dims: RefCell::default(),
            buffers: RefCell::default(),
            lost: RefCell::default(),
            helpers: RefCell::default(),
        })
    }

    /// Like `open`, with helpers for `spread`. Without them when the writer commits so often that no
    /// common revision can be had, and then one thread does the work.
    pub fn open_wide(path: &Path) -> Result<Self> {
        Self::wide(|main| Self::open_with(path, main))
    }
    /// `open` gets the snapshot that the new one helps.
    fn wide(open: impl Fn(Option<&Self>) -> Result<Self>) -> Result<Self> {
        for _ in 0..ATTEMPTS {
            let main = open(None)?;
            let helpers = (1..THREADS)
                .map(|_| open(Some(&main)))
                .collect::<Result<Vec<_>>>()?;
            let state = main.state();
            if helpers.iter().all(|helper| helper.state() == state) {
                main.helpers.replace(helpers);
                return Ok(main);
            }
        }
        open(None)
    }
    fn state(&self) -> [i64; 2] {
        [self.generation, self.revision]
    }

    /// Runs `work` on groups of days that together cover the range, on every helper at the same
    /// time, and returns the results in the order of the days. Without helpers there is one group.
    pub fn spread<T: Send>(
        &self,
        range: [i64; 2],
        work: impl Fn(&Self, Range<u32>) -> Result<T> + Sync,
    ) -> Result<Vec<T>> {
        let days = self.stored(days(range))?;
        let mut helpers = self.helpers.take();
        if helpers.is_empty() || days.len() < 2 {
            self.helpers.replace(helpers);
            return Ok(vec![work(self, days)?]);
        }
        let step = (days.len() / (GROUPS * THREADS)).max(1) as u32;
        let next = AtomicU32::new(days.start);
        let take = &|snapshot: &Self| -> Result<Vec<(u32, T)>> {
            let mut results = Vec::new();
            loop {
                let start = next.fetch_add(step, Ordering::Relaxed);
                if start >= days.end {
                    return Ok(results);
                }
                let end = days.end.min(start + step);
                results.push((start, work(snapshot, start..end)?));
            }
        };
        let mut results = std::thread::scope(|scope| {
            let threads: Vec<_> = (helpers.iter_mut())
                .map(|helper| scope.spawn(move || take(helper)))
                .collect();
            let mut all = take(self);
            for thread in threads {
                let part = match thread.join() {
                    Ok(part) => part,
                    Err(panic) => std::panic::resume_unwind(panic),
                };
                all = all.and_then(|mut all| {
                    all.extend(part?);
                    Ok(all)
                });
            }
            all
        })?;
        for helper in &helpers {
            self.lost.borrow_mut().extend(helper.lost.take());
        }
        self.helpers.replace(helpers);
        results.sort_by_key(|(day, _)| *day);
        Ok(results.into_iter().map(|(_, result)| result).collect())
    }

    /// The days of a range that lie between the first and the last one with events. Old days can have
    /// sums without segments.
    fn stored(&self, days: Range<u32>) -> Result<Range<u32>> {
        let edge = |order: &str| -> Result<Vec<u32>> {
            let mut found = Vec::new();
            for table in ["segment", "rollup"] {
                let id: Option<i64> = self
                    .db
                    .prepare_cached(&format!(
                        "SELECT id FROM {table} ORDER BY id {order} LIMIT 1"
                    ))?
                    .query_row([], |r| r.get(0))
                    .optional()?;
                found.extend(id.map(EventId::unpack).transpose()?.map(|id| id.day));
            }
            Ok(found)
        };
        let (first, last) = (edge("ASC")?, edge("DESC")?);
        let (Some(&first), Some(&last)) = (first.iter().min(), last.iter().max()) else {
            return Ok(days.start..days.start);
        };
        let start = days.start.max(first);
        Ok(start..days.end.min(last + 1).max(start))
    }

    /// Events that could not be read so far, because their segment or their sums are damaged.
    pub fn lost(&self) -> i64 {
        self.lost.borrow().values().sum()
    }
    /// The same by the identifier of the computer.
    pub(crate) fn lost_by_book(&self) -> Result<BTreeMap<String, i64>> {
        let mut found = BTreeMap::new();
        let alone: Option<[u8; 16]> = (!self.has_books())
            .then(|| {
                let sql = "SELECT uid FROM main.book WHERE id=1";
                self.db.query_row(sql, [], |r| r.get(0))
            })
            .transpose()?;
        for (&id, events) in self.lost.borrow().iter() {
            let book = match alone {
                Some(book) => Some(book),
                None => self.event_book(id)?,
            };
            if let Some(book) = book {
                let computer = format!("{:032x}", u128::from_be_bytes(book));
                *found.entry(computer).or_default() += events;
            }
        }
        Ok(found)
    }
    fn lose(&self, id: i64, events: i64) {
        if let Ok(id) = EventId::unpack(id) {
            damage::note(&self.db, Damaged::Session(id.session));
        }
        self.lost.borrow_mut().insert(id, events);
    }

    pub fn name(&self, id: u32) -> Result<Arc<str>> {
        if let Some(text) = self.names.borrow().get(&id) {
            return Ok(text.clone());
        }
        let text: Arc<str> = self
            .db
            .prepare_cached("SELECT text FROM name WHERE id=?")?
            .query_row([id], |r| Ok(r.get_ref(0)?.as_str()?.into()))
            .optional()?
            .with_context(|| format!("Unknown name {id}"))?;
        self.names.borrow_mut().insert(id, text.clone());
        Ok(text)
    }

    pub fn number(&self, text: &str) -> Result<Option<u32>> {
        Ok(self
            .db
            .prepare_cached("SELECT id FROM name WHERE text=?")?
            .query_row([text], |r| r.get(0))
            .optional()?)
    }

    /// Calls `visit` with every name, also those that no event uses any more.
    pub fn each_name(&self, mut visit: impl FnMut(u32, &str)) -> Result<()> {
        let mut statement = self.db.prepare_cached("SELECT id,text FROM name")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            visit(row.get(0)?, row.get_ref(1)?.as_str()?);
        }
        Ok(())
    }

    pub fn profile(&self, id: u32) -> Result<Profile> {
        Known::find(&self.profiles, &self.db, id)
    }

    /// Calls `visit` with every profile, ascending.
    pub fn each_profile(&self, mut visit: impl FnMut(u32, &Profile)) -> Result<()> {
        Known::all(&self.profiles, &self.db)?;
        for (id, profile) in self.profiles.borrow().each() {
            visit(id, profile);
        }
        Ok(())
    }

    /// The earliest event that carries each profile itself, for profiles that have one.
    pub fn each_first(&self, mut visit: impl FnMut(u32, i64) -> Result<()>) -> Result<()> {
        let mut statement = self
            .db
            .prepare_cached("SELECT id,first FROM profile WHERE first IS NOT NULL")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            visit(row.get(0)?, row.get(1)?)?;
        }
        Ok(())
    }

    pub fn session(&self, id: u32) -> Result<Arc<Session>> {
        if let Some(session) = self.sessions.borrow().get(&id) {
            return Ok(session.clone());
        }
        let session = self
            .db
            .prepare_cached(
                "SELECT app,thread,parent,first,last,next,outcome FROM session WHERE id=?",
            )?
            .query_row([id], |r| {
                Ok((
                    r.get(0)?,
                    Session {
                        id,
                        app: App::Codex,
                        thread: r.get(1)?,
                        parent: r.get(2)?,
                        first: r.get(3)?,
                        last: r.get(4)?,
                        next: r.get(5)?,
                        outcome: r.get(6)?,
                    },
                ))
            })
            .optional()?;
        let (app, session) = session.with_context(|| format!("Unknown session {id}"))?;
        let app = App::from_number(app).with_context(|| format!("Unknown app {app}"))?;
        let session = Arc::new(Session { app, ..session });
        self.sessions.borrow_mut().insert(id, session.clone());
        Ok(session)
    }

    pub(crate) fn stored_title(&self, app: App, thread: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .prepare_cached("SELECT title FROM session WHERE app=? AND thread=? AND title<>''")?
            .query_row(rusqlite::params![app.number(), thread], |r| r.get(0))
            .optional()?)
    }

    /// The title and the branch that the history keeps of a session. Empty where it has none.
    pub(crate) fn names_of(&self, session: u32) -> Result<(String, String)> {
        let sql = "SELECT ifnull(title,''),ifnull(branch,'') FROM session WHERE id=?";
        let mut query = self.db.prepare_cached(sql)?;
        Ok(query.query_row([session], |r| Ok((r.get(0)?, r.get(1)?)))?)
    }

    pub fn find(&self, app: App, thread: &str) -> Result<Option<u32>> {
        Ok(self
            .db
            .prepare_cached("SELECT id FROM session WHERE app=? AND thread=?")?
            .query_row(params![app.number(), thread], |r| r.get(0))
            .optional()?)
    }

    /// The sessions that name this one as their parent, one level down. The logs can form a circle.
    pub fn children(&self, session: u32) -> Result<Vec<u32>> {
        self.dims.borrow().children(&self.db, session)
    }

    /// The session with its subagents, theirs and so on, see `family`.
    pub fn family(&self, session: u32, counted: &mut HashSet<u32>) -> Result<Vec<u32>> {
        family(session, counted, |session| self.children(session))
    }

    /// Every session that has a parent. For long ranges, instead of reading each session.
    pub fn subagents(&self) -> Result<HashSet<u32>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT id FROM session WHERE parent>0")?;
        let rows = statement.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn last_event(&self, app: App) -> Result<Option<i64>> {
        Ok(self
            .db
            .prepare_cached("SELECT max(last) FROM session WHERE app=? AND next>0")?
            .query_row([app.number()], |r| r.get(0))?)
    }

    /// Where a source log is now, and how far it was read.
    pub fn file(&self, id: i64) -> Result<Option<File>> {
        files::get(&self.db, id)
    }
    /// The days of a range that ever changed on the computer at a place, with the revision of their
    /// last change.
    pub fn revisions(&self, place: usize, days: Range<u32>) -> Result<Vec<(u32, i64)>> {
        if let Some(books) = &self.books {
            return books.revisions(&self.db, place, days);
        }
        Ok(self
            .db
            .prepare_cached("SELECT day,revision FROM day WHERE day>=? AND day<? ORDER BY day")?
            .query_map([days.start, days.end], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn meta_text(&self, key: &str) -> Result<Option<String>> {
        meta::text(&self.db, key)
    }

    /// An event as the adapter parsed it, see `Dims::event`.
    pub fn restore(&self, session: &Session, fact: &Fact, ids: &Ids) -> Result<Event> {
        self.dims.borrow_mut().event(&self.db, session, fact, ids)
    }

    fn buffered<T>(&self, work: impl FnOnce(&mut Buffers) -> Result<T>) -> Result<T> {
        let free = self.buffers.borrow_mut().pop();
        let mut buffers = match free {
            Some(buffers) => buffers,
            None => Buffers {
                unpacker: Unpacker::new()?,
                scan: Scan::default(),
            },
        };
        let result = work(&mut buffers);
        self.buffers.borrow_mut().push(buffers);
        result
    }
}

/// The UTC days that a range of time touches. Times that no event can have are cut off.
pub fn days([start, end]: [i64; 2]) -> Range<u32> {
    let day = |time: i64| (time.max(0) / DAY).min(i64::from(DAYS)) as u32;
    let first = day(start);
    let next = if end > start { day(end - 1) + 1 } else { first };
    first..next.clamp(first, DAYS)
}

/// The lowest row number of a session on a day. The one of session 0 is the lowest of the day.
fn key(day: u32, session: u32) -> Result<i64> {
    // The end of the last day is above every ID, and has none itself.
    if day >= DAYS {
        return Ok(i64::MAX);
    }
    EventId {
        day,
        session,
        seq: 0,
    }
    .pack()
}

/// The rows of one session on one day, as a range of numbers with its last one included.
fn keys(day: u32, session: u32) -> Result<[i64; 2]> {
    let first = key(day, session)?;
    Ok([first, first + EventId::LAST])
}

/// Subagents of subagents, and so on. No client starts them so deep.
const LEVELS: usize = 16;

/// `session` and every session below it, at most `LEVELS` levels in all. A session that `counted`
/// holds is left out below, and every one found joins it, because the logs can form a circle.
fn family(
    session: u32,
    counted: &mut HashSet<u32>,
    mut children: impl FnMut(u32) -> Result<Vec<u32>>,
) -> Result<Vec<u32>> {
    counted.insert(session);
    let mut all = vec![session];
    let mut level = vec![session];
    for _ in 1..LEVELS {
        let mut next = Vec::new();
        for session in level {
            next.extend(children(session)?);
        }
        next.retain(|&child| counted.insert(child));
        if next.is_empty() {
            break;
        }
        all.extend(&next);
        level = next;
    }
    Ok(all)
}
