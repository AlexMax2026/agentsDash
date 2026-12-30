//! What Claude Code counted in its runs beyond the responses in its logs, see `totals`. It stands
//! beside the totals of the Model page and is in none of them.
use super::super::{
    Scope,
    pricing::{Parts, SEARCH, model_price},
};
use crate::{
    activity::{
        adapters::{App, Used, plain_model},
        totals,
    },
    history::store::read::Snapshot,
};
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

/// Null when there is none in the scope. `itemized` is the cost of the responses of Claude Code in it.
pub(super) fn value(
    snapshot: &Snapshot,
    s: &Scope,
    itemized: f64,
    cuts: &[usize],
) -> Result<Value> {
    if !s.app.is_empty() && s.app != App::Claude.label() {
        return Ok(Value::Null);
    }
    let intervals = s.edges.len() - 1;
    let range = [s.edges[0], s.edges[intervals]];
    let Some(found) = totals::history::unitemized(snapshot, range)? else {
        return Ok(Value::Null);
    };
    let model = plain_model(&s.model);
    let mut runs = HashSet::new();
    let mut bars = vec![0; cuts.len() - 1];
    let mut models = BTreeMap::<String, Used>::new();
    for piece in found.pieces {
        let chosen = (s.project.is_empty() || piece.project == s.project)
            && (model.is_empty() || piece.model == model);
        if !chosen {
            continue;
        }
        // A run counts when it ends.
        let bar = cuts.partition_point(|&i| s.edges[i] <= piece.time) - 1;
        bars[bar] += piece.used.tokens();
        runs.insert(piece.run);
        models.entry(piece.model).or_default().add(&piece.used);
    }
    if runs.is_empty() {
        return Ok(Value::Null);
    }
    let (mut all, mut cost, mut web) = (Used::default(), Parts::default(), 0.);
    let mut rows = Vec::new();
    for (name, used) in models {
        let used = used.positive();
        let price = s
            .prices
            .as_ref()
            .and_then(|all| model_price(&all.table, &name));
        all.add(&used);
        let usd = price
            .and_then(|price| price.parts_used(&used))
            .map(|parts| {
                let searches = used.searches as f64 * SEARCH;
                cost.add(&parts);
                web += searches;
                parts.usd() + searches
            });
        rows.push((name, used.tokens(), usd));
    }
    let usd = rows.iter().filter_map(|row| row.2).reduce(|a, b| a + b);
    // Models without a price come last.
    rows.sort_by(|a, b| {
        let (a, b) = ((a.2.unwrap_or(-1.), a.1), (b.2.unwrap_or(-1.), b.1));
        b.0.total_cmp(&a.0).then(b.1.cmp(&a.1))
    });
    let rows: Vec<_> = rows
        .into_iter()
        .map(|(name, tokens, usd)| json!({"name":name,"tokens":tokens,"usd":usd}))
        .collect();
    Ok(json!({
        "since":found.since,"runs":runs.len(),"itemized":itemized,
        "searches":all.searches,"searchUsd":web,"usd":usd,
        "tokens":{"read":all.read,"write":all.write,"output":all.output,"new":all.input},
        "cost":{"read":cost.read,"write":cost.write,"output":cost.output,"new":cost.new},
        "bars":bars,"models":rows
    }))
}
