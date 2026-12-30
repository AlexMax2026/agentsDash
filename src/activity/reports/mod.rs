//! The pages of the app over the event store in `history::store`. Calendar boundaries come from the
//! display calendar, so that local days of 23 or 25 hours remain distinct.
//!
//! ```text
//! Scope -> Snapshot --parts-------------> Report -> JSON     totals, bars, sessions, evidence
//!                   `-requests::visit --'   |                a search, a content filter, requests
//!                                           `-> the rows of one page: last event, status
//! ```
//!
//! `live` rebuilds whole sessions from their events and reads the ends of their logs.
//! `sessions::detail` reads the whole of one session, and `sessions::source` checks a line of a log
//! before anything of it is shown.
mod annual;
pub use annual::annual;
mod catalog;
pub(crate) mod coverage;
mod events;
mod history;
pub mod interval;
mod live;
pub(crate) use live::{codex_names, history_hints};
mod metrics;
mod model;
mod overview;
mod parts;
mod pricing;
mod requests;
mod sessions;
mod spent;
mod status;
pub(crate) mod words;
mod work;
pub use catalog::catalog;
pub use history::charts::wire as wire_charts;
pub(crate) use live::{Computer as LiveComputer, Now, Record, States, Status, behind, island};
pub use live::{Known, LiveScope, Usual, UsualScope, live, usual};
pub use overview::{OverviewScope, menu_summary, overview};
pub use pricing::{ModelPrice, Rates};
pub use sessions::SessionOrder;
pub use sessions::detail::detail;
pub use sessions::records::export;
pub use sessions::trail::{EventName, Trace, inspect, trail};
pub use spent::{Amount, Family, Spent};
use status::sources;
pub use status::{compared_elsewhere, status};
pub use work::{WorkScope, work};

use super::adapters::{APPS, App};
use crate::{
    history::{
        service,
        store::{
            DAY, EMPTY, TURN,
            read::{Computer, Filter, Labels, Part, Query, Reach, Selection, Snapshot, evidence},
        },
    },
    infra::{now, paths::Paths},
};
use anyhow::{Context, Result, ensure};
use events::Search;
use metrics::{Bucket, rank};
use parts::{Named, Point, Shared};
use requests::{Key, Requests};
use serde::{Deserialize, Deserializer, de::Error};
use serde_json::{Value, json};
use sessions::{Row, SessionPage, records};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scope {
    pub prices: Option<Prices>,
    /// The caller adds numbers of its own to the total, so even an unchanged answer has it.
    #[serde(skip)]
    pub with_total: bool,
    #[serde(skip)]
    pub states: Arc<States>,
    pub history: String,
    /// A History range has the charts of the page instead of its running totals.
    pub charts: bool,
    pub revision: String,
    pub edges: Vec<i64>,
    /// How many intervals one bar of a model report covers.
    pub bar: usize,
    /// Group a model report's local days by week instead of a fixed interval count.
    #[serde(rename = "calendarWeeks")]
    pub calendar_weeks: bool,
    pub trailing_ms: Option<i64>,
    pub context: Option<[i64; 2]>,
    /// Whose statistics: empty for all computers, "here" for this one, or an identifier.
    pub computer: String,
    pub app: String,
    pub project: String,
    pub model: String,
    pub window: String,
    pub content: String,
    pub direction: String,
    pub search: String,
    pub cumulative: bool,
    pub calendar: bool,
    pub log: bool,
    pub offset: usize,
    pub state: String,
    #[serde(rename = "sessionOrder")]
    pub session_order: SessionOrder,
    pub thread: String,
    /// Extra information for the selected session only, never in lists or exports.
    #[serde(rename = "sessionDetail")]
    pub session_detail: bool,
    /// With `session_detail`, the session of `thread` with every session below it.
    pub family: bool,
    pub signal: String,
}

/// The prices of a report, with a digest of them that does not depend on the order of the table.
pub struct Prices {
    table: HashMap<String, ModelPrice>,
    digest: String,
}
impl Prices {
    pub fn digest(&self) -> &str {
        &self.digest
    }
}
impl<'de> Deserialize<'de> for Prices {
    fn deserialize<D: Deserializer<'de>>(source: D) -> std::result::Result<Self, D::Error> {
        // An object of a `Value` is sorted by its keys.
        let value = Value::deserialize(source)?;
        let digest = blake3::hash(value.to_string().as_bytes()).to_string();
        let table = serde_json::from_value(value).map_err(D::Error::custom)?;
        Ok(Self { table, digest })
    }
}

pub fn computers(paths: &Paths) -> Result<Vec<Computer>> {
    crate::history::store::read::computers(paths)
}

fn validate_edges(edges: &[i64]) -> Result<()> {
    ensure!(
        crate::infra::valid_time_edges(edges),
        "Expected ordered, non-empty time buckets"
    );
    Ok(())
}

/// Longer ranges use several threads when they need every event, and in History.
const WIDE: i64 = 31 * DAY;

/// Until when this computer read its logs, and whether this program is the version that collects.
fn heartbeat(snapshot: &Snapshot, active: bool) -> Result<(i64, bool)> {
    service::heartbeat(snapshot.records(), active, now())
}

/// The moment up to which the store is complete, from `heartbeat`. Everything after it is
/// unknown, not idle.
pub fn known(heartbeat: i64, active: bool, now: i64) -> i64 {
    match active {
        true => now,
        false => heartbeat.min(now),
    }
}

/// Changes exactly when events of the computers that count change, so a reader knows when to ask
/// again for what it computes from all of them.
fn stored(snapshot: &Snapshot) -> Result<String> {
    let moments = snapshot.moments()?.into_iter();
    let states = moments.map(|moment| format!("{}-{}", moment.generation, moment.revision));
    Ok(states.collect::<Vec<_>>().join("."))
}

fn report_lost(snapshot: &Snapshot, result: &mut Value) -> Result<()> {
    if snapshot.lost() > 0 {
        result["lost"] = json!(snapshot.lost());
        let by = snapshot.lost_by_book()?;
        if !by.is_empty() {
            result["lostBy"] = json!(by);
        }
    }
    Ok(())
}

fn chosen(snapshot: &Snapshot, s: &Scope) -> Result<Selection> {
    ensure!(
        !s.family || s.session_detail,
        "Expected a family only with a session detail"
    );
    answered(snapshot, s, requests::visible(s))
}

fn answered(snapshot: &Snapshot, s: &Scope, others: Filter) -> Result<Selection> {
    let signal: Option<Vec<String>> = match s.signal.as_str() {
        "" => None,
        // A key that no reply contains selects nothing.
        key => Some(serde_json::from_str(key).unwrap_or_default()),
    };
    let texts = signal.map(|fields| -> [String; 7] { fields.try_into().unwrap_or_default() });
    snapshot.select(&Filter {
        model: &s.model,
        evidence: texts
            .as_ref()
            .map(|texts| texts.each_ref().map(String::as_str)),
        ..others
    })
}

#[derive(Default)]
struct Session {
    stats: Bucket,
    /// The project and the model of the latest event that has one, with its time. An event that
    /// counts for several models does not tell which one the session uses.
    project: (i64, u32),
    model: (i64, u32),
    /// The number of the latest event, when single events were read.
    latest: Option<i64>,
}

struct Subagents {
    root: u32,
    total: Bucket,
    models: BTreeMap<String, Bucket>,
    points: Vec<Point>,
}
impl Subagents {
    fn merge(&mut self, other: Self) {
        self.total.merge(&other.total);
        for (name, bucket) in other.models {
            self.models.entry(name).or_default().merge(&bucket);
        }
        for (all, part) in self.points.iter_mut().zip(&other.points) {
            all.merge(part);
        }
    }
}

/// Everything that a report adds up. Threads fill one each and join them.
struct Report<'a> {
    scope: &'a Scope,
    /// Where the interval begins that ends with the range and overlaps the others.
    trailing: Option<(i64, Point)>,
    total: Bucket,
    shared: Shared,
    apps: BTreeMap<String, Bucket>,
    models: BTreeMap<String, Bucket>,
    session_models: Option<model::SessionModels>,
    subagents: Option<Subagents>,
    points: Vec<Point>,
    evidence: HashMap<[u32; 7], Bucket>,
    sessions: BTreeMap<u32, Session>,
    keys: Vec<Key>,
    count: usize,
}
impl<'a> Report<'a> {
    /// `family` is the session whose subagents a family detail splits off.
    fn new(scope: &'a Scope, trailing: Option<i64>, family: Option<u32>) -> Self {
        let points = || scope.edges.windows(2).map(|_| Point::default()).collect();
        Self {
            scope,
            trailing: trailing.map(|start| (start, Point::default())),
            total: Bucket::default(),
            shared: Shared::default(),
            apps: BTreeMap::new(),
            models: BTreeMap::new(),
            session_models: None,
            subagents: family.map(|root| Subagents {
                root,
                total: Bucket::default(),
                models: BTreeMap::new(),
                points: points(),
            }),
            points: points(),
            evidence: HashMap::new(),
            sessions: BTreeMap::new(),
            keys: Vec::new(),
            count: 0,
        }
    }

    fn add(&mut self, snapshot: &Snapshot, part: &Part) -> Result<()> {
        let prices = self.scope.prices.as_ref().map(|prices| &prices.table);
        let named = Named::new(snapshot, prices, part)?;
        named.add(&mut self.total);
        self.shared.add(&named);
        named.split(&mut self.apps, &mut self.models);
        let below = (self.subagents.as_mut()).filter(|below| part.session != below.root);
        if self.scope.session_detail && part.profiles.len() == 1 {
            // In a family the named session is the main agent, also when it has a parent itself.
            let subagent = match self.scope.family {
                true => below.is_some(),
                false => snapshot.session(part.session)?.parent != EMPTY,
            };
            self.session_models
                .get_or_insert_default()
                .add(part, &named, subagent);
        }
        let edges = &self.scope.edges;
        let place = edges.partition_point(|&edge| edge <= part.first());
        let index = place.checked_sub(1).filter(|&i| i < self.points.len());
        let index = index.context("Sums outside of the range")?;
        named.plot(&mut self.points[index]);
        if let Some(below) = below {
            named.add(&mut below.total);
            named.split_models(&mut below.models);
            named.plot(&mut below.points[index]);
        }
        if let Some((start, point)) = &mut self.trailing
            && part.first() >= *start
        {
            named.plot(point);
        }
        let session = self.sessions.entry(part.session).or_default();
        named.add(&mut session.stats);
        let project = snapshot.profile(part.profiles[0])?.project;
        if project != EMPTY && part.last() >= session.project.0 {
            session.project = (part.last(), project);
        }
        if let [(model, _)] = named.models[..]
            && model != EMPTY
            && part.last() >= session.model.0
        {
            session.model = (part.last(), model);
        }
        let mut seen = Vec::new();
        for &profile in part.profiles {
            let key = evidence(&snapshot.profile(profile)?);
            if !seen.contains(&key) {
                seen.push(key);
            }
        }
        for key in &seen {
            named.add_split(self.evidence.entry(*key).or_default(), seen.len());
        }
        Ok(())
    }

    /// `other` has later sessions, or none of the same.
    fn merge(&mut self, other: Self) {
        self.total.merge(&other.total);
        self.shared.merge(&other.shared);
        for (all, part) in [
            (&mut self.apps, other.apps),
            (&mut self.models, other.models),
        ] {
            for (name, bucket) in part {
                all.entry(name).or_default().merge(&bucket);
            }
        }
        for (all, part) in self.points.iter_mut().zip(&other.points) {
            all.merge(part);
        }
        if let (Some((_, all)), Some((_, part))) = (&mut self.trailing, &other.trailing) {
            all.merge(part);
        }
        for (key, bucket) in other.evidence {
            self.evidence.entry(key).or_default().merge(&bucket);
        }
        // Each session was read as a whole by one thread.
        self.sessions.extend(other.sessions);
        if other.session_models.is_some() {
            self.session_models = other.session_models;
        }
        if let (Some(all), Some(part)) = (&mut self.subagents, other.subagents) {
            all.merge(part);
        }
        self.keys.extend(other.keys);
    }
}

pub fn report(paths: &Paths, s: &Scope, active: bool) -> Result<Value> {
    validate_edges(&s.edges)?;
    let reach = Reach::new(paths, &s.computer)?;
    let wide = s.edges[s.edges.len() - 1].saturating_sub(s.edges[0]) > WIDE;
    let events = needs_events(s, false) || !s.search.trim().is_empty();
    if !s.history.is_empty() {
        return history::report(paths, s, &reach, active, wide);
    }
    let snapshot = Snapshot::open_for(paths, &reach)?;
    let snapshot = match wide && events && matches!(answers(&snapshot, s, false)?, Answers::Events)
    {
        true => Snapshot::open_wide_for(paths, &reach)?,
        false => snapshot,
    };
    let mut result = build(&snapshot, paths, s, active, false)?;
    let named = s
        .session_detail
        .then_some((s.app.as_str(), s.thread.as_str()));
    snapshot.describe_sessions(&reach, &mut result, named)?;
    reach.describe(&mut result);
    status::others(paths, &s.computer, &mut result)?;
    Ok(result)
}

fn named(snapshot: &Snapshot, s: &Scope) -> Result<Option<u32>> {
    match APPS.into_iter().find(|app| app.label() == s.app) {
        Some(app) => snapshot.find(app, &s.thread),
        None => Ok(None),
    }
}

/// The time that the chart covers. The report can be about a part of it.
fn chart(s: &Scope) -> Result<[i64; 2]> {
    let (start, end) = (s.edges[0], s.edges[s.edges.len() - 1]);
    let [first, last] = s.context.unwrap_or([start, end]);
    ensure!(first <= start && last >= end, "Slice outside chart range");
    Ok([first, last])
}

enum Answers {
    Sums(Option<Search>),
    Events,
}

/// Whether single events decide, whatever is searched. A list of requests needs them too, except in
/// an export, which writes it after the totals.
fn needs_events(s: &Scope, export: bool) -> bool {
    !s.content.is_empty() || !s.direction.is_empty() || s.log && !s.calendar && !export
}

fn answers(snapshot: &Snapshot, s: &Scope, export: bool) -> Result<Answers> {
    if needs_events(s, export) {
        return Ok(Answers::Events);
    }
    if s.search.trim().is_empty() {
        return Ok(Answers::Sums(None));
    }
    let search = match snapshot.has_books() {
        true => Search::new(snapshot, s)?.filter(Search::names_only),
        false => None,
    };
    Ok(match search {
        Some(search) => Answers::Sums(Some(search)),
        None => Answers::Events,
    })
}

fn collect<'a>(
    snapshot: &Snapshot,
    s: &'a Scope,
    chosen: &Selection,
    export: bool,
    labels: Option<&Labels>,
) -> Result<(Report<'a>, Value)> {
    let trailing = s
        .trailing_ms
        .map(|width| s.edges[s.edges.len() - 1] - width);
    let mut cuts: Vec<i64> = s.edges.iter().copied().chain(trailing).collect();
    cuts.sort_unstable();
    let family = match s.family {
        true => named(snapshot, s)?,
        false => None,
    };
    let mut report = Report::new(s, trailing, family);
    if let Answers::Sums(search) = answers(snapshot, s, export)? {
        let query = Query {
            cuts: &cuts,
            selection: chosen,
            sums: !s.history.is_empty(),
        };
        snapshot.parts(&query, |part| match &search {
            Some(search) if !search.matches_part(snapshot, part)? => Ok(()),
            _ => report.add(snapshot, part),
        })?;
        return Ok((report, json!([])));
    }
    let requests = Requests::new(snapshot, s, &cuts, chosen.clone())?;
    let parts = snapshot.spread(requests.context(), |snapshot, days| {
        let mut report = Report::new(s, trailing, family);
        requests.visit(snapshot, days, |found| {
            found.parts(|part| report.add(snapshot, part))?;
            if let Some(session) = report.sessions.get_mut(&found.session) {
                session.latest = found.latest()?;
            }
            if s.log && !s.calendar {
                report.keys.extend(found.keys()?);
            }
            Ok(())
        })?;
        Ok(report)
    })?;
    for part in parts {
        report.merge(part);
    }
    report.count = report.keys.len();
    let keys = std::mem::take(&mut report.keys);
    let records = records::page(snapshot, &requests, keys, s.offset, labels)?;
    Ok((report, records))
}

fn build(
    snapshot: &Snapshot,
    paths: &Paths,
    s: &Scope,
    active: bool,
    export: bool,
) -> Result<Value> {
    validate_edges(&s.edges)?;
    ensure!(
        s.prices.is_none()
            || (!export
                && !s.log
                && !s.calendar
                && !s.cumulative
                && matches!(s.history.as_str(), "" | "models")),
        "Model prices are only supported in interval and model reports"
    );
    ensure!(
        s.history.is_empty() && !s.charts && !s.calendar_weeks,
        "Expected a report without History"
    );
    // A trailing rate overlaps the last complete interval. Keep it out of all
    // totals, calendar rollups and the disjoint buckets used for accounting.
    let end = s.edges[s.edges.len() - 1];
    if let Some(width) = s.trailing_ms {
        ensure!(
            !s.calendar && !s.cumulative && width > 0 && end.saturating_sub(s.edges[0]) >= width,
            "Expected a trailing interval inside a non-cumulative range"
        );
    }
    let [first, last] = chart(s)?;
    let (heartbeat, current) = heartbeat(snapshot, active)?;

    let chosen = chosen(snapshot, s)?;
    if s.session_detail {
        ensure!(
            !export
                && !s.thread.is_empty()
                && APPS.iter().any(|app| app.label() == s.app)
                && !s.calendar
                && !s.log,
            "Expected a single session"
        );
    }
    let labels = (s.log && !export)
        .then(|| Labels::new(snapshot, &Reach::new(paths, &s.computer)?))
        .transpose()?;
    let (mut report, records) = collect(snapshot, s, &chosen, export, labels.as_ref())?;

    let mut result = if export {
        json!({"total":report.total.value(),"source":"Local session metadata · logical content bytes",
            "from":s.edges.first(),"until":s.edges.last(),"chartRange":s.context,
            "direction":s.direction,"content":s.content})
    } else {
        let mut result = json!({"version":2,"needsRestart":active && !current,"active":active,
            "heartbeat":heartbeat,"sources":sources(snapshot)?,"total":report.total.value(),
            "recordCount":report.count,"shared":report.shared.value(),"stored":stored(snapshot)?});
        result["records"] = records;
        if s.session_detail {
            let below = report.subagents.as_ref().map(|below| &below.models);
            result["modelUsage"] = report.session_models.take().unwrap_or_default().value(
                snapshot,
                &report.models,
                below,
            )?;
            if let Some(id) = named(snapshot, s)?
                && let Some(session) = report.sessions.get(&id)
            {
                result["sessionInfo"] =
                    sessions::info::read(paths, snapshot, id, session.project.1)?;
            }
        }
        let visible = Visible {
            range: [first, last],
            kept: snapshot.select(&requests::visible(s))?,
        };
        if totals_only(s) {
            for name in ["apps", "models", "threads", "groups", "evidence"] {
                result[name] = json!([]);
            }
            let (families, subagents) = families(snapshot, &report.sessions)?;
            result["threadCount"] = json!(families);
            result["subagentCount"] = json!(subagents);
            report.points(&mut result);
        } else {
            report.write(snapshot, &chosen, &visible, &mut result)?;
        }
        result
    };
    report_lost(snapshot, &mut result)?;
    if export && let Some(fields) = result.as_object_mut() {
        // An export adds the count after its requests, which can find more.
        fields.remove("lost");
    }
    Ok(result)
}

/// How many families the sessions form, and how many subagents these have, as a list counts them.
fn families(snapshot: &Snapshot, read: &BTreeMap<u32, Session>) -> Result<(usize, usize)> {
    let mut known = Vec::with_capacity(read.len());
    for &id in read.keys() {
        let session = snapshot.session(id)?;
        let parent = snapshot.name(session.parent)?;
        known.push((session, parent));
    }
    let links: Vec<sessions::Link> = (known.iter())
        .map(|(session, parent)| (session.app.label(), session.thread.as_str(), &**parent))
        .collect();
    Ok(sessions::count(&links))
}

fn totals_only(s: &Scope) -> bool {
    s.calendar
        && !s.log
        && [
            &s.app,
            &s.project,
            &s.window,
            &s.model,
            &s.search,
            &s.direction,
            &s.content,
            &s.signal,
            &s.thread,
            &s.state,
        ]
        .iter()
        .all(|filter| filter.is_empty())
}

impl Report<'_> {
    fn write(
        mut self,
        snapshot: &Snapshot,
        chosen: &Selection,
        visible: &Visible,
        result: &mut Value,
    ) -> Result<()> {
        let s = self.scope;
        let end = s.edges[s.edges.len() - 1];
        let trailing = self.trailing.take();
        let trailing = trailing.map(|(start, point)| point.value(start, end, None));
        result["trailing"] = trailing.unwrap_or(Value::Null);
        result["apps"] = Value::Array(rank(std::mem::take(&mut self.apps)));
        result["models"] = Value::Array(rank(std::mem::take(&mut self.models)));
        result["evidence"] = Value::Array(if s.calendar {
            Vec::new()
        } else {
            signals(snapshot, std::mem::take(&mut self.evidence))?
        });
        sessions(snapshot, s, chosen, visible, &self.sessions, result)?;
        self.points(result);
        Ok(())
    }

    fn points(self, result: &mut Value) {
        let s = self.scope;
        let list = |points: Vec<Point>| -> Value {
            let mut running = Bucket::default();
            let points = points.into_iter().zip(s.edges.windows(2));
            points
                .map(|(point, bounds)| {
                    point.value(bounds[0], bounds[1], s.cumulative.then_some(&mut running))
                })
                .collect()
        };
        result["points"] = list(self.points);
        if let Some(below) = self.subagents {
            result["subagents"] =
                json!({"total": below.total.value(), "points": list(below.points)});
        }
    }
}

/// How clients named the models that answered. Evidence without a response says nothing.
fn signals(snapshot: &Snapshot, evidence: HashMap<[u32; 7], Bucket>) -> Result<Vec<Value>> {
    let mut rows = BTreeMap::new();
    for (key, stats) in evidence {
        if stats.responses == 0 {
            continue;
        }
        let [app, names @ ..] = key;
        let app = App::from_number(app).context("Unknown app")?.label();
        let mut fields = vec![app.to_owned()];
        for name in names {
            fields.push(snapshot.name(name)?.to_string());
        }
        let key = serde_json::to_string(&fields)?;
        let row = json!({"key":key,"app":fields[0],"requested":fields[1],"returned":fields[2],
            "observed":fields[3],"version":fields[4],"fingerprint":fields[5],"provider":fields[6],
            "stats":stats.value()});
        rows.insert(key, row);
    }
    Ok(rows.into_values().collect())
}

/// The events that a report covers before a search, a model or a signal hides some of them.
struct Visible {
    range: [i64; 2],
    kept: Selection,
}

/// One page of families of sessions. The order needs the status and the sums of all of them, and
/// only the rows of the page show more about the latest event.
fn sessions(
    snapshot: &Snapshot,
    s: &Scope,
    chosen: &Selection,
    visible: &Visible,
    sessions: &BTreeMap<u32, Session>,
    result: &mut Value,
) -> Result<()> {
    let mut page = SessionPage::new(s, snapshot.has_books());
    for (&id, known) in sessions {
        let session = snapshot.session(id)?;
        let time = known.stats.last.unwrap_or_default();
        let app = session.app.label();
        page.push(Row {
            app,
            thread: session.thread.clone(),
            parent: snapshot.name(session.parent)?,
            project: snapshot.name(known.project.1)?,
            model: snapshot.name(known.model.1)?,
            time,
            id: id.into(),
            status: s.states.status(app, &session.thread, session.outcome),
            stats: &known.stats,
        });
    }
    let ids = page.write(result);
    let range = [s.edges[0], s.edges[s.edges.len() - 1]];
    let rows = result["threads"].as_array_mut().into_iter().flatten();
    for (row, (id, shown)) in rows.zip(ids) {
        if !shown {
            continue;
        }
        let id = u32::try_from(id)?;
        let searched = sessions.get(&id).and_then(|session| session.latest);
        let latest = match searched {
            Some(event) => snapshot.event(event)?,
            None => snapshot.last(id, range, chosen)?,
        };
        let Some(latest) = latest else { continue };
        row["turn"] = json!(latest.text(latest.fact.refs[TURN]));
        let window = snapshot.profile(latest.fact.own)?.window;
        row["window"] = json!(&*snapshot.name(window)?);
        // The status is about the latest event of all, which a search or a model can hide.
        let hidden = searched.is_some()
            || !s.model.is_empty()
            || !s.signal.is_empty()
            || visible.range != range;
        let last = match hidden {
            true => snapshot.last(id, visible.range, &visible.kept)?,
            false => None,
        };
        row["lastKind"] = json!(last.as_ref().unwrap_or(&latest).fact.kind.label());
    }
    Ok(())
}
