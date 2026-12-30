//! Reports that need single events: a search, a filter on content, and lists of requests. A request
//! is a response with everything that belongs to it in its session, or an attempt without response.
//!
//! ```text
//! each_session -> lines, with the filters for app, project and window
//!              -> groups by anchor -> those that the search or content filter keeps
//!              -> parts of the selected lines, and requests
//! ```
use super::{
    Scope, answered,
    events::{Bytes, Search},
    metrics::Bucket,
    parts::Named,
};
use crate::history::store::{
    Anchor, Kind,
    ids::EventId,
    read::{Adder, Filter, Kept, One, Part, Row, Segment, Selection, Snapshot, days, rows},
    rollup::Counted,
    segment::Want,
};
use anyhow::Result;
use std::{collections::HashMap, ops::Range};

/// What a report reads, prepared once and shared by all threads.
pub(super) struct Requests<'a> {
    /// The chart. A search looks at all of it, and so do the numbers of a request.
    context: [i64; 2],
    /// The selected part of the chart, with the cuts between its intervals.
    cuts: &'a [i64],
    /// A request then shows all of itself that is in the chart, also what no filter selects.
    whole: bool,
    /// The filters for app, project and window, and all filters.
    kept: Selection,
    chosen: Selection,
    /// The filters for the model and its evidence. The response of a listed request passes them.
    /// Its project or window can be another one than that of the event that is shown.
    answers: Selection,
    search: Option<Search>,
    bytes: Option<Bytes<'a>>,
}

/// Filters that hide events; the other filters select which events count.
pub(super) fn visible(s: &Scope) -> Filter<'_> {
    Filter {
        app: &s.app,
        project: &s.project,
        window: &s.window,
        thread: &s.thread,
        family: s.family,
        ..Filter::default()
    }
}

impl<'a> Requests<'a> {
    pub(super) fn new(
        snapshot: &Snapshot,
        s: &'a Scope,
        cuts: &'a [i64],
        chosen: Selection,
    ) -> Result<Self> {
        Ok(Self {
            context: s.context.unwrap_or([cuts[0], cuts[cuts.len() - 1]]),
            cuts,
            whole: s.context.is_some(),
            kept: snapshot.select(&visible(s))?,
            chosen,
            answers: answered(snapshot, s, Filter::default())?,
            search: Search::new(snapshot, s)?,
            bytes: Bytes::new(s),
        })
    }

    pub(super) fn visit(
        &self,
        snapshot: &Snapshot,
        days: Range<u32>,
        visit: impl FnMut(&Found) -> Result<()>,
    ) -> Result<()> {
        self.visit_sessions(snapshot, days, &self.kept, visit)
    }

    pub(super) fn visit_only(
        &self,
        snapshot: &Snapshot,
        sessions: Vec<u32>,
        visit: impl FnMut(&Found) -> Result<()>,
    ) -> Result<()> {
        let sessions = Selection::only(sessions);
        self.visit_sessions(snapshot, days(self.context), &sessions, visit)
    }

    pub(super) fn newest_days(&self, snapshot: &Snapshot) -> Result<Vec<(u32, u32)>> {
        snapshot.newest_days(self.context, &self.kept)
    }

    pub(super) fn context(&self) -> [i64; 2] {
        self.context
    }

    fn visit_sessions(
        &self,
        snapshot: &Snapshot,
        days: Range<u32>,
        sessions: &Selection,
        mut visit: impl FnMut(&Found) -> Result<()>,
    ) -> Result<()> {
        let want = Want {
            first_token: true,
            speed: true,
            author: true,
            anchor: true,
            own: self.search.is_some(),
            label: self.search.is_some(),
            ..Want::default()
        };
        let packed = self.search.is_some();
        snapshot.each_session(
            self.context,
            days,
            sessions,
            want,
            packed,
            |id, segments| visit(&self.find(snapshot, id, segments)?),
        )
    }

    fn find<'s>(
        &'s self,
        snapshot: &'s Snapshot,
        session: u32,
        segments: &'s [Segment],
    ) -> Result<Found<'s>> {
        let mut found = Found {
            requests: self,
            snapshot,
            session,
            lists: Vec::with_capacity(segments.len()),
            lines: Vec::new(),
            groups: Vec::new(),
        };
        let everything = match &self.search {
            Some(search) => search.matches_session(&*snapshot.session(session)?),
            None => true,
        };
        let mut numbers = HashMap::<Anchor, usize>::new();
        let (mut text, mut hits) = (String::new(), Vec::new());
        for (place, segment) in segments.iter().enumerate() {
            let scan = &segment.scan;
            let mut lists = [Kept::default(), Kept::default()];
            lists[0].read(scan, &self.kept);
            lists[1].read(scan, &self.chosen);
            hits.clear();
            if let Some(search) = self.search.as_ref().filter(|_| !everything) {
                search.matches(snapshot, segment, &mut text, &mut hits)?;
            }
            for Row {
                at,
                time,
                mut counted,
            } in rows(scan)
            {
                let list = scan.linked[at];
                if !(self.context[0]..self.context[1]).contains(&time)
                    || lists[0].get(list).0.is_empty()
                {
                    continue;
                }
                let own = Anchor {
                    day: segment.id.day,
                    seq: scan.seq[at],
                };
                let anchor = scan.anchor[at];
                let group = *numbers.entry(anchor).or_insert_with(|| {
                    found.groups.push(Group::new(anchor));
                    found.groups.len() - 1
                });
                if let Some(filter) = &self.bytes
                    && !filter.matches(&counted)
                {
                    counted.bytes = None;
                }
                let chosen = !lists[1].get(list).0.is_empty();
                let selected =
                    chosen && (self.cuts[0]..self.cuts[self.cuts.len() - 1]).contains(&time);
                let line = Line {
                    time,
                    own,
                    counted,
                    segment: place,
                    list,
                    group,
                    selected,
                };
                let group = &mut found.groups[group];
                group.hit |= everything || hits[at];
                group.sized |= counted.bytes.is_some();
                group.selected |= selected;
                if anchor == own {
                    group.first = Some(First {
                        kind: counted.kind,
                        time,
                        chosen,
                    });
                }
                found.lines.push(line);
            }
            found.lists.push(lists);
        }
        let (groups, sized) = (&found.groups, self.bytes.is_none());
        found.lines.retain(|line| {
            let group = &groups[line.group];
            group.hit && (group.sized || sized)
        });
        found.lines.sort_by_key(|line| (line.time, line.own.seq));
        Ok(found)
    }
}

/// An event of a session with the profiles that the filters leave, as a list of its segment.
struct Line<'a> {
    time: i64,
    own: Anchor,
    counted: Counted<'a>,
    segment: usize,
    list: u32,
    group: usize,
    /// Whether the report counts it. The others are only in the chart around the selected part.
    selected: bool,
}

struct Group {
    anchor: Anchor,
    /// The anchor itself, when it is among the events.
    first: Option<First>,
    hit: bool,
    sized: bool,
    selected: bool,
}
struct First {
    kind: Kind,
    time: i64,
    chosen: bool,
}
impl Group {
    fn new(anchor: Anchor) -> Self {
        Self {
            anchor,
            first: None,
            hit: false,
            sized: false,
            selected: false,
        }
    }
}

/// What the search and the content filter leave of one session.
pub(super) struct Found<'a> {
    requests: &'a Requests<'a>,
    snapshot: &'a Snapshot,
    pub(super) session: u32,
    /// For each segment: the profiles that `kept` and `chosen` leave of its lists.
    lists: Vec<[Kept; 2]>,
    lines: Vec<Line<'a>>,
    groups: Vec<Group>,
}

/// The time and the event number of a request, as the list is ordered.
pub(super) type Key = (i64, i64);

impl Found<'_> {
    fn id(&self, Anchor { day, seq }: Anchor) -> Result<i64> {
        let session = self.session;
        EventId { day, session, seq }.pack()
    }

    pub(super) fn latest(&self) -> Result<Option<i64>> {
        let line = self.lines.iter().rfind(|line| line.selected);
        line.map(|line| self.id(line.own)).transpose()
    }

    pub(super) fn parts(&self, mut visit: impl FnMut(&Part) -> Result<()>) -> Result<()> {
        let mut adder = Adder::new(self.requests.cuts);
        for line in self.lines.iter().filter(|line| line.selected) {
            self.push(line, 1, &mut adder, &mut visit)?;
        }
        adder.finish(&mut visit)
    }

    fn push(
        &self,
        line: &Line,
        filter: usize,
        adder: &mut Adder,
        visit: &mut impl FnMut(&Part) -> Result<()>,
    ) -> Result<()> {
        let (profiles, whole) = self.lists[line.segment][filter].get(line.list);
        adder.push(
            self.session,
            line.time,
            profiles,
            whole,
            line.counted,
            visit,
        )
    }

    /// The requests with an event that the report counts. A prompt of a turn with several models
    /// counts for each, but its request belongs to the model that answered it.
    pub(super) fn keys(&self) -> Result<Vec<Key>> {
        let mut left = vec![false; self.groups.len()];
        for line in &self.lines {
            left[line.group] = true;
        }
        let mut keys = Vec::new();
        for (group, left) in self.groups.iter().zip(left) {
            if !left || !group.selected {
                continue;
            }
            let id = self.id(group.anchor)?;
            let first = match &group.first {
                Some(first) => first,
                // Only a response is an anchor for others, and this one is outside of the chart or
                // in another project or window.
                None => match self.snapshot.event(id)? {
                    Some(One { fact, .. }) => &First {
                        kind: fact.kind,
                        time: fact.time,
                        chosen: (fact.linked.as_slice().iter())
                            .any(|&profile| self.requests.answers.has(profile)),
                    },
                    None => continue,
                },
            };
            if first.chosen && matches!(first.kind, Kind::Usage | Kind::Request) {
                keys.push((first.time, id));
            }
        }
        Ok(keys)
    }

    /// What each request adds up to, in the order of the keys.
    pub(super) fn stats(&self, keys: &[Key]) -> Result<Vec<Bucket>> {
        let whole = self.requests.whole;
        let mut numbers = HashMap::new();
        for (i, (_, id)) in keys.iter().enumerate() {
            numbers.insert(*id, i);
        }
        let mut places = Vec::with_capacity(self.groups.len());
        for group in &self.groups {
            places.push(numbers.get(&self.id(group.anchor)?).copied());
        }
        let mut lines: Vec<_> = self
            .lines
            .iter()
            .filter(|line| whole || line.selected)
            .filter_map(|line| Some((places[line.group]?, line)))
            .collect();
        lines.sort_by_key(|(place, _)| *place);

        let mut stats: Vec<_> = keys.iter().map(|_| Bucket::default()).collect();
        for lines in lines.chunk_by(|a, b| a.0 == b.0) {
            let bucket = &mut stats[lines[0].0];
            let mut add = |part: &Part| {
                Named::new(self.snapshot, None, part)?.add(bucket);
                Ok(())
            };
            let mut adder = Adder::new(&[]);
            for (_, line) in lines {
                self.push(line, usize::from(!whole), &mut adder, &mut add)?;
            }
            adder.finish(&mut add)?;
        }
        Ok(stats)
    }
}
