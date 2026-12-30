//! Usage by model, split by agent, effort, project and reported ID.
mod splits;
mod unitemized;

use super::{
    Scope,
    history::week_boundaries,
    metrics::{Bucket, rank},
    parts::{Named, Point, Points, breakdown},
    pricing::{Parts, model_price},
};
use crate::{
    activity::adapters::App,
    history::store::{
        EMPTY,
        read::{Part, Selection, Snapshot},
        rollup::Sums,
    },
};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::Arc,
};

const TOP_PROJECTS: usize = 3;

/// The profile of some responses, and whether a subagent asked for them.
type Key = (u32, bool);

#[derive(Default)]
struct Row {
    stats: Bucket,
    /// The tokens by price range.
    sums: Sums,
    cost: Parts,
    priced: usize,
}
impl Row {
    /// Takes only the responses of a part. Their minutes are those of the whole part, because the
    /// sums of a quarter hour do not tell which minute had a response.
    fn add(&mut self, part: &Part, model: Option<u32>) {
        let all = part.sums;
        let sums = Sums {
            events: all.responses,
            minutes: all.minutes,
            offset: all.offset,
            span: all.span,
            responses: all.responses,
            partial: all.partial,
            unfinished: all.unfinished,
            input: all.input,
            output: all.output,
            read: all.read,
            write: all.write,
            write_1h: all.write_1h,
            total: all.total,
            tiers: all.tiers,
            ..Sums::default()
        };
        self.stats.add(
            &Part {
                sums: &sums,
                ..*part
            },
            model,
            false,
        );
        self.sums.add(&sums);
    }
    fn merge(&mut self, other: &Self) {
        self.stats.merge(&other.stats);
        self.sums.add(&other.sums);
    }
}

#[derive(Default)]
struct Found {
    points: Points,
    rows: HashMap<Key, Row>,
}

#[derive(Default)]
struct Detail {
    stats: Bucket,
    bars: Vec<Option<i64>>,
    apps: BTreeSet<&'static str>,
    /// Cost by effort, for main sessions and for subagents.
    cells: BTreeMap<(bool, Arc<str>), Parts>,
    efforts: BTreeMap<String, Bucket>,
    projects: BTreeMap<String, Bucket>,
    ids: BTreeMap<(Arc<str>, Arc<str>), usize>,
}

fn price(
    snapshot: &Snapshot,
    s: &Scope,
    chosen: &Selection,
    subagents: &HashSet<u32>,
    rows: &mut HashMap<Key, Row>,
) -> Result<()> {
    let Some(prices) = &s.prices else {
        return Ok(());
    };
    // Those whose sums cannot tell the cost, with their price.
    let mut single = HashMap::new();
    for (&key, row) in rows.iter_mut() {
        let model = snapshot.name(snapshot.profile(key.0)?.model)?;
        let Some(price) = model_price(&prices.table, &model) else {
            continue;
        };
        match price.parts_sums(&row.sums) {
            Some((cost, priced)) => (row.cost, row.priced) = (cost, priced),
            None => {
                single.insert(key, price);
            }
        }
    }
    if single.is_empty() {
        return Ok(());
    }
    type Costs = HashMap<Key, (Parts, usize)>;
    let costs = snapshot.spread_parts(&s.edges, chosen, |snapshot, costs: &mut Costs, part| {
        let key = (part.profiles[0], subagents.contains(&part.session));
        let Some(price) = single.get(&key).filter(|_| part.sums.responses > 0) else {
            return Ok(());
        };
        let (cost, priced) = costs.entry(key).or_default();
        let (parts, responses) = breakdown(snapshot, price, part)?;
        cost.add(&parts);
        *priced += responses;
        Ok(())
    })?;
    for (key, (cost, priced)) in costs.into_iter().flatten() {
        if let Some(row) = rows.get_mut(&key) {
            row.cost.add(&cost);
            row.priced += priced;
        }
    }
    Ok(())
}

/// The first record that names each model, in any range, app or project.
fn first_seen(snapshot: &Snapshot) -> Result<HashMap<u32, i64>> {
    let mut first = HashMap::new();
    snapshot.each_first(|profile, time| {
        let known = first
            .entry(snapshot.profile(profile)?.model)
            .or_insert(time);
        *known = time.min(*known);
        Ok(())
    })?;
    Ok(first)
}

/// Totals, sessions and timing follow the same rules as in History. The rows of the responses add
/// cost and the other splits.
pub(super) fn write(
    snapshot: &Snapshot,
    s: &Scope,
    chosen: &Selection,
    result: &mut Value,
) -> Result<()> {
    let subagents = snapshot.subagents()?;
    let found = snapshot.spread_parts(&s.edges, chosen, |snapshot, found: &mut Found, part| {
        found.points.add(snapshot, s, part)?;
        if part.sums.responses > 0 {
            // A response has one profile.
            let profile = part.profiles[0];
            let model = snapshot.profile(profile)?.model;
            let key = (profile, subagents.contains(&part.session));
            let row = found.rows.entry(key).or_default();
            row.add(part, (model != EMPTY).then_some(model));
        }
        Ok(())
    })?;
    let Found { points, mut rows } = found.into_iter().fold(Found::default(), |mut all, part| {
        all.points.merge(part.points);
        for (key, row) in part.rows {
            all.rows.entry(key).or_default().merge(&row);
        }
        all
    });
    price(snapshot, s, chosen, &subagents, &mut rows)?;

    let slots = points.list(s);
    let mut all = Point::default();
    for slot in &slots {
        all.merge(slot);
    }
    let (mut details, total, claude) = details(snapshot, rows)?;
    let cuts = if s.calendar_weeks {
        week_boundaries(&s.edges)?
    } else {
        (0..slots.len())
            .step_by(s.bar)
            .chain([slots.len()])
            .collect()
    };
    for (i, &[start, end]) in cuts.array_windows().enumerate() {
        for slot in &slots[start..end] {
            for (name, stats) in &slot.plot.models {
                if let Some((_, detail)) = details.get_mut(name.as_str())
                    && let Some(tokens) = stats.tokens
                {
                    detail.bars.resize(i + 1, None);
                    *detail.bars[i].get_or_insert(0) += tokens;
                }
            }
        }
    }
    let bars = cuts.len() - 1;
    let first = first_seen(snapshot)?;
    let Point {
        plot: mut all,
        shared,
    } = all;
    all.stats.estimate = total.estimate;
    result["total"] = all.stats.value();
    result["threadCount"] = json!(all.stats.threads.len());
    result["shared"] = shared.value();
    result["unitemized"] = unitemized::value(snapshot, s, claude, &cuts)?;
    result["modelUsage"] = details
        .into_iter()
        .map(|(name, (model, mut detail))| {
            let mut stats = all.models.remove(&*name).unwrap_or_default();
            stats.estimate = detail.stats.estimate.take();
            detail.bars.resize(bars, None);
            detail.value(&name, first.get(&model), &stats)
        })
        .collect();
    Ok(())
}

type Details = BTreeMap<Arc<str>, (u32, Detail)>;

fn details(snapshot: &Snapshot, rows: HashMap<Key, Row>) -> Result<(Details, Bucket, f64)> {
    let mut total = Bucket::default();
    let mut claude = 0.;
    let mut details = Details::new();
    for ((id, subagent), mut row) in rows {
        let profile = snapshot.profile(id)?;
        if row.priced > 0 {
            let estimate = row.cost.estimate(row.priced);
            row.stats.estimate.get_or_insert_default().add(estimate);
        }
        let name = |id| snapshot.name(id);
        let (_, detail) = details
            .entry(name(profile.model)?)
            .or_insert_with(|| (profile.model, Detail::default()));
        let effort = name(profile.effort)?;
        if row.cost.usd() > 0. {
            let cell = (subagent, effort.clone());
            detail.cells.entry(cell).or_default().add(&row.cost);
        }
        let project = name(profile.project)?.to_string();
        for sum in [
            &mut total,
            &mut detail.stats,
            detail.efforts.entry(effort.to_string()).or_default(),
            detail.projects.entry(project).or_default(),
        ] {
            sum.merge(&row.stats);
        }
        let ids = (name(profile.requested)?, name(profile.returned)?);
        *detail.ids.entry(ids).or_default() += row.stats.responses;
        let app = App::from_number(profile.app).context("Unknown app")?;
        detail.apps.insert(app.label());
        // Only these stand beside the totals of Claude Code.
        if app == App::Claude {
            claude += row.cost.usd();
        }
    }
    Ok((details, total, claude))
}

impl Detail {
    fn value(self, name: &str, first: Option<&i64>, stats: &Bucket) -> Value {
        let (identity, ids) = splits::identity(&self.ids);
        let mut projects: Vec<_> = self.projects.into_iter().collect();
        projects.sort_by_key(|(_, stats)| std::cmp::Reverse(stats.tokens));
        projects.truncate(TOP_PROJECTS);
        json!({"name":name,"firstSeen":first,"stats":stats.value(),"bars":self.bars,"apps":self.apps,
                "matrix":splits::matrix(&self.cells),"efforts":splits::efforts(self.efforts),
                "projects":rank(projects),"identity":identity,"ids":ids})
    }
}

/// The session chart already visits exactly the matching calls, including search and content
/// filters. Keep their charges here instead of asking for a second, unfiltered Model report.
#[derive(Default)]
pub(super) struct SessionModels {
    rows: HashMap<Key, Row>,
    /// By session and quarter hour. Bars, segments and events that count toward other profiles in
    /// between split a quarter hour of this computer, while another computer sends it whole. Joined
    /// again, its minutes are the same on both.
    slots: HashMap<(u32, i64, Key), Sums>,
}

impl SessionModels {
    /// Adds a part with one profile, with or without a response.
    pub(super) fn add(&mut self, part: &Part, named: &Named, subagent: bool) {
        let key = (part.profiles[0], subagent);
        let slot = self.slots.entry((part.session, part.slot, key));
        slot.or_default().add(part.sums);
        if let Some((charge, count)) = named.charge {
            let row = self.rows.entry(key).or_default();
            row.cost.add(&charge);
            row.priced += count;
        }
    }

    /// `subagents` are the models of the parts below the main agent of a family.
    pub(super) fn value(
        mut self,
        snapshot: &Snapshot,
        models: &BTreeMap<String, Bucket>,
        subagents: Option<&BTreeMap<String, Bucket>>,
    ) -> Result<Value> {
        for ((session, slot, key), sums) in &self.slots {
            if sums.responses == 0 {
                continue;
            }
            let part = Part {
                session: *session,
                slot: *slot,
                profiles: &[key.0],
                sums,
                responses: None,
            };
            let model = snapshot.profile(key.0)?.model;
            let row = self.rows.entry(*key).or_default();
            row.add(&part, (model != EMPTY).then_some(model));
        }
        let (details, _, _) = details(snapshot, self.rows)?;
        Ok(details
            .into_iter()
            .map(|(name, (_, detail))| {
                let mut value = detail.value(&name, None, &models[&*name]);
                let below = subagents.and_then(|models| models.get(&*name));
                value["subagentStats"] = below.map_or(Value::Null, Bucket::value);
                value
            })
            .collect())
    }
}
