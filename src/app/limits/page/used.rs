use crate::activity::reports::{Amount, Spent};
use std::collections::BTreeMap;

/// Each computer is known until its own time, so their quarter hours stay apart.
pub(super) struct Used {
    /// By the place of the computer. One that never named an account for the client is missing.
    parts: Vec<(usize, Spent)>,
    /// After this, use of a computer that was not synced since can be missing.
    pub complete: i64,
}

impl Used {
    pub fn new(parts: Vec<(usize, Spent)>, complete: i64) -> Self {
        Self { parts, complete }
    }

    pub fn between(&self, start: i64, end: i64) -> Amount {
        let mut sum = Amount::default();
        for (_, amount) in self.split(start, end) {
            sum.add(amount);
        }
        sum
    }

    pub fn next(&self, time: i64) -> Option<i64> {
        self.parts
            .iter()
            .filter_map(|(_, spent)| spent.next(time))
            .min()
    }

    /// Quarter hours that end after `start`: start, length so far, tokens, dollars.
    pub fn slots(&self, start: i64) -> Vec<(i64, i64, f64, f64)> {
        let mut slots = BTreeMap::<i64, (i64, Amount)>::new();
        for (_, spent) in &self.parts {
            let from = spent
                .slots
                .partition_point(|(slot, _)| *slot + spent.length(*slot) <= start);
            for &(slot, amount) in &spent.slots[from..] {
                let (length, sum) = slots.entry(slot).or_default();
                *length = (*length).max(spent.length(slot));
                sum.add(amount);
            }
        }
        let row = |(slot, (length, amount)): (i64, (i64, Amount))| {
            (slot, length, amount.tokens, amount.usd)
        };
        slots.into_iter().map(row).collect()
    }

    pub fn split(&self, start: i64, end: i64) -> impl Iterator<Item = (usize, Amount)> {
        self.parts
            .iter()
            .map(move |(place, spent)| (*place, spent.between(start, end)))
    }
}

/// Nothing used, and nothing missing.
impl Default for Used {
    fn default() -> Self {
        Self::new(vec![], i64::MAX)
    }
}
