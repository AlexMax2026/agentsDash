//! What the Model page shows of one model besides its totals: its efforts, its cost by agent, effort
//! and token type, and whether the requested and the returned IDs match.
use super::super::{
    metrics::Bucket,
    pricing::{Dollars, Parts},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

const LEVELS: [&str; 7] = ["minimal", "low", "medium", "high", "xhigh", "max", "ultra"];
/// The levels that have a column in the cost table.
const COLUMNS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// The efforts with responses, from low to high. An unreported effort comes last.
pub(super) fn efforts(efforts: BTreeMap<String, Bucket>) -> Vec<Value> {
    let total = efforts.values().map(|stats| stats.responses).sum::<usize>();
    let place = |level: &str| LEVELS.iter().position(|known| *known == level);
    let mut used: Vec<_> = (efforts.into_iter())
        .filter(|(_, stats)| stats.responses > 0)
        .collect();
    used.sort_by_key(|(level, _)| match level.is_empty() {
        true => LEVELS.len() + 1,
        false => place(level).unwrap_or(LEVELS.len()),
    });
    used.into_iter()
        .map(|(level, stats)| {
            // Shade 0 is the empty chart color. Real levels use the six shades of the model's hue.
            let shade = place(&level).map_or(if level.is_empty() { 0 } else { 6 }, |at| at.max(1));
            let share = stats.responses as f64 / total as f64;
            json!({"name": level, "stats": stats.value(), "share": share, "shade": shade})
        })
        .collect()
}

/// Dollars by the columns of the cost table, from the cost of main sessions and of subagents at
/// each effort. Every group adds up to the whole cost, except for efforts that have no column.
pub(super) fn matrix(cells: &BTreeMap<(bool, Arc<str>), Parts>) -> Value {
    let sum = |usd: &dyn Fn(bool, &str, &Parts) -> Dollars| {
        let cells = cells.iter();
        cells.fold(Dollars::default(), |sum, ((subagent, effort), parts)| {
            sum + usd(*subagent, effort, parts)
        })
    };
    let agents = [false, true].map(|wanted| {
        sum(&|subagent, _, parts| {
            if subagent == wanted {
                parts.total()
            } else {
                Dollars::default()
            }
        })
    });
    let efforts = COLUMNS.map(|wanted| {
        sum(&|_, effort, parts| {
            if effort == wanted {
                parts.total()
            } else {
                Dollars::default()
            }
        })
    });
    let tokens = [
        sum(&|_, _, parts| parts.read),
        sum(&|_, _, parts| parts.write),
        sum(&|_, _, parts| parts.output),
        sum(&|_, _, parts| parts.new),
    ];
    json!({"agents": agents, "efforts": efforts, "tokens": tokens})
}

/// `ids` has the responses by the requested and the returned ID. Only those that name both can tell
/// whether they match. Returns the verdict and the pairs that the note on it names: those that
/// differ, or all of them when none does.
pub(super) fn identity(ids: &BTreeMap<(Arc<str>, Arc<str>), usize>) -> (&'static str, Vec<Value>) {
    let paired = (ids.iter())
        .filter(|((requested, returned), _)| !requested.is_empty() && !returned.is_empty());
    let differs = paired.clone().any(|((a, b), _)| a != b);
    let named: Vec<_> = paired
        .filter(|((a, b), _)| !differs || a != b)
        .map(|((requested, returned), responses)| {
            json!({"requested": &**requested, "returned": &**returned, "responses": responses})
        })
        .collect();
    let verdict = match differs {
        true => "different",
        false if named.is_empty() => "unconfirmed",
        false => "same",
    };
    (verdict, named)
}
