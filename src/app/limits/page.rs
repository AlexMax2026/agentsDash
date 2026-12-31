//! Account usage and estimated allowances.
//!
//! ```text
//! who was signed in when --+--> readings of one account --> windows, from start to reset --+--> curves
//!                          `--> its responses in the history -------------------------------+--> period sizes
//!                                                                                        `--> rolling trend
//! ```
//!
//! Estimate allowance as usage divided by the fraction consumed. Web or unsynced use increases
//! only the denominator and underestimates the allowance.
use super::{
    CLIENTS, Client, HOURS, Limit, WEEK,
    book::{Book, Reading},
    counts,
};
use crate::{
    activity::{
        adapters::App,
        reports::{Amount, Family, ModelPrice, Spent},
    },
    infra::{now, paths::Paths},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// At the widest zoom, two thirds of this span cover a week and the end of the one before.
const SPAN: i64 = 11 * DAY;
/// Between readings that are further apart, the curve follows the tokens.
const GAP: i64 = HOUR;
/// A size from less than this is mostly rounding.
const ENOUGH: f64 = 10.;
/// The part of a limit that gives one size for the range.
const BLOCK: f64 = 10.;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct PageScope {
    prices: HashMap<String, ModelPrice>,
}

mod plans;
mod trailing;
use plans::windows;

/// A continuous part of a limit measured against one allowance.
#[derive(Clone, Debug, PartialEq)]
struct Window {
    plan: String,
    /// An in-period plan adjustment can start at any percentage already used.
    baseline: f64,
    ends_at_change: bool,
    start: i64,
    /// The reset, or the start of the next one when that came early.
    end: i64,
    resets: i64,
    /// Ascending in time and in use.
    readings: Vec<Reading>,
}

#[derive(Clone, Copy, Debug, Serialize)]
struct Size {
    tokens: f64,
    usd: f64,
    /// The smallest and the largest size by parts of the limit, in tokens and at API prices.
    range: Option<[[f64; 2]; 2]>,
    readings: usize,
    /// The part of the limit that it comes from.
    used: f64,
}

/// A point of a curve, and how the way to it is known: `SEEN`, `FILLED` or `MET`.
type Point = (i64, f64, u8);

/// The client reported it all along.
const SEEN: u8 = 0;
/// Filled in from the tokens.
const FILLED: u8 = 1;
/// Filled in, up to a percentage that the client reported.
const MET: u8 = 2;

impl Window {
    /// When the limit started at 0 again before this reading, although its reset stayed the same. A
    /// provider can give a limit back early.
    fn restart(&self, reading: &Reading, next: Option<&Reading>, spent: &Used) -> Option<i64> {
        let last = self.last();
        // One older answer of a session that lags behind is not a restart. Only a limit that was given
        // back is kept with nothing used, so then a smaller fall is one too.
        let margin = if reading.used > 0. { BLOCK } else { 0. };
        let low = |reading: &Reading| reading.used < last.used - margin;
        let fell = low(reading) && next.is_none_or(low);
        // Nothing can be used once the limit is used up, except by what already runs. The use before
        // has to be complete, or a little more than too little of it looks like a lot.
        let more = spent.between(last.until, reading.time).tokens;
        let again = self.baseline < 100.
            && last.time <= spent.complete
            && last.used >= 100.
            && more > spent.between(self.start, last.time).tokens * 0.05;
        if !fell && !again {
            return None;
        }
        let start = spent.next(last.until).filter(|_| last.used >= 100.);
        Some(start.unwrap_or(last.until).min(reading.time))
    }

    /// Sessions that run at the same time can repeat an older percentage.
    fn add(&mut self, reading: Reading) {
        let last = self.readings.last_mut().expect("a window has a reading");
        if reading.used > last.used {
            self.readings.push(reading);
        } else if reading.used == last.used {
            last.until = last.until.max(reading.until);
        }
    }

    fn last(&self) -> &Reading {
        self.readings.last().expect("a window has a reading")
    }

    /// The percentages from before `complete`, and until when the last of them was certainly true while
    /// everything used is known. None when all came later.
    fn known(&self, complete: i64) -> Option<(&[Reading], i64)> {
        let count = self
            .readings
            .partition_point(|reading| reading.time <= complete);
        let readings = &self.readings[..count];
        let last = readings.last()?;
        let time = if last.used >= 100. {
            last.time
        } else {
            last.until.min(complete)
        };
        Some((readings, time.min(self.end)))
    }

    fn consumed(&self, reading: &Reading) -> f64 {
        // The book records tenths. Subtract in those units at the 10-point threshold.
        ((reading.used - self.baseline) * 10.).round() / 10.
    }

    fn size(&self, spent: &Used) -> Option<Size> {
        let mut sample = trailing::Sample::default();
        sample.include(self, spent, self.start, spent.complete, true);
        sample.size()
    }

    fn curve(&self, spent: &Used, size: Option<&Size>, now: i64) -> Vec<Point> {
        let mut points: Vec<Point> = vec![(self.start, self.baseline, SEEN)];
        for (i, reading) in self.readings.iter().enumerate() {
            let (time, used, _) = points[points.len() - 1];
            let at = reading.time.max(time);
            fill(&mut points, spent, (time, used), (at, reading.used), MET);
            // It can be seen again after the next one, from a session that lags behind.
            let next = self.readings.get(i + 1).map_or(self.end, |next| next.time);
            let until = reading.until.min(next).min(self.end);
            if until > at {
                points.push((until, reading.used, SEEN));
            }
        }
        let (time, used, _) = points[points.len() - 1];
        let end = now.min(self.end);
        if end > time {
            // A new plan is first observed after a blind interval. Its activity cannot
            // establish how much of the previous allowance was still available.
            let more = size.filter(|_| !self.ends_at_change).map_or(0., |size| {
                let part = spent.between(time, end);
                let (part, full) = if size.usd > 0. {
                    (part.usd, size.usd)
                } else {
                    (part.tokens, size.tokens)
                };
                part / full * 100.
            });
            fill(
                &mut points,
                spent,
                (time, used),
                (end, (used + more).min(100.)),
                FILLED,
            );
        }
        points
    }
}

/// Interpolate a gap in a reported percentage using the same weights as the chart.
fn share_of(part: Amount, whole: Amount, from: i64, to: i64, at: i64) -> f64 {
    if whole.usd > 0. {
        part.usd / whole.usd
    } else if whole.tokens > 0. {
        part.tokens / whole.tokens
    } else {
        (at - from) as f64 / (to - from) as f64
    }
}

fn fill(points: &mut Vec<Point>, spent: &Used, from: (i64, f64), to: (i64, f64), last: u8) {
    if to.0 - from.0 <= GAP {
        points.push((to.0, to.1, SEEN));
        return;
    }
    let whole = spent.between(from.0, to.0);
    let mut at = (from.0 / GAP + 1) * GAP;
    while at < to.0 {
        let part = spent.between(from.0, at);
        let share = share_of(part, whole, from.0, to.0, at);
        points.push((at, from.1 + (to.1 - from.1) * share, FILLED));
        at += GAP;
    }
    points.push((to.0, to.1, last));
}

fn words(app: App, models: &str) -> Vec<String> {
    let mut words: Vec<_> = models
        .to_lowercase()
        .split_whitespace()
        .filter(|word| !matches!(*word, "and" | "models"))
        .map(str::to_owned)
        .collect();
    // Mythos has no limit of its own and uses up the one of Fable.
    if app == App::Claude && words.iter().any(|word| word == "fable") {
        words.push("mythos".into());
    }
    words
}

/// Which account of a client was signed in when, oldest first.
#[derive(Default)]
pub(super) struct Owners(Vec<(i64, String)>);

impl Owners {
    pub fn new(mut signed: Vec<(i64, String)>) -> Self {
        signed.dedup_by(|next, last| next.1 == last.1);
        Self(signed)
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn last(&self) -> &str {
        self.at(i64::MAX)
    }

    /// Before the first known one, that one is as good as any. Empty when none is known.
    pub fn at(&self, time: i64) -> &str {
        let count = self.0.partition_point(|(from, _)| *from <= time);
        let owner = self.0.get(count.saturating_sub(1));
        owner.map_or("", |(_, account)| account)
    }

    fn since(&self, account: &str, time: i64) -> bool {
        let later = self.0.partition_point(|(from, _)| *from <= time);
        self.at(time) == account || self.0[later..].iter().any(|(_, next)| next == account)
    }

    fn part(&self, account: &str, start: i64, end: i64) -> f64 {
        let first = self.0.partition_point(|(time, _)| *time <= start);
        let mut owner = self.at(start);
        let mut at = start;
        let mut duration = 0;
        for (time, next) in self.0[first..].iter().take_while(|(time, _)| *time < end) {
            if owner == account {
                duration += time - at;
            }
            at = *time;
            owner = next;
        }
        if owner == account {
            duration += end - at;
        }
        duration as f64 / (end - start) as f64
    }
}

/// One client with one of its accounts.
struct Agent {
    app: App,
    account: String,
    /// Whether it is the one that is signed in, as far as known.
    signed: bool,
    /// Whether it is signed in on this computer.
    here: bool,
    client: Client,
}

/// One limit of an agent: a group of models over a length of time.
struct Line {
    /// The place of the agent in the list.
    agent: usize,
    models: String,
    minutes: i64,
    /// The weekly limit of the main models of its client.
    main: bool,
    spent: Used,
    windows: Vec<Window>,
    /// None before `Inputs::explain`.
    known: Option<Reached>,
}

/// Usage coverage across all computers sharing the account.
struct Reached {
    until: i64,
    /// Who keeps it from being newer, once that is worth telling.
    behind: Option<String>,
    /// Why more can have been used in each window than is known.
    windows: Vec<Option<String>>,
}
impl Line {
    fn at_least(&self, window: usize) -> Option<&str> {
        self.known.as_ref()?.windows[window].as_deref()
    }
}

#[derive(Serialize)]
struct Balance<'a> {
    models: &'a str,
    #[serde(flatten)]
    limit: Limit,
    main: bool,
}

/// Every limit that has not reset, the main one first. The last answer has them all, but the logs of
/// Codex can be newer. A limit without any use is only in the answer.
fn left<'a>(
    client: &'a Client,
    lines: impl Iterator<Item = &'a Line>,
    now: i64,
    plan: &str,
) -> Vec<Balance<'a>> {
    let mut rows = vec![];
    for (i, group) in client
        .groups
        .iter()
        .enumerate()
        .filter(|_| client.plan == plan)
    {
        for limit in &group.limits {
            if limit.resets.is_none_or(|resets| resets > now) {
                let main = i == 0 && limit.minutes == WEEK;
                rows.push(Balance {
                    models: &group.models,
                    limit: limit.clone(),
                    main,
                });
            }
        }
    }
    for line in lines {
        let Some(last) = line
            .windows
            .last()
            .filter(|v| v.resets > now && v.plan == plan)
        else {
            continue;
        };
        let seen = Limit {
            time: last.last().until,
            used: last.last().used,
            minutes: line.minutes,
            resets: Some(last.resets),
        };
        let known = rows
            .iter_mut()
            .find(|row| row.models == line.models && row.limit.minutes == line.minutes);
        if !counts(&seen, known.as_ref().map(|row| &row.limit), client.told()) {
            continue;
        }
        match known {
            Some(row) => row.limit = seen,
            None => rows.push(Balance {
                models: &line.models,
                limit: seen,
                main: line.main,
            }),
        }
    }
    rows.sort_by_key(|row| !row.main);
    rows
}

fn balances<'a, L: Iterator<Item = &'a Line>>(
    client: &'a Client,
    lines: impl Fn() -> L,
    now: i64,
) -> (&'a str, Vec<Balance<'a>>) {
    let latest = lines()
        .find(|line| line.main)
        .and_then(|line| line.windows.last());
    let plan = match latest {
        Some(window) if window.last().until > client.told() => &window.plan,
        _ => &client.plan,
    };
    (plan, left(client, lines(), now, plan))
}

pub(crate) fn page(paths: &Paths, scope: &PageScope) -> Result<Value> {
    books::page(paths, scope, now())
}

pub(super) mod books;
mod used;
use used::Used;

/// `computers` has the identifiers by place. It is empty while there is only one.
fn report_with_coverage(
    agents: &[Agent],
    lines: &[Line],
    computers: &[Arc<str>],
    now: i64,
    missing: impl Fn(&Agent, [i64; 2]) -> Result<Option<String>>,
) -> Result<Value> {
    // All accounts share a stable scale, including when one of their resets passes.
    let end = now + SPAN / 3;
    let start = end - SPAN;

    let mut rows = vec![];
    let mut past = vec![];
    for (at, agent) in agents.iter().enumerate() {
        let (app, client) = (agent.app.label(), &agent.client);
        let own = || lines.iter().filter(move |line| line.agent == at);
        let (plan, balances) = balances(client, own, now);
        // Antigravity can report account-scoped quotas without naming a subscription.
        let can_estimate_unnamed = agent.app == App::Agy && !agent.account.is_empty();
        let mut change = None;
        let mut history = vec![];
        let mut trailing = None;
        let mut last_estimate = None;
        let mut trend = vec![];
        let mut limits = vec![];
        let mut slots = vec![];
        for line in own() {
            let spent = &line.spent;
            let balance = balances
                .iter()
                .find(|row| row.models == line.models && row.limit.minutes == line.minutes);
            // A new allowance under the same name invalidates earlier comparisons under that name.
            let compare_from = line
                .windows
                .windows(2)
                .rposition(|pair| {
                    pair[0].ends_at_change && pair[0].plan == *plan && pair[1].plan == *plan
                })
                .map_or(0, |i| i + 1);
            let mut has_current = false;
            for (i, window) in line.windows.iter().enumerate() {
                let last = i + 1 == line.windows.len();
                let shown = window.end > start && (line.minutes == WEEK || line.minutes == HOURS);
                if !shown && !line.main {
                    continue;
                }
                let current = last
                    && window.resets > now
                    && window.plan == *plan
                    && balance.is_some_and(|row| {
                        row.limit
                            .resets
                            .is_some_and(|reset| (reset - window.resets).abs() < HOUR)
                            || (row.limit.used == 0. && window.last().used == 0.)
                    });
                let comparable = !plan.is_empty() && window.plan == *plan && i >= compare_from;
                let size = if current && plan.is_empty() && !can_estimate_unnamed {
                    None
                } else {
                    window.size(spent)
                };
                let used = window.last().used;
                let total = spent.between(window.start, window.end.min(now));
                if line.main {
                    if current {
                        has_current = true;
                        change = plans::change(agent.app, &line.windows);
                    } else if comparable
                        && window.end <= now
                        && let Some(size) = size
                    {
                        history.push(size);
                    }
                    let mut row = json!({"app":app,"key":agent.account,
                        "account":client.account,"plan":window.plan,
                        "start":window.start,"end":window.end,"used":window.consumed(window.last()),"comparable":comparable,
                        "tokens":total.tokens,"usd":total.usd,"size":size,"current":current});
                    if let Some(why) = line.at_least(i) {
                        row["atLeast"] = json!(why);
                    }
                    past.push(row);
                }
                if shown {
                    let mut limit = json!({"models":line.models,"minutes":line.minutes,
                        "main":line.main,"start":window.start,"end":window.end,
                        "plan":window.plan,"baseline":window.baseline,"endsAtChange":window.ends_at_change,
                        "resets":window.resets,"used":used,"time":window.last().until,
                        "current":current,"size":size,
                        "curve":window.curve(spent, size.as_ref(), now)});
                    if let Some(why) = line.at_least(i) {
                        limit["atLeast"] = json!(why);
                    }
                    if line.main && current && computers.len() > 1 {
                        let split = spent.split(window.start, window.end.min(now));
                        let split = split.map(|(place, part)| {
                            json!({"computer":*computers[place],"tokens":part.tokens,"usd":part.usd})
                        });
                        limit["split"] = split.collect();
                    }
                    limits.push(limit);
                }
            }
            if line.main {
                // A fresh zero balance may precede the first reading of the new period.
                if (!plan.is_empty() && (balance.is_some() || agent.signed))
                    || (can_estimate_unnamed && plan.is_empty() && has_current)
                {
                    trailing = Some(trailing::estimate(line, plan, now));
                }
                trend = trailing::trend(line, start, now, trailing.as_ref(), can_estimate_unnamed);
                if !agent.account.is_empty() && (!plan.is_empty() || can_estimate_unnamed) {
                    last_estimate = trailing::last_estimate(line, plan, &trend);
                }
                // Keep the intersecting quarter hour. The chart prorates it at the left edge.
                slots = spent.slots(start);
            }
        }
        // A client that is not installed or not signed in has nothing to show. An account that was left
        // stays until its last limit is out of the chart.
        let known = own().next().is_some() || !client.groups.is_empty();
        if known && (agent.signed || !limits.is_empty()) {
            let place = CLIENTS.iter().position(|(app, _)| *app == agent.app);
            let mut row = json!({"app":app,"key":agent.account,"signed":agent.signed,
                "account":client.account,"plan":plan,"asked":client.asked,
                "change":change,"historyMedian":plans::median(history),"trailing":trailing,
                "trend":trend,"issue":client.issue,"credits":client.credits,"left":balances,
                "limits":limits,"slots":slots});
            if let Some(sample) = trailing
                && let Some(why) = missing(agent, [sample.start, now])?
            {
                row["trailing"]["atLeast"] = json!(why);
            }
            if let Some((interval, mut estimate)) = last_estimate {
                if let Some(why) = missing(agent, interval)? {
                    estimate["atLeast"] = json!(why);
                }
                row["lastEstimate"] = estimate;
            }
            if let Some(known) = own().find_map(|line| line.known.as_ref()) {
                row["until"] = json!(known.until);
                if let Some(behind) = &known.behind {
                    row["behind"] = json!(behind);
                }
            }
            rows.push((place, !agent.here, !agent.signed, row));
        }
    }
    rows.sort_by_key(|(place, away, out, _)| (*place, *away, *out));
    let rows: Vec<_> = rows.into_iter().map(|(.., row)| row).collect();
    past.sort_by_key(|v| std::cmp::Reverse(v["start"].as_i64()));
    Ok(json!({"now":now,"start":start,"end":end,"agents":rows,"past":past}))
}
