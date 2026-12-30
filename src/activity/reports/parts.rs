//! Adds parts of the event store to the buckets of a report. The rules for parts are in the header
//! of `store::read`.
use super::{
    Scope,
    metrics::{Bucket, PlotBucket},
    pricing::{Estimate, ModelPrice, Parts, model_price},
};
use crate::{
    activity::adapters::App,
    history::store::{
        EMPTY,
        read::{Part, Snapshot},
    },
};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, btree_map::Entry},
    sync::Arc,
};

pub(super) type Prices = HashMap<String, ModelPrice>;

/// Models by number, each once. The unnamed one has the number `EMPTY`.
pub(super) type Models = Vec<(u32, Arc<str>)>;

pub(super) fn models(snapshot: &Snapshot, profiles: &[u32]) -> Result<(&'static str, Models)> {
    let mut app = 0;
    let mut models = Vec::with_capacity(profiles.len());
    for &profile in profiles {
        let profile = snapshot.profile(profile)?;
        app = profile.app;
        if models.iter().all(|(id, _)| *id != profile.model) {
            models.push((profile.model, snapshot.name(profile.model)?));
        }
    }
    let app = App::from_number(app).context("Unknown app")?.label();
    Ok((app, models))
}

/// What the responses of a part cost at the price of their model, for those that it fits.
pub(super) fn cost(snapshot: &Snapshot, price: &ModelPrice, part: &Part) -> Result<Estimate> {
    let (parts, priced) = breakdown(snapshot, price, part)?;
    Ok(parts.estimate(priced))
}

/// Split the same charge by token type. Some rates require the individual responses.
pub(super) fn breakdown(
    snapshot: &Snapshot,
    price: &ModelPrice,
    part: &Part,
) -> Result<(Parts, usize)> {
    if let Some(total) = price.parts_sums(part.sums) {
        return Ok(total);
    }
    let mut total = Parts::default();
    let mut priced = 0;
    snapshot.usages(part, |usage| {
        if let Some(cost) = price.parts(usage) {
            total.add(&cost);
            priced += 1;
        }
    })?;
    Ok((total, priced))
}

pub(super) struct Named<'a> {
    part: &'a Part<'a>,
    app: &'static str,
    pub(super) models: Models,
    pub(super) charge: Option<(Parts, usize)>,
}

impl<'a> Named<'a> {
    pub(super) fn new(
        snapshot: &Snapshot,
        prices: Option<&Prices>,
        part: &'a Part<'a>,
    ) -> Result<Self> {
        let (app, models) = models(snapshot, part.profiles)?;
        // A response has one profile, and so one model.
        let charge = prices
            .filter(|_| part.sums.responses > 0)
            .and_then(|prices| model_price(prices, &models[0].1))
            .map(|price| breakdown(snapshot, price, part))
            .transpose()?
            .filter(|(_, priced)| *priced > 0);
        Ok(Self {
            part,
            app,
            models,
            charge,
        })
    }

    pub(super) fn estimate(&self) -> Option<Estimate> {
        self.charge.map(|(parts, priced)| parts.estimate(priced))
    }

    pub(super) fn add(&self, bucket: &mut Bucket) {
        self.add_split(bucket, 1);
    }

    /// Adds the part to one of `count` buckets that it counts for.
    pub(super) fn add_split(&self, bucket: &mut Bucket, count: usize) {
        let models = self.models.iter().map(|(id, _)| *id);
        self.put(bucket, models.filter(|id| *id != EMPTY), count == 1);
    }

    fn put(&self, bucket: &mut Bucket, models: impl IntoIterator<Item = u32>, timed: bool) {
        bucket.add(self.part, models, timed);
        if let Some(cost) = self.estimate() {
            bucket.estimate.get_or_insert_default().add(cost);
        }
    }

    pub(super) fn split(
        &self,
        apps: &mut BTreeMap<String, Bucket>,
        models: &mut BTreeMap<String, Bucket>,
    ) {
        self.add(row(apps, self.app));
        self.split_models(models);
    }

    pub(super) fn split_models(&self, models: &mut BTreeMap<String, Bucket>) {
        let timed = self.models.len() == 1;
        for (id, name) in &self.models {
            let id = (*id != EMPTY).then_some(*id);
            self.put(row(models, name), id, timed);
        }
    }

    pub(super) fn plot(&self, point: &mut Point) {
        self.add(&mut point.plot.stats);
        self.split(&mut point.plot.apps, &mut point.plot.models);
        point.shared.add(self);
    }
}

/// Like `entry`, without a new text for a name that is already there. Long ranges have many parts.
fn row<'a>(rows: &'a mut BTreeMap<String, Bucket>, name: &str) -> &'a mut Bucket {
    if !rows.contains_key(name) {
        rows.insert(name.to_owned(), Bucket::default());
    }
    rows.get_mut(name).expect("inserted above")
}

/// One interval of a chart.
#[derive(Default)]
pub(super) struct Point {
    pub(super) plot: PlotBucket,
    pub(super) shared: Shared,
}
impl Point {
    pub(super) fn merge(&mut self, other: &Self) {
        self.plot.merge(&other.plot);
        self.shared.merge(&other.shared);
    }
    /// What was reached at the end of `day`, for the apps and models of that day. The others keep
    /// their last value.
    pub(super) fn cumulative_groups(&self, start: i64, day: &Self) -> Value {
        let mut value = self.plot.cumulative_groups(start, &day.plot);
        value["shared"] = self.shared.of(&day.shared).value();
        value
    }
    /// The interval as the page reads it. `running` turns the totals into cumulative ones.
    pub(super) fn value(self, start: i64, end: i64, running: Option<&mut Bucket>) -> Value {
        let mut value = self.plot.summarize().point(start, end, running);
        value["shared"] = self.shared.value();
        value
    }
}

/// The intervals with events, by position. Threads fill some each and join them.
#[derive(Default)]
pub(super) struct Points(BTreeMap<usize, Point>);
impl Points {
    pub(super) fn add(&mut self, snapshot: &Snapshot, s: &Scope, part: &Part) -> Result<()> {
        // Parts never reach across an edge.
        let place = s.edges.partition_point(|&edge| edge <= part.first()) - 1;
        let point = self.0.entry(place).or_default();
        Named::new(snapshot, None, part)?.plot(point);
        Ok(())
    }

    pub(super) fn merge(&mut self, other: Self) {
        for (place, point) in other.0 {
            match self.0.entry(place) {
                Entry::Vacant(entry) => {
                    entry.insert(point);
                }
                Entry::Occupied(mut entry) => entry.get_mut().merge(&point),
            }
        }
    }

    pub(super) fn list(mut self, s: &Scope) -> Vec<Point> {
        (0..s.edges.len() - 1)
            .map(|place| self.0.remove(&place).unwrap_or_default())
            .collect()
    }
}

/// Messages and bytes, each sent and received.
type Counts = [[i64; 2]; 2];

/// What counts for several models, because the turn used all of them: messages, and the bytes of all
/// such events. A page that joins some of these models subtracts what they share.
#[derive(Default)]
pub(super) struct Shared(BTreeMap<Vec<Arc<str>>, Counts>);
impl Shared {
    pub(super) fn add(&mut self, named: &Named) {
        if named.models.len() < 2 {
            return;
        }
        let names = named.models.iter().filter(|(id, _)| *id != EMPTY);
        let mut names: Vec<_> = names.map(|(_, name)| name.clone()).collect();
        let sums = named.part.sums;
        let counts = [sums.messages, [sums.sent, sums.received()]];
        if names.len() > 1 && counts != Counts::default() {
            names.sort();
            self.put(names, counts);
        }
    }
    fn put(&mut self, models: Vec<Arc<str>>, counts: Counts) {
        let known = self.0.entry(models).or_default();
        for (sum, n) in known.iter_mut().flatten().zip(counts.as_flattened()) {
            *sum += n;
        }
    }
    pub(super) fn merge(&mut self, other: &Self) {
        for (models, counts) in &other.0 {
            self.put(models.clone(), *counts);
        }
    }
    pub(super) fn bytes(&self) -> impl Iterator<Item = (&[Arc<str>], i64)> {
        let groups = self.0.iter();
        groups.map(|(models, [_, bytes])| (models.as_slice(), bytes.iter().sum()))
    }
    /// Only the groups of models that `other` has too.
    fn of(&self, other: &Self) -> Self {
        let groups = other
            .0
            .keys()
            .filter_map(|models| self.0.get_key_value(models));
        Self(
            groups
                .map(|(models, counts)| (models.clone(), *counts))
                .collect(),
        )
    }
    pub(super) fn value(&self) -> Value {
        let row = |(models, [messages, bytes]): (&Vec<Arc<str>>, &Counts)| {
            let models: Vec<&str> = models.iter().map(|name| &**name).collect();
            json!({"models": models, "messages": messages, "bytes": bytes})
        };
        self.0.iter().map(row).collect()
    }
}
