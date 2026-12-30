//! One session in memory: every event, its IDs and where its segments start. Attribution needs the
//! whole session, and only a change to an event makes its segment and its day dirty.
use super::{
    Anchor, CALL, Fact, Ids, Kind, LINKED, RESPONSE, SEGMENT, Session, TURN,
    ids::{self, EventId},
};
use anyhow::Result;
use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap},
    hash::{BuildHasherDefault, Hasher},
    ops::Range,
};

/// The keys are hashes already.
#[derive(Default)]
struct KeyHasher(u64);
impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(self.0 ^ u64::from(byte));
        }
    }
    fn write_u64(&mut self, key: u64) {
        // A key has 56 bits, but the table looks at the highest ones.
        self.0 = key.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

pub struct View {
    /// The history journal follows source mutations only. Attribution changes are derived.
    pub(crate) changes: Option<BTreeSet<(u32, u32, u64)>>,
    pub session: Session,
    pub ids: Ids,
    /// Sorted by (time, seq) while `sorted` is true.
    facts: Vec<Fact>,
    sorted: bool,
    /// Where each key is in `facts`.
    places: HashMap<u64, usize, BuildHasherDefault<KeyHasher>>,
    /// Day and first arrival number of every segment. An event is in the last segment of its day
    /// that starts at or before its own number.
    segments: BTreeSet<(u32, u32)>,
    /// Segments that differ from the store, and the days they or their events belong to.
    dirty: BTreeSet<(u32, u32)>,
    days: BTreeSet<u32>,
    /// Days whose sums stay as they are.
    kept: BTreeSet<u32>,
    /// The row of the session is written even when no day has changed.
    whole: bool,
    /// Times that the session covers beside those of its events, on days that have only sums. A
    /// later batch takes both from the events alone, which whoever distils days has to change.
    span: Option<(i64, i64)>,
    /// The last parent that an event named, so that each is looked at once.
    pub parent: String,
}

impl View {
    /// `facts` are in any order, `segments` are the starts that they were stored under.
    pub fn new(
        session: Session,
        ids: Ids,
        facts: Vec<Fact>,
        segments: BTreeSet<(u32, u32)>,
    ) -> Self {
        let mut view = Self {
            changes: None,
            session,
            ids,
            facts,
            sorted: false,
            places: HashMap::default(),
            segments,
            dirty: BTreeSet::new(),
            days: BTreeSet::new(),
            kept: BTreeSet::new(),
            whole: false,
            span: None,
            parent: String::new(),
        };
        view.sort();
        view
    }

    pub fn facts(&self) -> &[Fact] {
        &self.facts
    }
    /// Everything at once, for `link::attribute`. The order and the keys must stay.
    pub fn facts_mut(&mut self) -> &mut [Fact] {
        &mut self.facts
    }
    pub fn get(&self, key: u64) -> Option<&Fact> {
        self.places.get(&key).map(|&place| &self.facts[place])
    }
    pub fn is_dirty(&self) -> bool {
        self.whole || !self.days.is_empty()
    }
    pub fn keeps(&self, day: u32) -> bool {
        self.kept.contains(&day)
    }
    pub fn span(&self) -> Option<(i64, i64)> {
        self.span
    }

    /// The next commit writes every segment, the row of the session and the sums of `days` again,
    /// where a day without events loses them. The days in `kept` keep the sums that they have.
    pub fn touch_all(
        &mut self,
        days: impl IntoIterator<Item = u32>,
        kept: BTreeSet<u32>,
        span: Option<(i64, i64)>,
    ) {
        self.span = span;
        self.dirty.clone_from(&self.segments);
        self.days.extend(days);
        self.kept = kept;
        self.whole = true;
    }

    pub fn insert(&mut self, mut fact: Fact) -> Result<()> {
        let day = ids::day(fact.time)?;
        fact.seq = self.session.next;
        fact.anchor = Anchor { day, seq: fact.seq };
        // Fails when the session has used up its numbers.
        EventId {
            day,
            session: self.session.id,
            seq: fact.seq,
        }
        .pack()?;
        self.session.next += 1;
        self.sorted &= self
            .facts
            .last()
            .is_none_or(|last| (last.time, last.seq) < (fact.time, fact.seq));
        self.places.insert(fact.key, self.facts.len());
        self.facts.push(fact);
        self.touch(self.facts.len() - 1);
        Ok(())
    }

    /// Puts new content under a stored key. The arrival number stays unless the day changes.
    pub fn replace(&mut self, mut fact: Fact) -> Result<()> {
        let Some(&place) = self.places.get(&fact.key) else {
            return self.insert(fact);
        };
        let old = &self.facts[place];
        if ids::day(old.time)? != ids::day(fact.time)? {
            self.remove(fact.key);
            return self.insert(fact);
        }
        fact.seq = old.seq;
        self.sorted &= old.time == fact.time;
        self.facts[place] = fact;
        self.touch(place);
        Ok(())
    }

    pub fn remove(&mut self, key: u64) -> Option<Fact> {
        let place = self.places.remove(&key)?;
        self.touch(place);
        let fact = self.facts.swap_remove(place);
        if let Some(moved) = self.facts.get(place) {
            self.places.insert(moved.key, place);
            self.sorted = false;
        }
        Some(fact)
    }

    /// Changes an event in place. Its key, time and arrival number must stay.
    pub fn edit(&mut self, key: u64, change: impl FnOnce(&mut Fact)) {
        if let Some(&place) = self.places.get(&key) {
            change(&mut self.facts[place]);
            self.touch(place);
        }
    }

    /// The event at this position differs from the store.
    pub fn touch(&mut self, place: usize) {
        let fact = &self.facts[place];
        // Checked when the event was added.
        let day = ids::day(fact.time).unwrap_or_default();
        if let Some(changes) = self.changes.as_mut() {
            changes.insert((day, fact.seq, fact.key));
        }
        self.days.insert(day);
        // The first event of a day has no segment yet. `cut` starts one.
        if let Some(segment) = self.segment(day, fact.seq) {
            self.dirty.insert(segment);
        }
    }

    pub(crate) fn segment(&self, day: u32, seq: u32) -> Option<(u32, u32)> {
        self.segments
            .range((day, 0)..=(day, seq))
            .next_back()
            .copied()
    }

    pub fn sort(&mut self) {
        if !self.sorted {
            self.facts.sort_by_key(|fact| (fact.time, fact.seq));
            self.places.clear();
            let places = self.facts.iter().enumerate();
            self.places
                .extend(places.map(|(place, fact)| (fact.key, place)));
            self.sorted = true;
        }
    }

    /// The days that differ from the store. Call `sort` before the functions that take a day.
    pub fn days(&self) -> impl Iterator<Item = u32> {
        self.days.iter().copied()
    }

    pub fn day(&self, day: u32) -> &[Fact] {
        &self.facts[self.range(day)]
    }
    fn range(&self, day: u32) -> Range<usize> {
        let before = |limit: u32| {
            self.facts
                .partition_point(|fact| ids::day(fact.time).is_ok_and(|day| day < limit))
        };
        before(day)..before(day + 1)
    }

    /// Starts new segments by arrival number once the last one of a day is too long, and returns
    /// the starts of all segments of the day that have to be written. Those without events have to
    /// be deleted.
    pub fn cut(&mut self, day: u32) -> Vec<u32> {
        let last = self.segments.range((day, 0)..=(day, u32::MAX)).next_back();
        let last = last.map(|&(_, start)| start);
        let mut tail: Vec<u32> = self
            .day(day)
            .iter()
            .map(|fact| fact.seq)
            .filter(|&seq| last.is_none_or(|start| seq >= start))
            .collect();
        if last.is_none() || tail.len() > SEGMENT {
            tail.sort_unstable();
            for start in tail
                .iter()
                .step_by(SEGMENT)
                .skip(usize::from(last.is_some()))
            {
                self.segments.insert((day, *start));
                self.dirty.insert((day, *start));
            }
        }
        let starts = self.dirty.range((day, 0)..=(day, u32::MAX));
        starts.map(|&(_, start)| start).collect()
    }

    /// The events of one segment, in order. They are only copied when a later segment has events
    /// in between.
    pub fn members(&self, day: u32, start: u32) -> Cow<'_, [Fact]> {
        let end = self
            .segments
            .range((day, start + 1)..=(day, u32::MAX))
            .next()
            .map_or(u32::MAX, |&(_, next)| next);
        let facts = self.day(day);
        let inside = |fact: &Fact| (start..end).contains(&fact.seq);
        let (Some(first), Some(last)) = (
            facts.iter().position(inside),
            facts.iter().rposition(inside),
        ) else {
            return Cow::Borrowed(&[]);
        };
        let span = &facts[first..=last];
        if span.iter().all(inside) {
            Cow::Borrowed(span)
        } else {
            Cow::Owned(span.iter().filter(|fact| inside(fact)).cloned().collect())
        }
    }

    pub fn drop_segment(&mut self, day: u32, start: u32) {
        self.segments.remove(&(day, start));
    }

    pub fn clean(&mut self) {
        if let Some(changes) = self.changes.as_mut() {
            changes.clear();
        }
        self.dirty.clear();
        self.days.clear();
        self.kept.clear();
        self.whole = false;
        self.span = None;
    }

    /// The only call with this ID in the turn, for a result that names no response.
    pub fn single_call(&self, turn: u32, call: u32) -> Option<&Fact> {
        let mut calls = self
            .facts
            .iter()
            .filter(|fact| fact.kind.is_tool() && fact.refs[CALL] == call)
            .filter(|fact| fact.refs[TURN] == turn);
        calls.next().filter(|_| calls.next().is_none())
    }

    /// Results of a call that have no response yet.
    pub fn open_results(&self, turn: u32, call: u32) -> Vec<u64> {
        self.facts
            .iter()
            .filter(|fact| matches!(fact.kind, Kind::ToolResult | Kind::Attachment))
            .filter(|fact| fact.refs[CALL] == call && fact.refs[TURN] == turn)
            .filter(|fact| fact.refs[RESPONSE] == 0 && fact.refs[LINKED] == 0)
            .map(|fact| fact.key)
            .collect()
    }

    /// Whether no other usage of the same log comes before this one.
    pub fn first_usage(&self, usage: &Fact) -> bool {
        !self
            .facts
            .iter()
            .any(|fact| fact.kind == Kind::Usage && fact.file == usage.file && fact.pos < usage.pos)
    }
}
