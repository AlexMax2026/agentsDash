//! Activity per minute of each model over the last hour. Each point is the average of two minutes.
use crate::activity::model::{Model, Series};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const POINTS: usize = 60;
const MINUTE: i64 = 60_000;

#[derive(Serialize)]
pub(super) struct Pace {
    start: i64,
    /// Largest first. A line that never leaves the baseline is left out.
    lines: Vec<Line>,
    totals: Vec<f64>,
    /// The highest point of any line. None without usage.
    peak: Option<Peak>,
    /// Points after this one are unknown.
    known: usize,
}

#[derive(Serialize)]
struct Line {
    model: String,
    #[serde(flatten)]
    series: Series,
    values: Vec<f64>,
}

#[derive(Serialize)]
struct Peak {
    point: usize,
    value: f64,
}

/// `minutes` holds the tokens of each model in the minutes from `start` on, one more than there are
/// points. Nothing is known after `seen`.
pub(super) fn pace(start: i64, seen: i64, minutes: &BTreeMap<String, Vec<i64>>) -> Pace {
    let lines: Vec<_> = minutes
        .iter()
        .filter(|(_, counts)| counts.iter().any(|&n| n > 0))
        .map(|(id, counts)| {
            let model = Model::of(id);
            Line {
                model: id.clone(),
                series: Series {
                    name: model.short,
                    tone: model.tone,
                    family: model.family,
                },
                values: counts
                    .windows(2)
                    .map(|pair| (pair[0] + pair[1]) as f64 / 2.)
                    .collect(),
            }
        })
        .collect();
    let totals = (0..POINTS)
        .map(|i| lines.iter().fold(0., |sum, line| sum + line.values[i]))
        .collect();
    finish(start, seen, lines, totals)
}

pub(super) fn grouped(
    groups: &super::Groups,
    seen: i64,
    apps: bool,
    value: fn(&super::Total) -> f64,
) -> Pace {
    let mut rows = BTreeMap::<Series, Vec<f64>>::new();
    let mut totals = vec![0.; POINTS];
    for group in &groups.list {
        // One prompt can have responses from several versions of the same tier.
        let series = if apps {
            BTreeSet::from([Series::app(group.app)])
        } else {
            group
                .models
                .iter()
                .map(|model| Series::tier(model))
                .collect()
        };
        let rates = group
            .totals
            .windows(2)
            .map(|pair| (value(&pair[0]) + value(&pair[1])) / 2.)
            .collect::<Vec<_>>();
        for (total, rate) in totals.iter_mut().zip(&rates) {
            *total += rate;
        }
        for key in series {
            let line = rows.entry(key).or_insert_with(|| vec![0.; POINTS]);
            for (point, rate) in line.iter_mut().zip(&rates) {
                *point += rate;
            }
        }
    }
    let lines = rows
        .into_iter()
        .filter(|(_, values)| values.iter().any(|&v| v > 0.))
        .map(|(series, values)| Line {
            model: series.name.clone(),
            series,
            values,
        })
        .collect();
    finish(groups.cuts[0], seen, lines, totals)
}

fn finish(start: i64, seen: i64, mut lines: Vec<Line>, totals: Vec<f64>) -> Pace {
    let known = ((seen - start) / MINUTE - 1).clamp(0, POINTS as i64) as usize;
    let sum = |line: &Line| line.values[..known].iter().sum::<f64>();
    lines.sort_by(|a, b| (sum(b).total_cmp(&sum(a))).then_with(|| a.model.cmp(&b.model)));
    let peak = lines
        .iter()
        .flat_map(|line| line.values[..known].iter().copied().enumerate())
        .filter(|&(_, value)| value > 0.)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(point, value)| Peak { point, value });
    Pace {
        start,
        lines,
        totals,
        peak,
        known,
    }
}
