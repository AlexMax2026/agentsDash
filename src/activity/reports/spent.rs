//! Tokens and their cost by quarter hour, to compare with what a client says about its limits.
use super::{parts::Prices, pricing::model_price};
use crate::{
    activity::adapters::App,
    history::store::{SLOT, read::Snapshot},
};
use anyhow::Result;
use std::collections::BTreeMap;

/// The models of an app that share a limit.
#[derive(Clone, PartialEq)]
pub struct Family {
    pub app: App,
    /// The name of a model contains one of these. Without any, every model counts.
    pub words: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Amount {
    pub tokens: f64,
    pub usd: f64,
}
impl Amount {
    pub fn add(&mut self, other: Self) {
        self.tokens += other.tokens;
        self.usd += other.usd;
    }
    pub fn times(self, factor: f64) -> Self {
        Self {
            tokens: self.tokens * factor,
            usd: self.usd * factor,
        }
    }
}

/// The use of one family, ascending. Quarter hours without any are missing.
#[derive(Default)]
pub struct Spent {
    pub slots: Vec<(i64, Amount)>,
    /// Exclusive prefix sums over `events` (when `Some`) or `slots`, ending with the total.
    before: Vec<Amount>,
    /// Retain individual timestamps at Usage boundaries in complete books.
    events: Option<Vec<(i64, Amount)>>,
    now: i64,
}
impl Spent {
    pub fn new(slots: impl IntoIterator<Item = (i64, Amount)>, now: i64) -> Self {
        let slots: Vec<_> = slots.into_iter().collect();
        let mut sum = Amount::default();
        let mut before = vec![sum];
        for (_, amount) in &slots {
            sum.add(*amount);
            before.push(sum);
        }
        Self {
            slots,
            before,
            now,
            events: None,
        }
    }

    /// Scales each slot (or `[t, t + 1)` per exact event) by `part(start, end)`.
    pub fn share(&self, part: impl Fn(i64, i64) -> f64) -> Self {
        if let Some(events) = &self.events {
            return Self::exact(
                events
                    .iter()
                    .map(|&(t, a)| (t, a.times(part(t, t + 1))))
                    .filter(|(_, a)| a.tokens > 0.)
                    .collect(),
                self.now,
            );
        }
        let slots = self.slots.iter().map(|(slot, amount)| {
            let part = part(*slot, *slot + self.length(*slot));
            (*slot, amount.times(part))
        });
        Self::new(slots.filter(|(_, amount)| amount.tokens > 0.), self.now)
    }

    fn exact(mut events: Vec<(i64, Amount)>, now: i64) -> Self {
        events.retain(|(t, _)| *t < now);
        // Every computer has to add them in one order, or the last digits of the sums differ.
        events.sort_by(|(a, x), (b, y)| {
            let amounts = || x.tokens.total_cmp(&y.tokens).then(x.usd.total_cmp(&y.usd));
            a.cmp(b).then_with(amounts)
        });
        let mut slots = Slots::new();
        let mut sum = Amount::default();
        let mut before = Vec::with_capacity(events.len() + 1);
        before.push(sum);
        for &(time, amount) in &events {
            sum.add(amount);
            before.push(sum);
            slots
                .entry(time.div_euclid(SLOT) * SLOT)
                .or_default()
                .add(amount);
        }
        Self {
            slots: slots.into_iter().collect(),
            before,
            now,
            events: Some(events),
        }
    }

    /// Per-book costs after ownership and usage completeness have been resolved. `through` says until
    /// when the use of a client is known in the book at a place.
    pub(crate) fn books(
        snapshot: &Snapshot,
        books: &[[u8; 16]],
        through: impl Fn(usize, App) -> i64,
        range: [i64; 2],
        prices: &Prices,
        families: &[Family],
    ) -> Result<Vec<Vec<Self>>> {
        let mut parts = vec![vec![vec![]; families.len()]; books.len()];
        snapshot.each_fact(&[range], |events, f| {
            let Some(usage) = f.usage.as_deref() else {
                return Ok(());
            };
            let owner = snapshot
                .event_book(events.id(f)?)?
                .ok_or_else(|| anyhow::anyhow!("Missing usage owner"))?;
            let place = books
                .iter()
                .position(|book| *book == owner)
                .ok_or_else(|| anyhow::anyhow!("Unknown usage owner"))?;
            let profile = snapshot.profile(f.own)?;
            let name = snapshot.name(profile.model)?;
            let model = name.to_lowercase();
            let amount = Amount {
                tokens: usage.total.unwrap_or_default() as f64,
                usd: model_price(prices, &name)
                    .and_then(|p| p.estimate(usage))
                    .unwrap_or_default()
                    .usd(),
            };
            for (family, used) in families.iter().zip(&mut parts[place]) {
                if family.app.number() == profile.app
                    && (family.words.is_empty()
                        || family.words.iter().any(|word| model.contains(word)))
                {
                    used.push((f.time, amount));
                }
            }
            Ok(())
        })?;
        Ok(parts
            .into_iter()
            .enumerate()
            .map(|(place, rows)| {
                rows.into_iter()
                    .zip(families)
                    .map(|(items, family)| Self::exact(items, through(place, family.app)))
                    .collect()
            })
            .collect())
    }

    pub fn length(&self, slot: i64) -> i64 {
        (self.now - slot).clamp(1, SLOT)
    }

    fn until(&self, time: i64) -> Amount {
        if let Some(events) = &self.events {
            return self.before[events.partition_point(|(at, _)| *at < time)];
        }
        let count = self.slots.partition_point(|(slot, _)| *slot < time);
        let Some(last) = count.checked_sub(1) else {
            return Amount::default();
        };
        let (slot, amount) = self.slots[last];
        let mut sum = self.before[last];
        let length = self.length(slot);
        sum.add(amount.times((time - slot).min(length) as f64 / length as f64));
        sum
    }

    pub fn next(&self, time: i64) -> Option<i64> {
        let at = self.slots.partition_point(|(slot, _)| *slot < time);
        self.slots.get(at).map(|(slot, _)| *slot)
    }

    pub fn between(&self, start: i64, end: i64) -> Amount {
        let mut sum = self.until(end);
        sum.add(self.until(start).times(-1.));
        sum
    }
}

type Slots = BTreeMap<i64, Amount>;
