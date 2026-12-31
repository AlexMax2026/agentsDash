//! One snapshot supplies the Overview page.
//!
//! ```text
//! stored sums -> Groups: by models and interval -> ranges (tiers), Bars of days and hours (charts)
//!             `-> Thread: one session of the week -> joined with its subagents
//! segments    -> the last 61 minutes (pace)
//! ```
//! Activity, sessions and trends use the same computer scope.
mod charts;
mod focus;
mod pace;
mod tiers;

use super::{
    States, behind, heartbeat, known,
    metrics::Minutes,
    parts::{Prices, cost, models},
    pricing::{Dollars, Estimate, ModelPrice, model_price},
    report_lost, validate_edges,
};
use crate::{
    activity::adapters::App,
    history::store::{
        self, EMPTY,
        read::{Part, Query, Reach, Selection, Snapshot},
        rollup::Sums,
    },
    infra::paths::Paths,
};
use anyhow::{Context, Result, ensure};
use charts::Bars;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};

const HOUR: i64 = 3_600_000;
const MINUTE: i64 = 60_000;
/// Ranges end now. A month and one day of daylight saving time fit in here.
const LONGEST: i64 = 32 * 24 * HOUR;
/// One more than the chart shows, because each point averages two minutes.
const MINUTES: i64 = pace::POINTS as i64 + 1;
/// Bound parent walks because logs may contain cycles.
const CHAIN: usize = 16;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OverviewScope {
    pub prices: HashMap<String, ModelPrice>,
    /// Where each range starts. All of them end now.
    pub ranges: Vec<i64>,
    /// Boundaries of the daily bars. Sessions cover the same time.
    pub days: Vec<i64>,
    pub hours: Vec<i64>,
    /// Local day boundaries for the 30-day sparklines, including clock changes.
    pub month: Vec<i64>,
    /// Whose activity to include: empty for all computers, "here" for this one,
    /// or an identifier.
    pub computer: String,
    #[serde(skip)]
    pub states: Arc<States>,
}

/// Pairs hold what was sent to the model, then what came from it.
#[derive(Clone, Copy, Default, PartialEq, Serialize)]
struct Total {
    input: i64,
    output: i64,
    cached: i64,
    tokens: i64,
    responses: i64,
    messages: [i64; 2],
    bytes: [i64; 2],
    usd: Dollars,
    /// Responses without a price or token details.
    unpriced: i64,
}
impl Total {
    fn new(sums: &Sums, cost: Estimate) -> Self {
        Self {
            input: sums.input.unwrap_or(0),
            output: sums.output.unwrap_or(0),
            cached: sums.read.unwrap_or(0),
            tokens: sums.total.unwrap_or(0),
            responses: sums.responses,
            messages: sums.messages,
            bytes: [sums.sent, sums.received()],
            usd: cost.total(),
            unpriced: sums.responses - cost.priced as i64,
        }
    }
    fn add(&mut self, other: &Self) {
        self.input += other.input;
        self.output += other.output;
        self.cached += other.cached;
        self.tokens += other.tokens;
        self.responses += other.responses;
        for i in 0..2 {
            self.messages[i] += other.messages[i];
            self.bytes[i] += other.bytes[i];
        }
        self.usd += other.usd;
        self.unpriced += other.unpriced;
    }
}

struct Group<'a> {
    app: &'static str,
    /// Ascending. The unnamed one is empty.
    models: Vec<Arc<str>>,
    /// Only a response has a cost, and it counts for one model.
    price: Option<&'a ModelPrice>,
    /// By interval between two cuts.
    totals: Vec<Total>,
}

struct Groups<'a> {
    prices: &'a Prices,
    cuts: &'a [i64],
    /// The group of each list of profiles. Many differ only in other fields than the model.
    lists: HashMap<Vec<u32>, usize>,
    list: Vec<Group<'a>>,
}
impl<'a> Groups<'a> {
    fn find(&mut self, snapshot: &Snapshot, profiles: &[u32]) -> Result<usize> {
        if let Some(&at) = self.lists.get(profiles) {
            return Ok(at);
        }
        let at = self.place(snapshot, profiles)?;
        self.lists.insert(profiles.to_vec(), at);
        Ok(at)
    }

    fn place(&mut self, snapshot: &Snapshot, profiles: &[u32]) -> Result<usize> {
        let (app, models) = models(snapshot, profiles)?;
        let mut models: Vec<_> = models.into_iter().map(|(_, name)| name).collect();
        models.sort_unstable();
        let known = (self.list.iter()).position(|group| group.app == app && group.models == models);
        Ok(known.unwrap_or_else(|| {
            let price = match &models[..] {
                [model] => model_price(self.prices, model),
                _ => None,
            };
            self.list.push(Group {
                app,
                models,
                price,
                totals: vec![Total::default(); self.cuts.len() - 1],
            });
            self.list.len() - 1
        }))
    }

    fn total(&mut self, snapshot: &Snapshot, part: &Part) -> Result<(usize, Total)> {
        let group = self.find(snapshot, part.profiles)?;
        let cost = match self.list[group].price.filter(|_| part.sums.responses > 0) {
            Some(price) => cost(snapshot, price, part)?,
            None => Estimate::default(),
        };
        Ok((group, Total::new(part.sums, cost)))
    }

    /// Adds a part to its group, in the interval where it begins.
    fn put(&mut self, group: usize, part: &Part, total: &Total) -> Result<()> {
        let place = self.cuts.partition_point(|cut| *cut <= part.first());
        let totals = &mut self.list[group].totals;
        let sum = place.checked_sub(1).and_then(|i| totals.get_mut(i));
        sum.context("Sums outside of the range")?.add(total);
        Ok(())
    }
}

/// One thread over the days, before subagents join the session that started them.
#[derive(Default)]
struct Thread {
    /// The project of the latest event that has one, with its time.
    project: (i64, u32),
    minutes: Minutes,
    tokens: i64,
    messages: i64,
    bytes: i64,
    usd: Dollars,
    last: i64,
}
impl Thread {
    fn add(&mut self, part: &Part, project: u32, total: &Total) {
        if project != EMPTY && part.last() >= self.project.0 {
            self.project = (part.last(), project);
        }
        self.minutes.add(part);
        self.tokens += total.tokens;
        self.messages += total.messages.iter().sum::<i64>();
        self.bytes += total.bytes.iter().sum::<i64>();
        self.usd += total.usd;
        self.last = self.last.max(part.last());
    }
}

#[derive(Serialize)]
struct Session {
    app: &'static str,
    thread: String,
    project: String,
    status: Cow<'static, str>,
    /// The word of its filter.
    state: &'static str,
    /// The latest event of the session or of one of its subagents.
    last: i64,
    minutes: usize,
    tokens: i64,
    messages: i64,
    bytes: i64,
    usd: Dollars,
    subagents: usize,
    running: usize,
    /// Zero needs the user most.
    urgency: usize,
}

/// The sessions at the top of chains of parents. Most subagents have a parent in common.
#[derive(Default)]
struct Roots(HashMap<(u32, u32), Arc<str>>);
impl Roots {
    /// The thread of the session that started this one, or its own. The store may not have it.
    fn find(&mut self, snapshot: &Snapshot, session: &store::Session) -> Result<Arc<str>> {
        let (app, parent) = (session.app, session.parent);
        if parent == EMPTY {
            return Ok(session.thread.as_str().into());
        }
        if let Some(root) = self.0.get(&(app.number(), parent)) {
            return Ok(root.clone());
        }
        let root = Self::climb(snapshot, app, parent)?;
        self.0.insert((app.number(), parent), root.clone());
        Ok(root)
    }

    fn climb(snapshot: &Snapshot, app: App, parent: u32) -> Result<Arc<str>> {
        let mut thread = snapshot.name(parent)?;
        // The session and its parent are the first two of the chain.
        for _ in 2..CHAIN {
            let Some(id) = snapshot.find(app, &thread)? else {
                break;
            };
            let parent = snapshot.session(id)?.parent;
            if parent == EMPTY {
                break;
            }
            thread = snapshot.name(parent)?;
        }
        Ok(thread)
    }
}

fn sessions(
    snapshot: &Snapshot,
    threads: HashMap<u32, Thread>,
    states: &States,
) -> Result<Vec<Session>> {
    let mut threads = (threads.into_iter())
        .map(|(id, thread)| Ok((snapshot.session(id)?, thread)))
        .collect::<Result<Vec<_>>>()?;
    threads.sort_by(|(a, _), (b, _)| (a.app.label(), &a.thread).cmp(&(b.app.label(), &b.thread)));
    let mut roots = Roots::default();
    let mut groups = BTreeMap::<(&str, Arc<str>), Session>::new();
    for (known, thread) in threads {
        let app = known.app.label();
        let root = roots.find(snapshot, &known)?;
        let main = *root == *known.thread;
        let status = states.status(app, &known.thread, known.outcome);
        let session = groups.entry((app, root.clone())).or_insert_with(|| {
            // The session itself can be older than its subagents.
            let old = states.status(app, &root, 0);
            Session {
                app,
                thread: root.to_string(),
                project: String::new(),
                status: old.text,
                state: old.state,
                last: 0,
                minutes: 0,
                tokens: 0,
                messages: 0,
                bytes: 0,
                usd: Dollars::default(),
                subagents: 0,
                running: old.running,
                urgency: old.urgency,
            }
        });
        session.last = session.last.max(thread.last);
        session.minutes += thread.minutes.count;
        session.tokens += thread.tokens;
        session.messages += thread.messages;
        session.bytes += thread.bytes;
        session.usd += thread.usd;
        if main {
            (session.status, session.state) = (status.text, status.state);
            session.urgency = status.urgency;
        } else {
            session.subagents += 1;
        }
        let project = thread.project.1;
        if project != EMPTY && (main || session.project.is_empty()) {
            session.project = snapshot.name(project)?.to_string();
        }
    }
    Ok(groups.into_values().collect())
}

/// The models of the last day without a cost, each with the time of its last use.
fn unpriced(
    hours: &Bars,
    start: i64,
    minutes: &BTreeMap<String, Vec<i64>>,
) -> BTreeMap<String, i64> {
    // By model: whether no bar has a cost, and the start of the latest one.
    let mut models = BTreeMap::<&str, (bool, i64)>::new();
    for (at, model, usd) in hours.used().filter(|(_, model, _)| !model.is_empty()) {
        let (free, last) = models.entry(model).or_insert((true, 0));
        *free &= usd == 0.;
        *last = at.max(*last);
    }
    (models.into_iter())
        .filter(|(_, (free, _))| *free)
        .map(|(model, (_, last))| {
            // The last hour is known by the minute. Before that, the start of the
            // hour is close enough.
            let tokens = minutes.get(model);
            let minute = tokens.and_then(|tokens| tokens.iter().rposition(|n| *n > 0));
            let minute = minute.map_or(0, |n| start + n as i64 * MINUTE);
            (model.to_owned(), last.max(minute))
        })
        .collect()
}

/// Tokens of each model in each of the last full minutes.
fn minutes(snapshot: &Snapshot, start: i64) -> Result<BTreeMap<String, Vec<i64>>> {
    let cuts: Vec<_> = (0..=MINUTES).map(|n| start + n * MINUTE).collect();
    let query = Query {
        cuts: &cuts,
        selection: &Selection::default(),
        sums: false,
    };
    let mut models = BTreeMap::<String, Vec<i64>>::new();
    snapshot.parts(&query, |part| {
        if let Some(n) = part.sums.total.filter(|n| *n > 0) {
            // A response has one profile.
            let model = snapshot.name(snapshot.profile(part.profiles[0])?.model)?;
            let tokens = models
                .entry(model.to_string())
                .or_insert_with(|| vec![0; MINUTES as usize]);
            tokens[((part.first() - start) / MINUTE) as usize] += n;
        }
        Ok(())
    })?;
    Ok(models)
}

/// The menu bar and the island skip pricing, monthly ranges and session details. The speeds are those
/// of Overview, with every computer. The hours are of this one and follow its calendar.
pub fn menu_summary(paths: &Paths, mode: &str, hours: &[i64], active: bool) -> Result<Value> {
    let now = crate::infra::now();
    let snapshot = match mode {
        "day" => Snapshot::open(&paths.store())?,
        _ => Snapshot::for_page(paths, "")?,
    };
    let (heartbeat, _) = heartbeat(&snapshot, active)?;
    let seen = known(heartbeat, active, now);
    let mut result = json!({"now":now, "seen":seen});
    match mode {
        "day" => {
            validate_edges(hours)?;
            ensure!(
                hours.len() == 25
                    && hours[0] >= now - 25 * HOUR
                    && hours[24] <= now + HOUR
                    && hours.windows(2).all(|w| w[1] - w[0] == HOUR),
                "Expected the 24 hourly intervals of Overview"
            );
            let query = Query {
                cuts: hours,
                selection: &Selection::default(),
                sums: true,
            };
            let mut apps = BTreeMap::<&str, [i64; 24]>::new();
            snapshot.parts(&query, |part| {
                if let Some(n) = part.sums.total.filter(|n| *n > 0) {
                    let app = snapshot.session(part.session)?.app.label();
                    let slot = ((part.first() - hours[0]) / HOUR) as usize;
                    apps.entry(app).or_default()[slot] += n;
                }
                Ok(())
            })?;
            result["hours"] = json!(apps);
        }
        "live" | "panel" => {
            let start = (now / MINUTE - MINUTES) * MINUTE;
            result["pace"] = json!(pace::pace(start, seen, &minutes(&snapshot, start)?));
            result["behind"] = json!(behind(paths, &snapshot, seen)?);
        }
        _ => anyhow::bail!("Expected live, panel or day"),
    }
    Ok(result)
}

pub fn overview(paths: &Paths, s: &OverviewScope, active: bool) -> Result<Value> {
    for edges in [&s.days, &s.hours] {
        validate_edges(edges)?;
    }
    if !s.month.is_empty() {
        validate_edges(&s.month)?;
    }
    let now = crate::infra::now();
    // Cut at every boundary, so what lies between two cuts belongs to one bar and one side of a range.
    let edges = s
        .days
        .iter()
        .chain(&s.hours)
        .chain(&s.month)
        .chain(&s.ranges)
        .copied();
    let mut cuts: Vec<_> = edges.collect::<BTreeSet<_>>().into_iter().collect();
    ensure!(
        !s.ranges.is_empty() && cuts[0] >= now - LONGEST && cuts[cuts.len() - 1] <= now + LONGEST,
        "Expected ranges within the last month"
    );
    // All ranges end now, so the bars that have not begun stay empty even if a clock was ahead.
    cuts.truncate(cuts.partition_point(|cut| *cut <= now) + 1);

    let reach = Reach::new(paths, &s.computer)?;
    let snapshot = Snapshot::open_for(paths, &reach)?;
    let (heartbeat, current) = heartbeat(&snapshot, active)?;
    let start = (now / MINUTE - MINUTES) * MINUTE;
    let (seen, delayed) =
        super::live::live_coverage(paths, &snapshot, &reach, known(heartbeat, active, now))?;
    let seen = seen.min(now);
    let minute_edges: Vec<_> = (0..=MINUTES).map(|n| start + n * MINUTE).collect();
    let mut live = Groups {
        prices: &s.prices,
        cuts: &minute_edges,
        lists: HashMap::new(),
        list: Vec::new(),
    };
    let query = Query {
        cuts: &minute_edges,
        selection: &Selection::default(),
        sums: false,
    };
    snapshot.parts(&query, |part| {
        let (group, total) = live.total(&snapshot, part)?;
        live.put(group, part, &total)
    })?;
    let mut minutes = BTreeMap::new();
    for group in &live.list {
        if let [model] = &group.models[..] {
            let counts = minutes
                .entry(model.to_string())
                .or_insert_with(|| vec![0; MINUTES as usize]);
            for (count, total) in counts.iter_mut().zip(&group.totals) {
                *count += total.tokens;
            }
        }
    }
    let mut groups = Groups {
        prices: &s.prices,
        cuts: &cuts,
        lists: HashMap::new(),
        list: Vec::new(),
    };
    let threads = read(&snapshot, s, &mut groups)?;
    let (mut days, mut hours) = (Bars::new(&s.days), Bars::new(&s.hours));
    let ranges = ranges(s, &groups, &mut days, &mut hours);
    let mut rows = json!({"threads": sessions(&snapshot, threads, &s.states)?});
    snapshot.describe_sessions(&reach, &mut rows, None)?;
    let mut result = json!({
        "active": active,
        "needsRestart": active && !current,
        "heartbeat": heartbeat,
        "now": now,
        "seen": seen,
        "pace": pace::pace(start, seen, &minutes),
        "activity": focus::choices(s, &groups, &live, seen),
        "unpriced": unpriced(&hours, start, &minutes),
        "usage": {
            "ranges": ranges,
            "charts": {"days": days.charts(), "hours": hours.charts()},
            "sessions": rows["threads"].take(),
        },
        "behind": delayed,
    });
    reach.describe(&mut result);
    report_lost(&snapshot, &mut result)?;
    Ok(result)
}

fn read(
    snapshot: &Snapshot,
    s: &OverviewScope,
    groups: &mut Groups,
) -> Result<HashMap<u32, Thread>> {
    let cuts = groups.cuts;
    let mut threads = HashMap::<u32, Thread>::new();
    let query = Query {
        cuts,
        selection: &Selection::default(),
        sums: true,
    };
    snapshot.parts(&query, |part| {
        let (group, total) = groups.total(snapshot, part)?;
        groups.put(group, part, &total)?;
        if part.first() >= s.days[0] {
            let project = snapshot.profile(part.profiles[0])?.project;
            let thread = threads.entry(part.session).or_default();
            thread.add(part, project, &total);
        }
        Ok(())
    })?;
    Ok(threads)
}

/// Count a turn's shared bytes once, before grouping the responses by model.
#[derive(Serialize)]
struct Trends<'a> {
    #[serde(skip)]
    edges: &'a [i64],
    tokens: Vec<i64>,
    data: Vec<i64>,
}

impl<'a> Trends<'a> {
    fn new(scope: &'a OverviewScope, start: i64) -> Self {
        // CLI callers can also ask for totals without supplying a matching grid.
        let edges = [&scope.hours, &scope.days, &scope.month]
            .into_iter()
            .find(|edges| edges.first() == Some(&start))
            .map_or(&[][..], Vec::as_slice);
        let slots = edges.len().saturating_sub(1);
        Self {
            edges,
            tokens: vec![0; slots],
            data: vec![0; slots],
        }
    }

    fn slot(&self, at: i64) -> Option<usize> {
        let index = self.edges.partition_point(|&edge| edge <= at);
        (index < self.edges.len())
            .then(|| index.checked_sub(1))
            .flatten()
    }

    fn add(&mut self, at: i64, total: &Total) {
        let Some(slot) = self.slot(at) else {
            return;
        };
        self.tokens[slot] += total.tokens;
        self.data[slot] += total.bytes[0] + total.bytes[1];
    }
}

fn ranges<'a>(
    s: &OverviewScope,
    groups: &'a Groups,
    days: &mut Bars<'a>,
    hours: &mut Bars<'a>,
) -> Vec<Value> {
    let mut ranges: Vec<_> = s
        .ranges
        .iter()
        .map(|&from| {
            (
                from,
                Total::default(),
                BTreeMap::<&str, i64>::new(),
                Trends::new(s, from),
            )
        })
        .collect();
    for group in &groups.list {
        for (&at, total) in groups.cuts.iter().zip(&group.totals) {
            if *total == Total::default() {
                continue;
            }
            for (from, sum, models, trends) in &mut ranges {
                if at < *from {
                    continue;
                }
                sum.add(total);
                trends.add(at, total);
                // Only responses have tokens. Each response belongs to one model, priced or not.
                if total.tokens > 0 {
                    *models.entry(&group.models[0]).or_default() += total.tokens;
                }
            }
            days.add(at, group.app, &group.models, total);
            hours.add(at, group.app, &group.models, total);
        }
    }
    ranges.into_iter()
        .map(|(_, total, models, trends)| json!({"total": total, "tiers": tiers::tiers(&models), "trends": trends}))
        .collect()
}
