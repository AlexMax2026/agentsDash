//! Range selections in a Usage chart. Slots and points are ordered, as emitted by the report.
use super::Amount;
use crate::history::store::SLOT;

#[repr(C)]
pub struct Slot {
    pub start: i64,
    pub length: i64,
    pub amount: Amount,
}

#[repr(C)]
pub struct Point {
    pub time: i64,
    pub used: f64,
    pub way: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bars {
    pub from: i64,
    pub until: i64,
    pub amount: Amount,
}

/// A selection moves to the edges of the bars that it touches, so its sum is that of what is drawn.
/// The last bar ends where the use is known.
pub fn bars(slots: &[Slot], from: i64, until: i64) -> Bars {
    let mut amount = Amount::default();
    if until <= from {
        return Bars {
            from,
            until,
            amount,
        };
    }
    let from = from.div_euclid(SLOT) * SLOT;
    let end = until.saturating_add(SLOT - 1).div_euclid(SLOT) * SLOT;
    let mut until = end;
    let first = slots.partition_point(|slot| slot.start < from);
    for slot in slots[first..].iter().take_while(|slot| slot.start < end) {
        amount.add(slot.amount);
        if slot.start + SLOT == end {
            until = slot.start + slot.length;
        }
    }
    Bars {
        from,
        until,
        amount,
    }
}

/// The first reading at a repeated time wins, just as at the start of a reset.
pub fn used(curve: &[Point], time: i64) -> Option<f64> {
    if time < curve.first()?.time {
        return None;
    }
    let next = curve.partition_point(|p| p.time < time);
    let b = curve.get(next)?;
    if next == 0 {
        return Some(b.used);
    }
    let a = &curve[next - 1];
    let part = time.abs_diff(a.time) as f64 / b.time.abs_diff(a.time) as f64;
    Some(a.used + (b.used - a.used) * part)
}

/// Only add the observed part of each reset window. No overlap differs from zero use.
pub fn add_drop(previous: Option<f64>, curve: &[Point], from: i64, until: i64) -> Option<f64> {
    let delta = || {
        let a = from.max(curve.first()?.time);
        let b = until.min(curve.last()?.time);
        if a >= b {
            return None;
        }
        Some(used(curve, b)? - used(curve, a)?)
    };
    match delta() {
        Some(value) => Some(previous.unwrap_or_default() + value),
        None => previous,
    }
}
