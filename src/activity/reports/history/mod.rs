//! History and Model: days, hours and sessions of ranges up to years. Everything is added up from
//! the sums of each quarter hour, so a reply is computed anew every time and nothing is stored.
//!
//! ```text
//! range     a point per local day, per calendar week, and running totals
//! hours     a point per hour of one day         recent    the same for the last 24 hours
//! sessions  a page of the sessions of a day     models    usage and cost by model, see `super::model`
//! ```
//!
//! A range can have `charts` in place of the running totals, see `charts`.
//!
//! A reply can have a `revision`. A caller that sends it back with the same question gets only what
//! changed since then: `unchanged` without any numbers, as those that it has still hold, or for a
//! range `incremental` with the points that a changed day touches. It ends with the revision of the
//! store of each computer that counts, because every one of them changes on its own.
pub(super) mod charts;

use super::{
    Answers, Scope, Visible, answers, chart, chosen, collect, heartbeat,
    metrics::{Bucket, PlotBucket, rank},
    model,
    parts::{Named, Point, Points},
    report_lost,
    requests::{Requests, visible},
    sessions, sources,
    status::others,
    stored,
};
use crate::{
    activity::totals,
    history::store::{
        DAY,
        read::{Moment, Reach, Selection, Snapshot, days},
    },
    infra::paths::Paths,
};
use anyhow::{Context, Result, ensure};
use chrono::{Datelike, Local, TimeZone};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Rises when the same events give another reply.
const VERSION: u8 = 3;

pub(super) fn report(
    paths: &Paths,
    s: &Scope,
    reach: &Reach,
    active: bool,
    wide: bool,
) -> Result<Value> {
    validate(s)?;
    let mut snapshot = Snapshot::open_for(paths, reach)?;
    // What Claude Code did not itemize can change without an event.
    let compared = |snapshot: &Snapshot| -> Result<Option<i64>> {
        Ok(match s.history.as_str() {
            "models" => totals::history::version(snapshot)?,
            _ => None,
        })
    };
    let mut held = held(&snapshot, s, compared(&snapshot)?)?;
    // The other connections are opened only for an answer that has to be computed. They can see a
    // later state of the store, so they decide again what it has.
    if wide && !held.all {
        snapshot = Snapshot::open_wide_for(paths, reach)?;
        held = self::held(&snapshot, s, compared(&snapshot)?)?;
    }
    answer(&snapshot, paths, s, reach, active, held)
}

/// What a caller that sent a revision already has of the reply.
struct Held {
    /// The revision of the reply. None for one that is always computed.
    revision: Option<String>,
    /// Every number of the reply.
    all: bool,
    /// For a range that changed, the intervals that did.
    changed: Option<Vec<bool>>,
}

fn held(snapshot: &Snapshot, s: &Scope, compared: Option<i64>) -> Result<Held> {
    let mut held = Held {
        revision: None,
        all: false,
        changed: None,
    };
    let moments = snapshot.moments()?;
    let Some(mut question) = question(&moments, s, compared)? else {
        return Ok(held);
    };
    if snapshot.has_books() {
        // Weeks and days are those of the local clock.
        for edge in [s.edges[0], s.edges[s.edges.len() - 1]] {
            let at = Local
                .timestamp_millis_opt(edge)
                .earliest()
                .context("Invalid range")?;
            question.push_str(&format!("z{}", at.offset().local_minus_utc()));
        }
    }
    let current = moments.iter().map(|moment| moment.revision);
    let ends: String = current.clone().map(|now| format!("-{now}")).collect();
    held.revision = Some(format!("{question}{ends}"));
    if let Some(known) = known(&moments, &question, &s.revision) {
        let mask = changes(snapshot, &s.edges, &known)?;
        // The first record of a model can be outside of the range.
        held.all = match s.history.as_str() {
            "models" => known.into_iter().eq(current),
            _ => !mask.contains(&true),
        };
        if held.all {
            held.revision = Some(s.revision.clone());
        } else {
            held.changed = (s.history == "range").then_some(mask);
        }
    }
    Ok(held)
}

fn answer(
    snapshot: &Snapshot,
    paths: &Paths,
    s: &Scope,
    reach: &Reach,
    active: bool,
    held: Held,
) -> Result<Value> {
    let range = chart(s)?;
    let (heartbeat, current) = heartbeat(snapshot, active)?;
    let mut result = json!({"version":2,"needsRestart":active&&!current,"active":active,"heartbeat":heartbeat,
        "sources":sources(snapshot)?,"apps":[],"models":[],"threads":[],"groups":[],
        "evidence":[],"points":[],"records":[],
        "weeklyPoints":[],"cumulativePoints":[],"recordCount":0,"stored":stored(snapshot)?});
    reach.describe(&mut result);
    others(paths, &s.computer, &mut result)?;
    if let Some(revision) = held.revision {
        result["revision"] = json!(revision);
    }
    if held.all {
        result["unchanged"] = json!(true);
        if s.with_total {
            let total = total(snapshot, s, &chosen(snapshot, s)?)?;
            result["total"] = total.value();
            result["threadCount"] = json!(total.threads.len());
        }
        return finish(snapshot, result);
    }
    let chosen = chosen(snapshot, s)?;
    let changed = held.changed;
    match s.history.as_str() {
        "range" => {
            if changed.is_some() {
                result["incremental"] = json!(true);
            }
            let daily = points(snapshot, s, &chosen)?;
            series(&mut result, s, daily, changed.as_deref())?;
        }
        "models" => model::write(snapshot, s, &chosen, &mut result)?,
        "sessions" => {
            let (report, _) = collect(snapshot, s, &chosen, false, None)?;
            let visible = Visible {
                range,
                kept: snapshot.select(&visible(s))?,
            };
            result["total"] = report.total.value();
            let rows = &report.sessions;
            sessions(snapshot, s, &chosen, &visible, rows, &mut result)?;
            snapshot.describe_sessions(reach, &mut result, None)?;
        }
        _ => {
            let hours = points(snapshot, s, &chosen)?;
            let mut all = Point::default();
            for hour in &hours {
                all.merge(hour);
            }
            write_totals(&mut result, all);
            result["points"] = hours
                .into_iter()
                .zip(s.edges.windows(2))
                .map(|(hour, bounds)| hour.value(bounds[0], bounds[1], None))
                .collect();
        }
    }
    finish(snapshot, result)
}

fn validate(s: &Scope) -> Result<()> {
    ensure!(
        !s.log
            && !s.cumulative
            && s.trailing_ms.is_none()
            && matches!(
                s.history.as_str(),
                "range" | "hours" | "recent" | "sessions" | "models"
            ),
        "Expected a History view"
    );
    ensure!(
        !s.charts || s.history == "range",
        "Charts are only for a History range"
    );
    ensure!(
        s.prices.is_none() || (s.history == "models" && !s.calendar),
        "Model prices are only supported in interval and model reports"
    );
    ensure!(
        plain(s) || s.history != "models",
        "Model reports only filter by app, project and model"
    );
    ensure!(
        if s.history == "models" {
            (s.bar > 0) != s.calendar_weeks
        } else {
            s.bar == 0 && !s.calendar_weeks
        },
        "Only model reports take a bar size or calendarWeeks, and they need exactly one"
    );
    Ok(())
}

/// Only the filters for app, project and model are in use.
fn plain(s: &Scope) -> bool {
    s.search.is_empty()
        && s.context.is_none()
        && [
            &s.content,
            &s.direction,
            &s.signal,
            &s.thread,
            &s.state,
            &s.window,
        ]
        .iter()
        .all(|filter| filter.is_empty())
}

/// What a revision is valid for. None for a reply that is always computed: the last 24 hours move on
/// before they repeat, the status of a session changes while time passes, and without a computer
/// there is nothing to compute.
fn question(moments: &[Moment], s: &Scope, compared: Option<i64>) -> Result<Option<String>> {
    let repeats = match s.history.as_str() {
        // Live session state changes even without a new stored event.
        "range" | "hours" | "models" => true,
        _ => false,
    };
    if !repeats || !plain(s) || moments.is_empty() {
        return Ok(None);
    }
    let mut hash = blake3::Hasher::new();
    let stores = moments.iter().map(|moment| {
        let computer = moment.computer.as_deref();
        (computer, moment.generation, moment.rule)
    });
    let stores = (VERSION, stores.collect::<Vec<_>>());
    let filters = (&s.app, &s.project, &s.model);
    let page = (s.offset, s.session_order);
    // Only a model report has bars, costs and what was compared.
    let costs = (
        s.bar,
        s.calendar_weeks,
        s.prices.as_ref().map(|prices| &prices.digest),
        compared,
    );
    let question = (stores, &s.history, &s.edges, filters, page, costs, s.charts);
    serde_json::to_writer(&mut hash, &question)?;
    Ok(Some(hash.finalize().to_hex().to_string()))
}

/// The states of the stores that a revision stands for, if it belongs to this question. A store that
/// was replaced by an older copy of itself has not reached its own yet.
fn known(moments: &[Moment], question: &str, revision: &str) -> Option<Vec<i64>> {
    let known = revision.strip_prefix(question)?.strip_prefix('-')?;
    let known = known.split('-').map(|revision| revision.parse().ok());
    let known = known.collect::<Option<Vec<i64>>>()?;
    let reached = known.len() == moments.len()
        && (known.iter().zip(moments)).all(|(&known, moment)| known <= moment.revision);
    reached.then_some(known)
}

/// The intervals that a day touches which changed after `known`. Days of the store are in UTC.
fn changes(snapshot: &Snapshot, edges: &[i64], known: &[i64]) -> Result<Vec<bool>> {
    let count = edges.len() - 1;
    let mut changes = vec![false; count];
    for day in snapshot.changed_days(days([edges[0], edges[count]]), known)? {
        let start = i64::from(day) * DAY;
        let first = edges.partition_point(|&edge| edge <= start);
        let until = edges.partition_point(|&edge| edge < start + DAY);
        changes[first.saturating_sub(1)..until.min(count)].fill(true);
    }
    Ok(changes)
}

/// Adds how many events the numbers miss because their sums are damaged.
fn finish(snapshot: &Snapshot, mut result: Value) -> Result<Value> {
    report_lost(snapshot, &mut result)?;
    Ok(result)
}

fn total(snapshot: &Snapshot, s: &Scope, chosen: &Selection) -> Result<Bucket> {
    let mut total = Bucket::default();
    for part in snapshot.spread_parts(&s.edges, chosen, |snapshot, total: &mut Bucket, part| {
        Named::new(snapshot, None, part)?.add(total);
        Ok(())
    })? {
        total.merge(&part);
    }
    Ok(total)
}

fn points(snapshot: &Snapshot, s: &Scope, chosen: &Selection) -> Result<Vec<Point>> {
    let found =
        if let Answers::Sums(search) = answers(snapshot, s, false)? {
            snapshot.spread_parts(&s.edges, chosen, |snapshot, points: &mut Points, part| {
                match &search {
                    Some(search) if !search.matches_part(snapshot, part)? => Ok(()),
                    _ => points.add(snapshot, s, part),
                }
            })?
        } else {
            let requests = Requests::new(snapshot, s, &s.edges, chosen.clone())?;
            snapshot.spread(requests.context(), |snapshot, days| {
                let mut points = Points::default();
                requests.visit(snapshot, days, |found| {
                    found.parts(|part| points.add(snapshot, s, part))
                })?;
                Ok(points)
            })?
        };
    let mut points = Points::default();
    for part in found {
        points.merge(part);
    }
    Ok(points.list(s))
}

fn write_totals(result: &mut Value, all: Point) {
    let Point { plot, shared } = all;
    result["total"] = plot.stats.value();
    result["threadCount"] = json!(plot.stats.threads.len());
    result["apps"] = Value::Array(rank(plot.apps));
    result["models"] = Value::Array(rank(plot.models));
    result["shared"] = shared.value();
}

fn slice(point: &Point) -> charts::Slice {
    let PlotBucket {
        stats,
        apps,
        models,
    } = &point.plot;
    let rows = |rows: &BTreeMap<String, Bucket>| {
        let row = |(name, bucket): (&String, &Bucket)| (name.clone(), bucket.amounts());
        rows.iter().map(row).collect()
    };
    let shared = point.shared.bytes().map(|(models, bytes)| {
        let models = models.iter().map(|name| name.to_string()).collect();
        (models, bytes)
    });
    charts::Slice {
        total: stats.amounts(),
        apps: rows(apps),
        models: rows(models),
        shared: shared.collect(),
    }
}

/// Day edge indices of Monday–Sunday weeks, clipped to the supplied local day edges.
/// Use the ISO week year too, so January 1 does not split a week.
pub(super) fn week_boundaries(edges: &[i64]) -> Result<Vec<usize>> {
    let days = edges.len() - 1;
    let mut cuts = vec![0];
    let mut previous = None;
    for (i, &edge) in edges[..days].iter().enumerate() {
        let week = Local
            .timestamp_millis_opt(edge)
            .single()
            .context("Invalid local date in History")?
            .iso_week();
        if previous.replace(week).is_some_and(|old| old != week) {
            cuts.push(i);
        }
    }
    cuts.push(days);
    Ok(cuts)
}

/// History and Annual take the same snapshot of each completed calendar week.
pub(super) fn record_day(range: &mut charts::Range, day: &Point, running: &Point, cuts: &[usize]) {
    range.days.push(slice(day));
    range.active.push(day.plot.stats.active());
    range.running.push(running.plot.stats.amounts());
    if range.days.len() == cuts[range.reached.len() + 1] {
        range.reached.push(slice(running));
    }
}

/// All series of a range, or only the points that a changed interval touches. Charts are whole, and
/// take the place of the running totals.
fn series(
    result: &mut Value,
    s: &Scope,
    daily: Vec<Point>,
    changed: Option<&[bool]>,
) -> Result<()> {
    let edges = &s.edges;
    let cuts = week_boundaries(edges)?;
    let mut range = s.charts.then(charts::Range::default);
    let mut running = Point::default();
    let first = changed
        .and_then(|mask| mask.iter().position(|&v| v))
        .unwrap_or(0);
    let mut weekly = Vec::new();
    let mut points = Vec::new();
    let mut cumulative = Vec::new();
    let mut groups = Vec::new();
    for &[start, end] in cuts.array_windows() {
        let touched = changed.is_none_or(|mask| mask[start..end].contains(&true));
        if !touched && range.is_none() {
            continue;
        }
        let mut bucket = Point::default();
        for day in &daily[start..end] {
            bucket.merge(day)
        }
        if let Some(range) = &mut range {
            range.weeks.push(slice(&bucket));
        }
        if touched {
            weekly.push(bucket.value(edges[start], edges[end], None));
        }
    }
    for (i, day) in daily.into_iter().enumerate() {
        // Even a delta needs the complete range's distinct sessions and minutes per group.
        running.merge(&day);
        if let Some(range) = &mut range {
            record_day(range, &day, &running, &cuts);
        }
        if i < first {
            continue;
        }
        let touched = changed.is_none_or(|mask| mask[i]);
        if range.is_some() {
            if touched {
                points.push(day.value(edges[i], edges[i + 1], None));
            }
            continue;
        }
        // Keep cumulativePoints' existing interval breakdowns intact for report clients.
        groups.push(running.cumulative_groups(edges[i], &day));
        let mut point = day.value(edges[i], edges[i + 1], None);
        if touched {
            points.push(point.clone())
        }
        point["stats"] = running.plot.stats.value();
        cumulative.push(point);
    }
    write_totals(result, running);
    result["points"] = Value::Array(points);
    result["weeklyPoints"] = Value::Array(weekly);
    if let Some(mut range) = range {
        range.week_boundaries = cuts;
        let mut charts = charts::charts(&range, edges, &charts::Metric::ALL);
        // The sparklines of a cumulative view show what was reached by each day.
        charts["running"] = charts::Metric::ALL
            .into_iter()
            .map(|metric| {
                let reached = range.running.iter().map(|amounts| amounts[metric as usize]);
                (metric.key().to_owned(), json!(reached.collect::<Vec<_>>()))
            })
            .collect::<serde_json::Map<_, _>>()
            .into();
        result["charts"] = charts;
        let result = result.as_object_mut().expect("a reply is an object");
        result.remove("cumulativePoints");
    } else {
        result["cumulativePoints"] = Value::Array(cumulative);
        result["cumulativeGroups"] = Value::Array(groups);
    }
    Ok(())
}
