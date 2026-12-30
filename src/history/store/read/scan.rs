//! Statistic columns of segments, one at a time or as whole sessions.
use super::{Buffers, DAYS, Selection, Snapshot, days, key, keys};
use crate::history::store::{
    ids::{self, EventId},
    rollup::Counted,
    segment::{Scan, Want},
};
use anyhow::Result;
use std::{collections::BTreeMap, ops::Range};

/// One event of a scan with the columns that sums need.
#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    /// Its position in the columns of the scan.
    pub at: usize,
    pub time: i64,
    pub counted: Counted<'a>,
}

/// The events of a scan in stored order, which is by time and arrival.
pub fn rows(scan: &Scan) -> impl Iterator<Item = Row<'_>> {
    // The sparse columns are sorted by row, so each is walked along once.
    let mut usage = scan.usage.iter().peekable();
    let mut first_token = scan.first_token.iter().peekable();
    let mut speed = scan.speed.iter().peekable();
    let mut author = scan.author.iter().peekable();
    (0..scan.len()).map(move |at| {
        let row = at as u32;
        Row {
            at,
            time: scan.time[at],
            counted: Counted {
                kind: scan.kind[at],
                class: scan.class[at],
                bytes: scan.bytes[at],
                usage: usage.next_if(|(r, _)| *r == row).map(|(_, usage)| usage),
                first_token: first_token.next_if(|(r, _)| *r == row).map(|(_, ms)| *ms),
                speed: (speed.next_if(|(r, _, _)| *r == row)).map(|(_, tokens, ms)| (*tokens, *ms)),
                author: author
                    .next_if(|(r, _)| *r == row)
                    .map(|(_, author)| *author),
            },
        }
    })
}

pub struct Segment {
    pub id: EventId,
    pub scan: Scan,
    /// The packed columns, for `Snapshot::texts` and `Snapshot::unpack`. Empty unless asked for.
    pub(super) core: Vec<u8>,
    pub(super) refs: Vec<u8>,
}

impl Snapshot {
    /// Reads the segments with these numbers, both included, that overlap a range of time.
    pub(super) fn each_scan(
        &self,
        [first, last]: [i64; 2],
        [start, end]: [i64; 2],
        want: Want,
        mut visit: impl FnMut(EventId, &Scan) -> Result<()>,
    ) -> Result<()> {
        let sql = if !want.file && !want.pos {
            "SELECT id,n,scan FROM segment WHERE id BETWEEN ? AND ? AND t1>=? AND t0<? ORDER BY id"
        } else {
            "SELECT id,n,core FROM segment WHERE id BETWEEN ? AND ? AND t1>=? AND t0<? ORDER BY id"
        };
        let mut statement = self.db.prepare_cached(sql)?;
        let mut rows = statement.query([first, last, start, end])?;
        self.buffered(|Buffers { unpacker, scan }| {
            while let Some(row) = rows.next()? {
                let id = EventId::unpack(row.get(0)?)?;
                match scan.read(unpacker, id, row.get_ref(2)?.as_blob()?, want) {
                    Ok(()) => visit(id, scan)?,
                    Err(_) => self.lose(row.get(0)?, row.get(1)?),
                }
            }
            Ok(())
        })
    }

    /// Calls `visit(session, segments)` once for each session with a segment that overlaps `range`,
    /// with all of those segments. They are ordered by day and arrival, and hold events outside the
    /// range too. The selection only filters by session here. `days` limits the call to sessions
    /// that begin in them as far as the range goes, for `spread`. `packed` keeps the packed columns.
    pub fn each_session(
        &self,
        range: [i64; 2],
        days: Range<u32>,
        selection: &Selection,
        want: Want,
        packed: bool,
        mut visit: impl FnMut(u32, &[Segment]) -> Result<()>,
    ) -> Result<()> {
        let mut reader = SessionReader {
            snapshot: self,
            range,
            want,
            packed,
            segments: Vec::new(),
            used: 0,
        };
        if let Some(sessions) = selection.sessions() {
            for &session in sessions {
                let row = self.session(session)?;
                if row.next == 0 {
                    continue;
                }
                let first = ids::day(row.first)?.max(super::days(range).start);
                let until = ids::day(row.last)? + 1;
                if let Some(first) = reader.first(session, first..until)?
                    && days.contains(&first)
                {
                    reader.read(session, first, until)?;
                    visit(session, reader.segments())?;
                }
            }
            return Ok(());
        }
        for day in days {
            for session in self.sessions_on(day, range)? {
                let row = self.session(session)?;
                let begin = ids::day(row.first)?.max(super::days(range).start);
                // A session of several days belongs to the first of them.
                if reader.first(session, begin..day)?.is_some() {
                    continue;
                }
                reader.read(session, day, ids::day(row.last)? + 1)?;
                visit(session, reader.segments())?;
            }
        }
        Ok(())
    }

    fn sessions_on(&self, day: u32, [start, end]: [i64; 2]) -> Result<Vec<u32>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT id FROM segment WHERE id>=? AND id<? AND t1>=? AND t0<?")?;
        let mut rows = statement.query([key(day, 0)?, key(day + 1, 0)?, start, end])?;
        let mut sessions = Vec::new();
        while let Some(row) = rows.next()? {
            sessions.push(EventId::unpack(row.get(0)?)?.session);
        }
        sessions.dedup();
        Ok(sessions)
    }

    /// The last day on which each session has a segment that overlaps the range, latest day first,
    /// for replies in the order of time. A session that goes on after the range comes before all
    /// others with the day 65,536, because an event in the range can belong to a later response.
    pub fn newest_days(&self, range: [i64; 2], selection: &Selection) -> Result<Vec<(u32, u32)>> {
        let mut newest = BTreeMap::new();
        for day in self.stored(days(range))? {
            for session in self.sessions_on(day, range)? {
                newest.insert(session, day);
            }
        }
        if let Some(sessions) = selection.sessions() {
            newest.retain(|session, _| sessions.contains(session));
        }
        for (session, day) in &mut newest {
            if self.session(*session)?.last >= range[1] {
                *day = DAYS;
            }
        }
        let mut newest: Vec<_> = newest.into_iter().map(|(s, day)| (day, s)).collect();
        newest.sort_unstable_by(|a, b| b.cmp(a));
        Ok(newest)
    }

    pub(super) fn each_scan_of(
        &self,
        session: u32,
        range: [i64; 2],
        want: Want,
        mut visit: impl FnMut(EventId, &Scan) -> Result<()>,
    ) -> Result<()> {
        for day in self.days_of(session, range)? {
            self.each_scan(keys(day, session)?, range, want, &mut visit)?;
        }
        Ok(())
    }

    pub(super) fn days_of(&self, session: u32, range: [i64; 2]) -> Result<Range<u32>> {
        let row = self.session(session)?;
        if row.next == 0 {
            return Ok(0..0);
        }
        let days = days(range);
        let start = days.start.max(ids::day(row.first)?);
        Ok(start..days.end.min(ids::day(row.last)? + 1).max(start))
    }
}

/// Collects the segments of one session after another in the same buffers.
struct SessionReader<'a> {
    snapshot: &'a Snapshot,
    range: [i64; 2],
    want: Want,
    packed: bool,
    segments: Vec<Segment>,
    used: usize,
}
impl SessionReader<'_> {
    fn segments(&self) -> &[Segment] {
        &self.segments[..self.used]
    }

    fn first(&self, session: u32, days: Range<u32>) -> Result<Option<u32>> {
        let mut statement = self
            .snapshot
            .db
            .prepare_cached("SELECT 1 FROM segment WHERE id BETWEEN ? AND ? AND t1>=? AND t0<?")?;
        let end = super::days(self.range).end;
        for day in days.start..days.end.min(end) {
            let [first, last] = keys(day, session)?;
            if statement.exists([first, last, self.range[0], self.range[1]])? {
                return Ok(Some(day));
            }
        }
        Ok(None)
    }

    fn read(&mut self, session: u32, first: u32, until: u32) -> Result<()> {
        self.used = 0;
        let sql = if !self.packed && !self.want.file && !self.want.pos {
            "SELECT id,n,scan FROM segment WHERE id BETWEEN ?2 AND ?3 AND t1>=?4 AND t0<?5 ORDER BY id"
        } else {
            "SELECT id,n,core,CASE WHEN ? THEN refs END FROM segment
             WHERE id BETWEEN ? AND ? AND t1>=? AND t0<? ORDER BY id"
        };
        let mut statement = self.snapshot.db.prepare_cached(sql)?;
        let [start, end] = self.range;
        self.snapshot.buffered(|Buffers { unpacker, .. }| {
            for day in first..until.min(super::days(self.range).end) {
                let [low, high] = keys(day, session)?;
                let mut rows = statement.query((self.packed, low, high, start, end))?;
                while let Some(row) = rows.next()? {
                    let id = EventId::unpack(row.get(0)?)?;
                    if self.used == self.segments.len() {
                        self.segments.push(Segment {
                            id,
                            scan: Scan::default(),
                            core: Vec::new(),
                            refs: Vec::new(),
                        });
                    }
                    let segment = &mut self.segments[self.used];
                    let core = row.get_ref(2)?.as_blob()?;
                    if (segment.scan.read(unpacker, id, core, self.want)).is_err() {
                        self.snapshot.lose(row.get(0)?, row.get(1)?);
                        continue;
                    }
                    segment.id = id;
                    segment.core.clear();
                    segment.refs.clear();
                    if self.packed {
                        segment.core.extend_from_slice(core);
                        segment.refs.extend_from_slice(row.get_ref(3)?.as_blob()?);
                    }
                    self.used += 1;
                }
            }
            Ok(())
        })
    }
}
