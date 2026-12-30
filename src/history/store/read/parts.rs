//! Sums of runs of events, from the stored sums or from segments.
use super::{Row, Selection, Snapshot, days, key, keys, rows};
use crate::{
    activity::adapters::Usage,
    history::store::{
        DAY, SLOT,
        ids::EventId,
        rollup::{self, Counted, Sums},
        segment::{Scan, Want},
    },
};
use anyhow::Result;

/// Longer ranges are read from the stored sums.
const SHORT: i64 = 3 * DAY;

#[derive(Clone, Copy)]
pub struct Query<'a> {
    /// Ascending times. The first and the last are the range.
    pub cuts: &'a [i64],
    pub selection: &'a Selection,
    /// Read the stored sums however short the range is. History and Overview do, because one of
    /// their pages shows ranges of every length and the numbers must not depend on the length.
    pub sums: bool,
}

/// What some selected events of one session add up to. They lie in one quarter hour, between two
/// neighboring cuts, and count toward the same profiles.
#[derive(Clone, Copy, Debug)]
pub struct Part<'a> {
    pub session: u32,
    /// The start of the quarter hour. `Sums::minutes` and `Sums::offset` count from here.
    pub slot: i64,
    /// The selected ones of the profiles that the events count toward, ascending, never empty.
    pub profiles: &'a [u32],
    pub sums: &'a Sums,
    /// The usage of its responses when it was made from single events, for `Snapshot::usages`. The
    /// stored sums of a quarter hour have none.
    pub responses: Option<&'a [Usage]>,
}
impl Part<'_> {
    /// The time of the first and of the last event.
    pub fn first(&self) -> i64 {
        self.slot + self.sums.offset
    }
    pub fn last(&self) -> i64 {
        self.first() + self.sums.span
    }
}

impl Snapshot {
    /// Calls `visit` with every selected event of the range in exactly one part, in no order that a
    /// caller may rely on. See the module header for how to add parts up.
    pub fn parts(&self, query: &Query, mut visit: impl FnMut(&Part) -> Result<()>) -> Result<()> {
        let &[start, .., end] = query.cuts else {
            return Ok(());
        };
        if !from_sums(query, [start, end]) {
            return self.scanned(query, [start, end], &mut visit);
        }
        let split = split_slots(query.cuts);
        self.summed(query, [start, end], &split, &mut visit)?;
        for slots in split.chunk_by(|a, b| a.saturating_add(SLOT) == *b) {
            let last = slots[slots.len() - 1];
            let piece = [slots[0].max(start), last.saturating_add(SLOT).min(end)];
            self.scanned(query, piece, &mut visit)?;
        }
        Ok(())
    }

    /// The stored sums of a range, as `parts` gives them, shared among all helpers. Each call of `add`
    /// gets the result for its days, and the results come in the order of the days. A session or an
    /// interval can be in several of them.
    pub fn spread_parts<T: Default + Send>(
        &self,
        cuts: &[i64],
        selection: &Selection,
        add: impl Fn(&Self, &mut T, &Part) -> Result<()> + Sync,
    ) -> Result<Vec<T>> {
        let &[start, .., end] = cuts else {
            return Ok(Vec::new());
        };
        self.spread([start, end], |snapshot, days| {
            let start = start.max(i64::from(days.start) * DAY);
            let end = end.min(i64::from(days.end) * DAY);
            let mut result = T::default();
            if start < end {
                let inside = cuts
                    .iter()
                    .copied()
                    .filter(|cut| (start + 1..end).contains(cut));
                let cuts: Vec<_> = [start].into_iter().chain(inside).chain([end]).collect();
                let query = Query {
                    cuts: &cuts,
                    selection,
                    sums: true,
                };
                snapshot.parts(&query, |part| add(snapshot, &mut result, part))?;
            }
            Ok(result)
        })
    }

    pub fn session_sums(
        &self,
        session: u32,
        mut visit: impl FnMut(&Part) -> Result<()>,
    ) -> Result<()> {
        for day in self.days_of(session, [i64::MIN, i64::MAX])? {
            self.each_sum(keys(day, session)?, &mut visit)?;
        }
        Ok(())
    }

    fn summed(
        &self,
        query: &Query,
        [start, end]: [i64; 2],
        split: &[i64],
        visit: &mut impl FnMut(&Part) -> Result<()>,
    ) -> Result<()> {
        let days = days([start, end]);
        let mut kept = Kept::default();
        self.each_sum([key(days.start, 0)?, key(days.end, 0)? - 1], |part| {
            if part.slot < start || part.slot >= end || split.binary_search(&part.slot).is_ok() {
                return Ok(());
            }
            kept.clear();
            kept.add(part.profiles, query.selection);
            let (profiles, whole) = kept.get(0);
            if profiles.is_empty() {
                return Ok(());
            }
            let mut part = Part { profiles, ..*part };
            let mut sums;
            if !whole {
                sums = *part.sums;
                hide_turns(&mut sums);
                part.sums = &sums;
            }
            visit(&part)
        })
    }

    /// The stored sums with these row numbers, both included.
    fn each_sum(
        &self,
        [first, last]: [i64; 2],
        mut visit: impl FnMut(&Part) -> Result<()>,
    ) -> Result<()> {
        // A history merges committed and pending rows. Floating-point
        // prices must be accumulated in the same order before and after a fold.
        let sql = "SELECT id,data FROM rollup WHERE id BETWEEN ? AND ? ORDER BY id";
        let mut statement = self.db.prepare_cached(sql)?;
        let mut rows = statement.query([first, last])?;
        while let Some(row) = rows.next()? {
            let number = row.get(0)?;
            let id = EventId::unpack(number)?;
            let data = row.get_ref(1)?.as_blob()?;
            let day = i64::from(id.day) * DAY;
            let mut result = Ok(());
            // A damaged row fails its checksum before the first call.
            let decoded = rollup::decode(id, data, |slot, profiles, sums| {
                if result.is_ok() {
                    result = visit(&Part {
                        session: id.session,
                        slot: day + i64::from(slot) * SLOT,
                        profiles,
                        sums,
                        responses: None,
                    });
                }
            });
            result?;
            if decoded.is_err() {
                self.lose(number, self.stored_events(id)?);
            }
        }
        Ok(())
    }

    fn stored_events(&self, id: EventId) -> Result<i64> {
        let count = "SELECT coalesce(sum(n),0) FROM segment WHERE id BETWEEN ? AND ?";
        let mut statement = self.db.prepare_cached(count)?;
        Ok(statement.query_row(keys(id.day, id.session)?, |r| r.get(0))?)
    }

    fn scanned(
        &self,
        query: &Query,
        range: [i64; 2],
        visit: &mut impl FnMut(&Part) -> Result<()>,
    ) -> Result<()> {
        let want = Want {
            first_token: true,
            speed: true,
            author: true,
            ..Want::default()
        };
        let mut kept = Kept::default();
        let mut adder = Adder::new(query.cuts);
        let mut add = |id: EventId, scan: &Scan| {
            kept.read(scan, query.selection);
            for Row { at, time, counted } in rows(scan) {
                let (profiles, whole) = kept.get(scan.linked[at]);
                if (range[0]..range[1]).contains(&time) && !profiles.is_empty() {
                    adder.push(id.session, time, profiles, whole, counted, visit)?;
                }
            }
            adder.finish(visit)
        };
        match query.selection.sessions() {
            Some(sessions) => {
                for &session in sessions {
                    self.each_scan_of(session, range, want, &mut add)?;
                }
                Ok(())
            }
            None => {
                let days = days(range);
                self.each_scan(
                    [key(days.start, 0)?, key(days.end, 0)? - 1],
                    range,
                    want,
                    add,
                )
            }
        }
    }
}

/// The first token and the speed describe whole turns, of which the filter hides a part.
fn hide_turns(sums: &mut Sums) {
    sums.first_token = [0; 2];
    sums.speed = [0; 2];
}

fn from_sums(query: &Query, [start, end]: [i64; 2]) -> bool {
    query.selection.sessions().is_none() && (query.sums || end.saturating_sub(start) > SHORT)
}

/// The quarter hours with a cut inside, ascending. Their sums cannot be divided.
fn split_slots(cuts: &[i64]) -> Vec<i64> {
    let mut slots: Vec<_> = cuts
        .iter()
        .filter(|cut| cut.rem_euclid(SLOT) != 0)
        .map(|cut| cut.saturating_sub(cut.rem_euclid(SLOT)))
        .collect();
    slots.dedup();
    slots
}

/// The selected profiles of each list in a segment.
#[derive(Default)]
pub struct Kept {
    profiles: Vec<u32>,
    /// Where each list ends, and whether all of it was selected.
    ends: Vec<(usize, bool)>,
}
impl Kept {
    pub fn read(&mut self, scan: &Scan, selection: &Selection) {
        self.clear();
        for list in 0..scan.lists() as u32 {
            self.add(scan.profiles(list), selection);
        }
    }
    fn clear(&mut self) {
        self.profiles.clear();
        self.ends.clear();
    }
    fn add(&mut self, list: &[u32], selection: &Selection) {
        let start = self.profiles.len();
        (self.profiles).extend(list.iter().filter(|&&profile| selection.has(profile)));
        let end = self.profiles.len();
        self.ends.push((end, end - start == list.len()));
    }
    /// The selected profiles of a list, and whether these are all.
    pub fn get(&self, list: u32) -> (&[u32], bool) {
        let list = list as usize;
        let start = if list == 0 { 0 } else { self.ends[list - 1].0 };
        let (end, whole) = self.ends[list];
        (&self.profiles[start..end], whole)
    }
}

/// Turns single events into parts. Neighbors that belong to the same part are added up first.
pub struct Adder<'a> {
    cuts: &'a [i64],
    session: u32,
    slot: i64,
    /// The time that the open part can cover.
    from: i64,
    until: i64,
    profiles: Vec<u32>,
    sums: Sums,
    responses: Vec<Usage>,
}
impl<'a> Adder<'a> {
    pub fn new(cuts: &'a [i64]) -> Self {
        Self {
            cuts,
            session: 0,
            slot: 0,
            from: 0,
            until: 0,
            profiles: Vec::new(),
            sums: Sums::default(),
            responses: Vec::new(),
        }
    }

    /// Adds one event. `whole` tells that `profiles` are all that it counts toward.
    pub fn push(
        &mut self,
        session: u32,
        time: i64,
        profiles: &[u32],
        whole: bool,
        mut event: Counted,
        visit: &mut impl FnMut(&Part) -> Result<()>,
    ) -> Result<()> {
        if session != self.session
            || !(self.from..self.until).contains(&time)
            || profiles != self.profiles
        {
            self.finish(visit)?;
            self.session = session;
            self.profiles.clear();
            self.profiles.extend_from_slice(profiles);
            self.slot = time - time.rem_euclid(SLOT);
            (self.from, self.until) = (self.slot, self.slot + SLOT);
            let next = self.cuts.partition_point(|&cut| cut <= time);
            if next > 0 {
                self.from = self.from.max(self.cuts[next - 1]);
            }
            if let Some(&cut) = self.cuts.get(next) {
                self.until = self.until.min(cut);
            }
        }
        if !whole {
            event.first_token = None;
            event.speed = None;
        }
        self.sums.push(&event, time - self.slot);
        self.responses.extend(event.usage.cloned());
        Ok(())
    }

    /// Hands out the open part. Call it after the last event.
    pub fn finish(&mut self, visit: &mut impl FnMut(&Part) -> Result<()>) -> Result<()> {
        if self.sums.events == 0 {
            return Ok(());
        }
        let sums = std::mem::take(&mut self.sums);
        let result = visit(&Part {
            session: self.session,
            slot: self.slot,
            profiles: &self.profiles,
            sums: &sums,
            responses: Some(&self.responses),
        });
        self.responses.clear();
        result
    }
}
