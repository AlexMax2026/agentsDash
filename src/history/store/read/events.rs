//! Events with every field and their third-party IDs.
use super::{Buffers, Segment, Selection, Snapshot, days, key, keys};
use crate::{
    activity::adapters::{Author, Event, Usage},
    history::store::{
        Fact, Ids, Kind, Session, identity,
        ids::{self, EventId},
        segment::{self, Want},
    },
};
use anyhow::{Result, ensure};
use rusqlite::{OptionalExtension, Row};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

/// Events of one session, sorted by time and arrival.
pub struct Events {
    pub session: Arc<Session>,
    pub ids: Ids,
    pub facts: Vec<Fact>,
}
impl Events {
    fn new(session: Arc<Session>) -> Self {
        Self {
            session,
            ids: Ids::new(),
            facts: Vec::new(),
        }
    }
    /// The number that names one of these events in replies. It changes when the event moves to
    /// another day or session, so nothing may keep it.
    pub fn id(&self, fact: &Fact) -> Result<i64> {
        id(self.session.id, fact)
    }
    /// The text of one reference, for example `fact.refs[TURN]`.
    pub fn text(&self, reference: u32) -> &str {
        self.ids.get(reference)
    }
    /// One of these events as the adapter parsed it.
    pub fn restore(&self, snapshot: &Snapshot, fact: &Fact) -> Result<Event> {
        snapshot.restore(&self.session, fact, &self.ids)
    }
}

/// A single event and what its numbers refer to.
pub struct One {
    pub session: Arc<Session>,
    pub ids: Ids,
    pub fact: Fact,
}
impl One {
    pub fn id(&self) -> Result<i64> {
        id(self.session.id, &self.fact)
    }
    pub fn text(&self, reference: u32) -> &str {
        self.ids.get(reference)
    }
    pub fn restore(&self, snapshot: &Snapshot) -> Result<Event> {
        snapshot.restore(&self.session, &self.fact, &self.ids)
    }
}

/// What a live view needs of an event. Reading only this takes a third of the time.
pub struct Step {
    pub time: i64,
    pub seq: u32,
    pub kind: Kind,
    pub label: u32,
    /// The profile of the event itself.
    pub own: u32,
    pub file: i64,
    pub pos: i64,
    pub author: Option<Author>,
    /// Its call among `Steps::calls`.
    pub call: u32,
    pub usage: Option<Box<Usage>>,
}

/// Events of one session like `Events`, sorted by time and arrival.
pub struct Steps {
    pub session: Arc<Session>,
    pub calls: Ids,
    pub steps: Vec<Step>,
}

fn id(session: u32, fact: &Fact) -> Result<i64> {
    EventId {
        day: ids::day(fact.time)?,
        session,
        seq: fact.seq,
    }
    .pack()
}

const PACKED: &str = "id,n,core,refs";

impl Snapshot {
    pub fn events(&self, session: u32, range: [i64; 2]) -> Result<Events> {
        let mut events = Events::new(self.session(session)?);
        let mut statement = self.db.prepare_cached(&format!(
            "SELECT {PACKED} FROM segment WHERE id BETWEEN ? AND ? AND t1>=? AND t0<?"
        ))?;
        for day in self.days_of(session, range)? {
            let [first, last] = keys(day, session)?;
            let mut rows = statement.query([first, last, range[0], range[1]])?;
            while let Some(row) = rows.next()? {
                self.decode(row, &mut events)?;
            }
        }
        events
            .facts
            .retain(|fact| (range[0]..range[1]).contains(&fact.time));
        events.facts.sort_by_key(|fact| (fact.time, fact.seq));
        Ok(events)
    }

    pub fn steps(&self, session: u32, range: [i64; 2]) -> Result<Steps> {
        let mut found = Steps {
            session: self.session(session)?,
            calls: Ids::new(),
            steps: Vec::new(),
        };
        let mut statement = self.db.prepare_cached(&format!(
            "SELECT {PACKED} FROM segment WHERE id BETWEEN ? AND ? AND t1>=? AND t0<?"
        ))?;
        for day in self.days_of(session, range)? {
            let [first, last] = keys(day, session)?;
            let mut rows = statement.query([first, last, range[0], range[1]])?;
            while let Some(row) = rows.next()? {
                let id = EventId::unpack(row.get(0)?)?;
                let (core, refs) = (row.get_ref(2)?.as_blob()?, row.get_ref(3)?.as_blob()?);
                if self.add_steps(id, core, refs, &mut found).is_err() {
                    self.lose(row.get(0)?, row.get(1)?);
                }
            }
        }
        (found.steps).retain(|step| (range[0]..range[1]).contains(&step.time));
        found.steps.sort_by_key(|step| (step.time, step.seq));
        Ok(found)
    }
    fn add_steps(&self, id: EventId, core: &[u8], refs: &[u8], found: &mut Steps) -> Result<()> {
        let want = Want {
            own: true,
            label: true,
            author: true,
            file: true,
            pos: true,
            ..Want::default()
        };
        self.buffered(|Buffers { unpacker, scan }| {
            scan.read(unpacker, id, core, want)?;
            let calls = segment::calls(unpacker, id, refs, scan.len(), &mut found.calls)?;
            let start = found.steps.len();
            found.steps.extend((0..scan.len()).map(|row| Step {
                time: scan.time[row],
                seq: scan.seq[row],
                kind: scan.kind[row],
                label: scan.label[row],
                own: scan.own[row],
                file: scan.file[row],
                pos: scan.pos[row],
                author: None,
                call: calls[row],
                usage: None,
            }));
            let steps = &mut found.steps[start..];
            for (row, usage) in scan.usage.drain(..) {
                steps[row as usize].usage = Some(Box::new(usage));
            }
            for &(row, author) in &scan.author {
                steps[row as usize].author = Some(author);
            }
            Ok(())
        })
    }

    /// One event by its number. None when it does not exist, has moved or cannot be read.
    pub fn event(&self, id: i64) -> Result<Option<One>> {
        let mut found = None;
        self.each_event(&[id], |events, fact| {
            found = Some((events.session.clone(), fact.clone(), events.ids.clone()));
            Ok(())
        })?;
        Ok(found.map(|(session, fact, ids)| One { session, ids, fact }))
    }

    /// Calls `visit` with each of these events that exists, in the order of the numbers. Numbers in
    /// ascending order read each segment once.
    pub fn each_event(
        &self,
        ids: &[i64],
        mut visit: impl FnMut(&Events, &Fact) -> Result<()>,
    ) -> Result<()> {
        // An event is in the last segment that begins at its number or before it.
        let mut place = self
            .db
            .prepare_cached("SELECT id FROM segment WHERE id<=? ORDER BY id DESC LIMIT 1")?;
        let mut read = self
            .db
            .prepare_cached(&format!("SELECT {PACKED} FROM segment WHERE id=?"))?;
        let mut open: Option<(i64, Events)> = None;
        for &number in ids {
            let Ok(id) = EventId::unpack(number) else {
                continue;
            };
            let segment: Option<i64> = place.query_row([number], |r| r.get(0)).optional()?;
            let Some(segment) = segment else { continue };
            let first = EventId::unpack(segment)?;
            if (first.day, first.session) != (id.day, id.session) {
                continue;
            }
            if open.as_ref().is_none_or(|(known, _)| *known != segment) {
                let mut events = Events::new(self.session(id.session)?);
                let mut rows = read.query([segment])?;
                if let Some(row) = rows.next()? {
                    self.decode(row, &mut events)?;
                }
                open = Some((segment, events));
            }
            if let Some((_, events)) = &open
                && let Some(fact) = events.facts.iter().find(|fact| fact.seq == id.seq)
            {
                visit(events, fact)?;
            }
        }
        Ok(())
    }

    /// The numbers that events have now, by key. An event that is gone or cannot be read is left out.
    /// Each key comes with the time in which the event was last known to be, which is searched
    /// first, because the event can have moved to another day since.
    /// Only for a snapshot of this computer alone.
    pub fn numbers(&self, wanted: &[(u64, [i64; 2])]) -> Result<HashMap<u64, i64>> {
        ensure!(self.books.is_none(), "Look for events in local history");
        let wanted: BTreeMap<u64, [i64; 2]> = wanted.iter().copied().collect();
        let keys: Vec<u64> = wanted.keys().copied().collect();
        let mut sessions = BTreeMap::<u32, BTreeMap<u64, [i64; 2]>>::new();
        let mut owners = identity::find(&self.db, &keys)?;
        let added = crate::history::write::read_runs(&self.db)?;
        for (key, owner) in keys.iter().zip(&mut owners) {
            if let Some(latest) = added.get(key) {
                *owner = *latest;
            }
        }
        for ((key, range), session) in wanted.into_iter().zip(owners) {
            if let Some(session) = session {
                sessions.entry(session).or_default().insert(key, range);
            }
        }
        let mut read = self
            .db
            .prepare_cached(&format!("SELECT {PACKED} FROM segment WHERE id=?"))?;
        let mut found = HashMap::new();
        for (session, mut missing) in sessions {
            let segments = self.outline(session)?;
            for near in [true, false] {
                for &(segment, first, last) in &segments {
                    let expected = (missing.values()).any(|r| r[0] <= last && first < r[1]);
                    if missing.is_empty() || expected != near {
                        continue;
                    }
                    let mut events = Events::new(self.session(session)?);
                    let mut rows = read.query([segment])?;
                    if let Some(row) = rows.next()? {
                        self.decode(row, &mut events)?;
                    }
                    for fact in &events.facts {
                        if missing.remove(&fact.key).is_some() {
                            found.insert(fact.key, events.id(fact)?);
                        }
                    }
                }
            }
        }
        Ok(found)
    }

    fn outline(&self, session: u32) -> Result<Vec<(i64, i64, i64)>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT id,t0,t1 FROM segment WHERE id BETWEEN ? AND ?")?;
        let mut segments = Vec::new();
        for day in self.days_of(session, [i64::MIN, i64::MAX])? {
            let mut rows = statement.query(keys(day, session)?)?;
            while let Some(row) = rows.next()? {
                segments.push((row.get(0)?, row.get(1)?, row.get(2)?));
            }
        }
        Ok(segments)
    }

    pub fn last(
        &self,
        session: u32,
        range: [i64; 2],
        selection: &Selection,
    ) -> Result<Option<One>> {
        let days = self.days_of(session, range)?;
        for day in days.rev() {
            let mut best: Option<(i64, u32)> = None;
            // A late event joins the last segment of its day, so no segment has all the latest ones.
            self.each_scan(keys(day, session)?, range, Want::default(), |_, scan| {
                for (at, &time) in scan.time.iter().enumerate().rev() {
                    let place = (time, scan.seq[at]);
                    if best.is_some_and(|best| time < best.0) {
                        break;
                    }
                    let list = scan.profiles(scan.linked[at]);
                    if (range[0]..range[1]).contains(&time)
                        && list.iter().any(|&profile| selection.has(profile))
                    {
                        best = best.max(Some(place));
                        break;
                    }
                }
                Ok(())
            })?;
            if let Some((_, seq)) = best {
                return self.event(EventId { day, session, seq }.pack()?);
            }
        }
        Ok(None)
    }

    /// Calls `visit` with every event that is in one of the ranges, over all sessions, by day and
    /// session. The gateway finds the responses to its requests this way: `fact.usage` for the
    /// tokens, `RESPONSE`, `REQUEST` and `LINKED` for the IDs. The ranges ascend without overlap.
    /// Each segment is read once, however many of them it touches. Meant for a day at most.
    pub fn each_fact(
        &self,
        ranges: &[[i64; 2]],
        mut visit: impl FnMut(&Events, &Fact) -> Result<()>,
    ) -> Result<()> {
        let (Some(first), Some(last)) = (ranges.first(), ranges.last()) else {
            return Ok(());
        };
        let whole = [first[0], last[1]];
        let next = |time: i64| ranges.get(ranges.partition_point(|range| range[1] <= time));
        let mut places = self.db.prepare_cached(
            "SELECT id,t0,t1 FROM segment WHERE id>=? AND id<? AND t1>=? AND t0<?",
        )?;
        let mut read = self
            .db
            .prepare_cached(&format!("SELECT {PACKED} FROM segment WHERE id=?"))?;
        let days = days(whole);
        let [first, last] = [key(days.start, 0)?, key(days.end, 0)?];
        let mut rows = places.query([first, last, whole[0], whole[1]])?;
        while let Some(row) = rows.next()? {
            let (segment, start, end): (i64, i64, i64) = (row.get(0)?, row.get(1)?, row.get(2)?);
            if next(start).is_none_or(|range| range[0] > end) {
                continue;
            }
            let mut events = Events::new(self.session(EventId::unpack(segment)?.session)?);
            let mut rows = read.query([segment])?;
            if let Some(row) = rows.next()? {
                self.decode(row, &mut events)?;
            }
            for fact in &events.facts {
                if next(fact.time).is_some_and(|range| range[0] <= fact.time) {
                    visit(&events, fact)?;
                }
            }
        }
        Ok(())
    }

    /// Calls `visit` with the usage of every response in a part that `parts` returned. For prices
    /// that depend on more than the sums.
    pub fn usages(&self, part: &super::Part, mut visit: impl FnMut(&Usage)) -> Result<()> {
        if let Some(responses) = part.responses {
            responses.iter().for_each(visit);
            return Ok(());
        }
        if part.sums.responses == 0 {
            return Ok(());
        }
        // Stored sums hold every event of the quarter hour with these profiles.
        let range = [part.first(), part.last().saturating_add(1)];
        self.each_scan_of(part.session, range, Want::default(), |_, scan| {
            for (row, usage) in &scan.usage {
                let row = *row as usize;
                if (range[0]..range[1]).contains(&scan.time[row])
                    && scan.profiles(scan.linked[row]) == part.profiles
                {
                    visit(usage);
                }
            }
            Ok(())
        })
    }

    /// Calls `visit` with the time, the profile and the usage of every response of a session in a
    /// range of time. For the usage of whole sessions between two exact times.
    pub fn responses(
        &self,
        session: u32,
        range: [i64; 2],
        mut visit: impl FnMut(i64, u32, &Usage) -> Result<()>,
    ) -> Result<()> {
        self.each_scan_of(session, range, Want::default(), |_, scan| {
            for (row, usage) in &scan.usage {
                let row = *row as usize;
                if (range[0]..range[1]).contains(&scan.time[row]) {
                    // A response has one profile.
                    visit(scan.time[row], scan.profiles(scan.linked[row])[0], usage)?;
                }
            }
            Ok(())
        })
    }

    fn decode(&self, row: &Row, events: &mut Events) -> Result<()> {
        let id = EventId::unpack(row.get(0)?)?;
        let (core, refs) = (row.get_ref(2)?.as_blob()?, row.get_ref(3)?.as_blob()?);
        if self.unpack_into(id, core, refs, events).is_err() {
            self.lose(row.get(0)?, row.get(1)?);
        }
        Ok(())
    }
    fn unpack_into(
        &self,
        id: EventId,
        core: &[u8],
        refs: &[u8],
        events: &mut Events,
    ) -> Result<()> {
        let Events {
            session,
            ids,
            facts,
        } = events;
        self.buffered(|Buffers { unpacker, .. }| {
            segment::decode(unpacker, session, id, core, refs, ids, facts)
        })
    }

    /// Every field of the events in a segment that `each_session` read with its packed columns, in
    /// the order of its scan. None when the packed columns are damaged.
    pub fn unpack(&self, segment: &Segment) -> Result<Option<Events>> {
        let mut events = Events::new(self.session(segment.id.session)?);
        let unpacked = self.unpack_into(segment.id, &segment.core, &segment.refs, &mut events);
        Ok(unpacked.is_ok().then_some(events))
    }
    /// Replaces `out` with every ID of such a segment, one per line. Damaged columns have none, and
    /// their events count as lost.
    pub fn texts(&self, segment: &Segment, out: &mut String) -> Result<()> {
        self.buffered(|Buffers { unpacker, .. }| {
            if segment::texts(unpacker, segment.id, &segment.refs, out).is_err() {
                out.clear();
                self.lose(segment.id.pack()?, segment.scan.len() as i64);
            }
            Ok(())
        })
    }
}
