//! Token use by model tier in one range, largest first.
use crate::activity::model::{Series, Tone};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub(super) struct Tier {
    name: String,
    /// The version with the most tokens in this tier.
    model: String,
    tone: Tone,
    tokens: i64,
    /// Actual fraction of all tokens, independent of how the bar is drawn.
    share: f64,
}

pub(super) fn tiers(models: &BTreeMap<&str, i64>) -> Vec<Tier> {
    let total: i64 = models.values().sum();
    if total == 0 {
        return Vec::new();
    }
    // Model IDs are sorted, so the first ID wins a tie between versions.
    let mut tiers = BTreeMap::<String, (i64, &str, Tone, i64)>::new();
    for (&model, &tokens) in models {
        if tokens == 0 {
            continue;
        }
        let series = Series::tier(model);
        let tier = tiers
            .entry(series.name)
            .or_insert((0, model, series.tone, tokens));
        tier.0 += tokens;
        if tokens > tier.3 {
            (tier.1, tier.2, tier.3) = (model, series.tone, tokens);
        }
    }
    let mut tiers: Vec<_> = tiers
        .into_iter()
        .map(|(name, (tokens, model, tone, _))| Tier {
            name,
            model: model.to_owned(),
            tone,
            tokens,
            share: tokens as f64 / total as f64,
        })
        .collect();
    tiers.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.name.cmp(&b.name)));
    tiers
}
