//! The bars of one of the two charts: for both groupings and every metric, one series per tier or
//! app, in the order of their hues.
use super::{Dollars, Total};
use crate::activity::model::Series;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::{AddAssign, SubAssign},
    sync::Arc,
};

/// What counts in each bar, by app and model. A turn of several models counts in the bar of each.
pub(super) struct Bars<'a> {
    edges: &'a [i64],
    /// By the number of the bar.
    models: BTreeMap<(usize, &'a str, &'a str), Total>,
    /// What counts in the bars of several models of one app, because the turn used all of them. The
    /// bars of an app include the one without a model, so this does too.
    shared: BTreeMap<(usize, &'a str, &'a [Arc<str>]), Total>,
}

impl<'a> Bars<'a> {
    pub(super) fn new(edges: &'a [i64]) -> Self {
        Self {
            edges,
            models: BTreeMap::new(),
            shared: BTreeMap::new(),
        }
    }

    pub(super) fn add(&mut self, at: i64, app: &'a str, models: &'a [Arc<str>], total: &Total) {
        let edges = self.edges;
        if !(edges[0]..edges[edges.len() - 1]).contains(&at) {
            return;
        }
        let slot = edges.partition_point(|edge| *edge <= at) - 1;
        for model in models {
            let bar = self.models.entry((slot, app, model));
            bar.or_default().add(total);
        }
        if models.len() > 1 {
            let shared = self.shared.entry((slot, app, models));
            shared.or_default().add(total);
        }
    }

    /// Each bar of a model with tokens: where it starts, its model and its dollars.
    pub(super) fn used(&self) -> impl Iterator<Item = (i64, &'a str, f64)> {
        let bars = self.models.iter().filter(|(_, total)| total.tokens > 0);
        bars.map(|(&(slot, _, model), total)| (self.edges[slot], model, total.usd.usd()))
    }

    pub(super) fn charts(&self) -> Charts {
        Charts {
            models: self.metrics(|_, model| Series::tier(model)),
            apps: self.metrics(|app, _| Series::app(app)),
        }
    }

    fn metrics(&self, series: impl Fn(&str, &str) -> Series) -> Metrics {
        Metrics {
            // A response has one model, so tokens and cost count once.
            tokens: self.chart(&series, |total| [total.tokens], false),
            cost: self.chart(&series, |total| [total.usd], false),
            requests: self.chart(&series, |total| total.messages, true),
            data: self.chart(&series, |total| total.bytes, true),
        }
    }

    /// Each series counts a message once, even when several of its models answered it. `repeated`
    /// says that a message can count for several models.
    fn chart<T, const SIDES: usize>(
        &self,
        series: &impl Fn(&str, &str) -> Series,
        value: fn(&Total) -> [T; SIDES],
        repeated: bool,
    ) -> Chart<T>
    where
        T: Copy + Default + PartialOrd + AddAssign + SubAssign,
    {
        let bars = self.edges.len() - 1;
        let any = |values: &[T; SIDES]| values.iter().any(|n| *n > T::default());
        let mut rows = BTreeMap::<Series, [Vec<T>; SIDES]>::new();
        for (&(slot, app, model), total) in &self.models {
            let value = value(total);
            if any(&value) {
                let zeros = || std::array::from_fn(|_| vec![T::default(); bars]);
                let row = rows.entry(series(app, model)).or_insert_with(zeros);
                for (side, n) in row.iter_mut().zip(value) {
                    side[slot] += n;
                }
            }
        }
        // What several series of one bar all count.
        let mut overlaps: [Vec<T>; SIDES] = std::array::from_fn(|_| vec![T::default(); bars]);
        let mut joined = BTreeSet::new();
        for (&(slot, app, models), total) in self.shared.iter().filter(|_| repeated) {
            let counts = value(total);
            if !any(&counts) {
                continue;
            }
            let mut seen = BTreeSet::new();
            for model in models {
                let key = series(app, model);
                if seen.contains(&key) {
                    if let Some(row) = rows.get_mut(&key) {
                        for (side, n) in row.iter_mut().zip(counts) {
                            side[slot] -= n;
                        }
                    }
                } else {
                    seen.insert(key);
                }
            }
            for _ in 1..seen.len() {
                for (side, n) in overlaps.iter_mut().zip(counts) {
                    side[slot] += n;
                }
            }
            joined.insert(slot);
        }
        let mut totals: [Vec<T>; SIDES] = std::array::from_fn(|_| vec![T::default(); bars]);
        for row in rows.values() {
            for (sums, values) in totals.iter_mut().zip(row) {
                for (sum, n) in sums.iter_mut().zip(values) {
                    *sum += *n;
                }
            }
        }
        for (sums, overlaps) in totals.iter_mut().zip(overlaps) {
            for (sum, n) in sums.iter_mut().zip(overlaps) {
                *sum -= n;
            }
        }
        Chart {
            series: (rows.into_iter())
                .map(|(series, values)| Row {
                    series,
                    values: values.into(),
                })
                .collect(),
            totals: totals.into(),
            joined: joined.into_iter().collect(),
        }
    }
}

#[derive(Serialize)]
pub(super) struct Charts {
    models: Metrics,
    apps: Metrics,
}

/// Requests and data have what was sent to the model, then what came from it.
#[derive(Serialize)]
struct Metrics {
    tokens: Chart<i64>,
    cost: Chart<Dollars>,
    requests: Chart<i64>,
    data: Chart<i64>,
}

/// A list for each side, with a number for each bar.
#[derive(Serialize)]
struct Chart<T> {
    series: Vec<Row<T>>,
    totals: Vec<Vec<T>>,
    /// The bars in which a message counts for several models.
    joined: Vec<usize>,
}

#[derive(Serialize)]
struct Row<T> {
    #[serde(flatten)]
    series: Series,
    values: Vec<Vec<T>>,
}
