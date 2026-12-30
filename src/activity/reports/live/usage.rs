//! What all sessions used in the time shown, in tokens and in estimated dollars.
use super::total::Total;
use crate::activity::model::{Model, Series, Tone};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::AddAssign,
};

/// What is usual on a time axis of one length, as `live-usual` measured it: one column and all of
/// them together.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Levels {
    pub tokens: Option<[f64; 2]>,
    pub usd: Option<[f64; 2]>,
}

#[derive(Serialize)]
pub(super) struct Usage {
    /// What one column covers, in milliseconds.
    step: i64,
    tokens: Amounts<i64>,
    /// None without prices.
    cost: Option<Amounts<f64>>,
}

#[derive(Serialize)]
struct Amounts<T> {
    total: T,
    usual: Option<Level<T>>,
    /// The most that one session has used since it started.
    largest: T,
    /// Responses that used tokens but have no price.
    unpriced: usize,
    /// The top of the chart.
    top: f64,
    /// Every model on the axis, in the order of their hues. The parts name them by their place here.
    models: Vec<Used<T>>,
    columns: Vec<Column<T>>,
}

#[derive(Serialize)]
struct Level<T> {
    column: T,
    total: T,
}

#[derive(Serialize)]
struct Used<T> {
    name: String,
    tone: Tone,
    total: T,
}

#[derive(Serialize)]
struct Column<T> {
    start: i64,
    total: T,
    parts: Vec<(usize, T)>,
}

trait Amount: Copy + Default + PartialOrd + AddAssign + Serialize {
    const DOLLARS: bool;
    /// The least that the top of the chart stands for.
    const LEAST: f64;
    fn of(total: &Total) -> Self;
    fn level(value: f64) -> Self;
    fn float(self) -> f64;
}
impl Amount for i64 {
    const DOLLARS: bool = false;
    const LEAST: f64 = 1.;
    fn of(total: &Total) -> Self {
        total.tokens
    }
    fn level(value: f64) -> Self {
        value as i64
    }
    fn float(self) -> f64 {
        self as f64
    }
}
impl Amount for f64 {
    const DOLLARS: bool = true;
    const LEAST: f64 = 0.01;
    fn of(total: &Total) -> Self {
        total.usd
    }
    fn level(value: f64) -> Self {
        value
    }
    fn float(self) -> f64 {
        self
    }
}

/// Unlike `Iterator::sum`, nothing adds up to a positive zero.
fn sum<T: Amount>(values: impl Iterator<Item = T>) -> T {
    values.fold(T::default(), |mut sum, value| {
        sum += value;
        sum
    })
}

/// `columns` has what each model used by the number of its column, `sessions` what each listed
/// session has used since it started.
pub(super) fn usage(
    columns: &BTreeMap<(i64, usize), Total>,
    names: &[String],
    sessions: &[Total],
    levels: Option<&Levels>,
    step: i64,
    priced: bool,
) -> Usage {
    let used: BTreeSet<_> = columns.keys().map(|&(_, model)| model).collect();
    // A series of each model's own name gives the order.
    let mut models: Vec<_> = (used.into_iter())
        .map(|model| {
            let name = names[model].clone();
            let tone = Model::of(&name).tone;
            let series = Series {
                name,
                tone,
                family: None,
            };
            (series, model)
        })
        .collect();
    models.sort();
    Usage {
        step,
        tokens: amounts(
            columns,
            &models,
            sessions,
            levels.and_then(|levels| levels.tokens),
            step,
        ),
        cost: priced.then(|| {
            let usual = levels.and_then(|levels| levels.usd);
            amounts(columns, &models, sessions, usual, step)
        }),
    }
}

fn amounts<T: Amount>(
    columns: &BTreeMap<(i64, usize), Total>,
    models: &[(Series, usize)],
    sessions: &[Total],
    usual: Option<[f64; 2]>,
    step: i64,
) -> Amounts<T> {
    let place: BTreeMap<_, _> = (models.iter().enumerate())
        .map(|(place, (_, model))| (*model, place))
        .collect();
    let mut totals = vec![T::default(); models.len()];
    let mut unpriced = 0;
    // By the number of the column. One without any amount stays, with no parts.
    let mut bars = BTreeMap::<i64, Vec<(usize, T)>>::new();
    for (&(at, model), total) in columns {
        let parts = bars.entry(at).or_default();
        if T::DOLLARS {
            unpriced += total.unpriced;
        }
        let value = T::of(total);
        if value > T::default() {
            parts.push((place[&model], value));
            totals[place[&model]] += value;
        }
    }
    let columns: Vec<_> = (bars.into_iter())
        .map(|(at, mut parts)| {
            parts.sort_by_key(|(place, _)| *place);
            Column {
                start: at * step,
                total: sum(parts.iter().map(|(_, value)| *value)),
                parts,
            }
        })
        .collect();
    let largest =
        sessions.iter().map(T::of).fold(
            T::default(),
            |most, value| {
                if value > most { value } else { most }
            },
        );
    let peak = columns.iter().map(|column| column.total.float());
    let top = peak.fold(T::LEAST, f64::max);
    Amounts {
        total: sum(totals.iter().copied()),
        usual: usual.map(|[column, total]| Level {
            column: T::level(column),
            total: T::level(total),
        }),
        largest,
        unpriced,
        top: top.max(1.6 * usual.map_or(0., |[column, _]| column)),
        models: (models.iter().zip(totals))
            .map(|((series, _), total)| Used {
                name: series.name.clone(),
                tone: series.tone,
                total,
            })
            .collect(),
        columns,
    }
}
