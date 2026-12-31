//! Prepare the eight toolbar choices from one read. Shared prompts count once in the
//! total and once per distinct tier, even if two versions of a tier answered.
use super::{Groups, OverviewScope, Total, Trends, pace};
use crate::activity::model::Series;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

type Amount = fn(&Total) -> f64;
const METRICS: [(&str, Amount); 4] = [
    ("tokens", |t| t.tokens as f64),
    ("cost", |t| t.usd.usd()),
    ("requests", |t| t.messages.iter().sum::<i64>() as f64),
    ("data", |t| t.bytes.iter().sum::<i64>() as f64),
];

#[derive(Serialize)]
pub(super) struct Focus {
    pace: pace::Pace,
    ranges: Vec<Distribution>,
}

#[derive(Serialize)]
struct Distribution {
    amount: f64,
    trend: Vec<f64>,
    tiers: Vec<Band>,
}

#[derive(Serialize)]
struct Band {
    #[serde(flatten)]
    series: Series,
    model: String,
    amount: f64,
    share: f64,
}

pub(super) fn choices(
    scope: &OverviewScope,
    history: &Groups,
    minutes: &Groups,
    seen: i64,
) -> BTreeMap<&'static str, BTreeMap<&'static str, Focus>> {
    [("models", false), ("apps", true)]
        .into_iter()
        .map(|(key, apps)| {
            let metrics = METRICS
                .into_iter()
                .map(|(name, value)| {
                    let ranges = scope
                        .ranges
                        .iter()
                        .map(|&from| distribution(scope, history, from, apps, value))
                        .collect();
                    let pace = pace::grouped(minutes, seen, apps, value);
                    (name, Focus { pace, ranges })
                })
                .collect();
            (key, metrics)
        })
        .collect()
}

fn distribution(
    scope: &OverviewScope,
    history: &Groups,
    from: i64,
    apps: bool,
    value: Amount,
) -> Distribution {
    let grid = Trends::new(scope, from);
    let mut trend = vec![0.; grid.tokens.len()];
    let mut amount = 0.;
    let mut bands = BTreeMap::<Series, f64>::new();
    let mut versions = BTreeMap::<&str, f64>::new();
    for group in &history.list {
        let mut subtotal = 0.;
        for (&at, total) in history.cuts.iter().zip(&group.totals) {
            if at < from {
                continue;
            }
            let n = value(total);
            subtotal += n;
            if let Some(slot) = grid.slot(at) {
                trend[slot] += n;
            }
        }
        if subtotal == 0. {
            continue;
        }
        amount += subtotal;
        if apps {
            *bands.entry(Series::app(group.app)).or_default() += subtotal;
        } else {
            let mut seen = BTreeSet::new();
            for model in &group.models {
                *versions.entry(model).or_default() += subtotal;
                let tier = Series::tier(model);
                if seen.insert(tier.clone()) {
                    *bands.entry(tier).or_default() += subtotal;
                }
            }
        }
    }
    let mut best = BTreeMap::new();
    for (id, count) in versions {
        let candidate = best.entry(Series::tier(id)).or_insert((id, count));
        if count > candidate.1 {
            *candidate = (id, count);
        }
    }
    let mut tiers: Vec<_> = bands
        .into_iter()
        .map(|(series, n)| Band {
            model: best.get(&series).map_or(&*series.name, |v| v.0).to_owned(),
            series,
            amount: n,
            share: n / amount,
        })
        .collect();
    tiers.sort_by(|a, b| {
        b.amount
            .total_cmp(&a.amount)
            .then_with(|| a.series.name.cmp(&b.series.name))
    });
    Distribution {
        amount,
        trend,
        tiers,
    }
}
