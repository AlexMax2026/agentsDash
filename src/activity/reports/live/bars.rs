//! What sessions waited for, cut to what the time axis can show. A session makes thousands of steps
//! in four hours, and most of them are thinner than a point.
use super::{
    Doing, Step,
    state::{Clock, State},
    track::{Track, Turn},
    waits::{KINDS, Piece, Time, Wait, sweep},
};
use serde::{Serialize, Serializer};

/// In points. A step this wide stands alone. Shorter ones share a column.
pub(super) const WIDE: f64 = 6.;
pub(super) const COLUMN: f64 = 3.;

#[derive(Clone, Copy)]
pub(super) struct Axis {
    pub start: i64,
    /// Nothing is known after this moment.
    pub seen: i64,
    span: f64,
    width: f64,
}
impl Axis {
    pub(super) fn new(clock: Clock, minutes: i64, width: f64) -> Self {
        let span = minutes * 60_000;
        Self {
            start: clock.now - span,
            seen: clock.seen,
            span: span as f64,
            width,
        }
    }

    pub(super) fn until(&self, seen: i64) -> Self {
        Self { seen, ..*self }
    }

    pub(super) fn length(&self, points: f64) -> i64 {
        ((points / self.width * self.span) as i64).max(1)
    }
}

/// A piece, up to the last known moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bit {
    pub start: i64,
    pub end: i64,
    pub wait: Wait,
    pub call: Option<usize>,
    /// It goes on, so its end follows the clock.
    pub open: bool,
}

/// What a session or one of its subagents waited for on the time axis, in time order and without
/// overlap.
pub(super) struct Strand<'a> {
    pub track: &'a Track,
    pub bits: Vec<Bit>,
}

impl<'a> Strand<'a> {
    pub(super) fn new(track: &'a Track, pieces: &[Piece], step: &Step, axis: &Axis) -> Self {
        let Axis { start, seen, .. } = *axis;
        // A call that waits for the user does not run.
        let asks = step.doing == Doing::Approval || step.is_held(seen);
        let until = if asks { step.since.min(seen) } else { seen };
        let shown = pieces
            .iter()
            .filter(|p| p.end.is_none_or(|end| end >= start));
        let mut bits: Vec<_> = shown
            .map(|p| Bit {
                start: p.start,
                end: p.end.unwrap_or(until).min(seen),
                wait: p.wait,
                call: p.call,
                open: p.end.is_none() && !asks,
            })
            .filter(|bit| bit.start < bit.end)
            .collect();
        if step.doing == Doing::Model {
            let start = bits
                .last()
                .map_or(step.since, |bit| bit.end.max(step.since));
            if start < seen {
                bits.push(Bit {
                    start,
                    end: seen,
                    wait: Wait::Answer,
                    call: None,
                    open: true,
                });
            }
        }
        Self { track, bits }
    }

    pub(super) fn failures(&self, axis: &Axis) -> Vec<i64> {
        let failed = self
            .track
            .calls
            .iter()
            .filter(|call| call.failed == Some(true));
        let ends = failed.filter_map(|call| call.end);
        ends.filter(|end| (axis.start..=axis.seen).contains(end))
            .collect()
    }

    /// From its first to its last work. None without any, and without an end while it goes on.
    pub(super) fn worked(&self) -> Option<(i64, Option<i64>)> {
        let last = self.bits.last()?;
        Some((self.bits[0].start, (!last.open).then_some(last.end)))
    }
}

/// A session with its subagents on the time axis.
pub(super) struct Family<'a> {
    pub app: &'a str,
    pub state: &'a State,
    /// When the session began.
    pub first: i64,
    /// The session itself comes first, then every subagent that worked.
    pub strands: Vec<Strand<'a>>,
    /// The turns that the time axis shows. The first one can have ended before.
    pub turns: &'a [Turn],
    /// For each of them, whether a person started it.
    pub prompted: Vec<bool>,
}
impl Family<'_> {
    pub(super) fn crew(&self) -> Vec<(i64, Option<i64>)> {
        self.strands[1..]
            .iter()
            .filter_map(Strand::worked)
            .collect()
    }
}

/// Milliseconds by kind for every step of the clock between two moments, over a session and its
/// subagents. The steps are numbered, so that a column stays the same while the time axis moves on.
pub(super) fn columns(strands: &[Strand], step: i64, from: i64, to: i64) -> Vec<(i64, Time)> {
    let mut columns = Vec::<(i64, Time)>::new();
    let bits = strands.iter().flat_map(|s| &s.bits);
    let bits = bits.map(|bit| (bit.start, bit.end, bit.wait));
    sweep(bits, from, to, |start, end, share| {
        let mut at = start;
        while at < end {
            let id = at.div_euclid(step);
            let next = end.min((id + 1) * step);
            if columns.last().is_none_or(|(last, _)| *last != id) {
                columns.push((id, Time::default()));
            }
            let (_, time) = columns.last_mut().expect("a column was added");
            for (time, share) in time.iter_mut().zip(share) {
                *time += share * (next - at) as f64;
            }
            at = next;
        }
    });
    columns
}

pub(super) fn time(strands: &[Strand], axis: &Axis) -> Time {
    let mut time = Time::default();
    let span = axis.seen - axis.start;
    for (_, column) in columns(strands, span.max(1), axis.start, axis.seen) {
        for (time, ms) in time.iter_mut().zip(column) {
            *time += ms;
        }
    }
    time
}

/// What a bar stands for: one long step, or a column that several share.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Cell {
    pub start: i64,
    /// None while it grows with the clock.
    pub end: Option<i64>,
    /// How much of the height each kind gets, in thousandths.
    pub share: [u16; KINDS],
}
/// A row can have hundreds, so a cell is a plain list.
impl Serialize for Cell {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let [think, write, edit, run, answer] = self.share;
        (self.start, self.end, think, write, edit, run, answer).serialize(s)
    }
}
impl Cell {
    fn new(start: i64, end: i64, open: bool, time: Time, length: i64) -> Self {
        Self {
            start,
            end: (!open).then_some(end),
            share: time.map(|ms| thousandths(ms, length)),
        }
    }
}

pub(super) fn thousandths(ms: f64, length: i64) -> u16 {
    (1000. * ms / length as f64).round() as u16
}

pub(super) fn cells(strands: &[Strand], axis: &Axis) -> Vec<Cell> {
    let step = axis.length(COLUMN);
    let [strand] = strands else {
        let open = strands
            .iter()
            .any(|s| s.bits.last().is_some_and(|bit| bit.open));
        let cell = |(id, time)| {
            let start = axis.start.max(id * step);
            let end = axis.seen.min((id + 1) * step);
            Cell::new(start, end, open && end == axis.seen, time, end - start)
        };
        let columns = columns(strands, step, axis.start, axis.seen);
        return columns.into_iter().map(cell).collect();
    };

    struct Open {
        id: i64,
        start: i64,
        end: i64,
        open: bool,
        time: Time,
    }
    let wide = axis.length(WIDE);
    let mut cells = Vec::new();
    let mut column: Option<Open> = None;
    let close = |cells: &mut Vec<_>, column: &mut Option<Open>| {
        if let Some(v) = column.take() {
            // A moment is too thin to be seen, so it gets a third of a column at the least.
            let length = (v.end - v.start).max(step / 3);
            cells.push(Cell::new(v.start, v.end, v.open, v.time, length));
        }
    };
    for bit in strand.bits.iter().filter(|bit| bit.end > axis.start) {
        let kind = bit.wait as usize;
        if bit.end - bit.start >= wide {
            close(&mut cells, &mut column);
            let mut time = Time::default();
            time[kind] = 1.;
            cells.push(Cell::new(bit.start, bit.end, bit.open, time, 1));
            continue;
        }
        let mut at = bit.start;
        while at < bit.end {
            let id = at.div_euclid(step);
            let next = bit.end.min((id + 1) * step);
            if column.as_ref().is_none_or(|v| v.id != id) {
                close(&mut cells, &mut column);
            }
            let column = column.get_or_insert(Open {
                id,
                start: at,
                end: at,
                open: false,
                time: Time::default(),
            });
            column.end = next;
            column.open = bit.open && next == bit.end;
            column.time[kind] += (next - at) as f64;
            at = next;
        }
    }
    close(&mut cells, &mut column);
    cells
}
