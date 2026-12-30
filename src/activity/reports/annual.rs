//! A calendar year from a single History snapshot. Only aggregate values leave the store.
use super::{
    App, Bucket, EMPTY, Named, Query, Snapshot,
    history::{self, charts},
    metrics::PlotBucket,
    parts::Point,
    report_lost, work,
};
use crate::{
    history::store::{
        link::CLASSES,
        read::{Filter, Reach, Selection, days, rows},
        segment::Want,
    },
    infra::paths::Paths,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The January window finishes the previous edition, even across a leap year.
pub fn annual(paths: &Paths, now: DateTime<Local>) -> Result<Value> {
    let year = match (now.month(), now.day()) {
        (12, 25..=31) => now.year(),
        (1, 1..=7) => now.year() - 1,
        _ => return Ok(json!({"year":null})),
    };
    let january = |y| {
        Local
            .with_ymd_and_hms(y, 1, 1, 0, 0, 0)
            .earliest()
            .context("Invalid start of year")
    };
    let start = january(year)?;
    let end = january(year + 1)?;
    let last = if now < end {
        now.ordinal0()
    } else {
        (end.date_naive() - start.date_naive()).num_days() as u32 - 1
    };
    let reach = Reach::new(paths, "")?;
    let snapshot = Snapshot::open_for(paths, &reach)?;
    let devices = reach
        .computers()
        .iter()
        .filter(|c| c.state != "incomplete")
        .count()
        .max(1);
    let selection = snapshot.select(&Filter::default())?;
    let subagents = snapshot.subagents()?;
    let cuts = [
        start.timestamp_millis(),
        end.timestamp_millis().min(now.timestamp_millis() + 1),
    ];
    let mut edges = Vec::with_capacity(last as usize + 2);
    // Clip events to now, but keep the same local midnight edges as History.
    for i in 0..=last + 1 {
        edges.push(
            start
                .checked_add_days(chrono::Days::new(i.into()))
                .context("Invalid calendar day")?
                .timestamp_millis(),
        );
    }
    let mut days: Vec<Point> = (0..=last).map(|_| Point::default()).collect();
    let mut months = vec![BTreeMap::<&str, i64>::new(); 12];
    let mut slots = BTreeMap::new();
    let mut projects = BTreeMap::<_, Option<i64>>::new();
    let mut attribution = BTreeMap::<_, BTreeMap<&str, i64>>::new();
    snapshot.parts(
        &Query {
            cuts: &cuts,
            selection: &selection,
            sums: true,
        },
        |part| {
            let at = Local
                .timestamp_millis_opt(part.first())
                .single()
                .context("Invalid activity time")?;
            let named = Named::new(&snapshot, None, part)?;
            named.plot(&mut days[at.ordinal0() as usize]);
            let profile = snapshot.profile(part.profiles[0])?;
            let app = App::from_number(profile.app)
                .context("Unknown agent")?
                .label();
            let tokens = part.sums.total.unwrap_or_default();
            *months[at.month0() as usize].entry(app).or_default() += tokens;
            if profile.project != EMPTY {
                let name = snapshot.name(profile.project)?;
                if !name.is_empty() {
                    let total = projects.entry(name).or_default();
                    if let Some(value) = part.sums.total {
                        *total = Some(total.unwrap_or_default().saturating_add(value));
                    }
                }
            }
            // A response has exactly one model. For a model seen in multiple clients
            // the leading client supplies the bar color, never the value of the bar.
            for (_, model) in &named.models {
                *attribution
                    .entry(model.clone())
                    .or_default()
                    .entry(app)
                    .or_default() += tokens;
            }
            if part.sums.person > 0 && !subagents.contains(&part.session) {
                *slots.entry(part.slot).or_default() += part.sums.person;
            }
            Ok(())
        },
    )?;
    let boundaries = history::week_boundaries(&edges)?;
    let mut range = charts::Range::default();
    let mut running = Point::default();
    for day in &days {
        running.merge(day);
        history::record_day(&mut range, day, &running, &boundaries);
    }
    let weeks: Vec<_> = boundaries.iter().map(|&i| edges[i]).collect();
    range.week_boundaries = boundaries;
    let chart = charts::calendar(&range.days, false, charts::Metric::Tokens);
    let mut cumulative = charts::bars(&range, &edges, true, charts::Metric::Tokens, true);
    cumulative["weeks"] = json!(weeks);
    let PlotBucket {
        stats: all,
        apps,
        models,
    } = running.plot;
    let peak = days
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, day)| day.plot.stats.tokens.unwrap_or(0) > 0)
        .max_by_key(|(_, day)| day.plot.stats.tokens)
        .map(|(i, day)| {
            let span = [edges[i], edges[i + 1].min(cuts[1])];
            let sent = slots.range(span[0]..span[1]).map(|(_, n)| *n).sum();
            peak_day(&snapshot, &selection, span, i, day, sent)
        })
        .transpose()?;
    let rhythm = work::week(&slots, &Local);
    let messages: Vec<_> = rhythm["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|cell| &cell[0])
        .collect();
    let mut active = 0;
    let mut streak = 0;
    let mut streak_end = 0;
    let mut run = 0;
    let mut dates = Vec::with_capacity(last as usize + 1);
    for (i, day) in days.iter().enumerate() {
        if !day.plot.stats.active() {
            run = 0;
            dates.push(Value::Null);
            continue;
        }
        active += 1;
        run += 1;
        if run > streak {
            streak = run;
            streak_end = i;
        }
        let [bytes, tokens, minutes, sessions, models] = day.plot.stats.amounts();
        let agents: BTreeMap<_, _> = day
            .plot
            .apps
            .iter()
            .map(|(name, b)| (name, json!({"tokens":b.tokens})))
            .collect();
        dates.push(json!({
            "bytes": bytes, "tokens": tokens, "minutes": minutes,
            "sessions": sessions, "models": models, "agents": agents
        }));
    }
    let months: Vec<_> = months
        .into_iter()
        .map(|rows| {
            let total = rows.values().sum::<i64>();
            let agents: BTreeMap<_, _> = rows
                .into_iter()
                .map(|(id, n)| (id, json!({"tokens":n})))
                .collect();
            json!({"tokens":total,"agents":agents})
        })
        .collect();
    let ranks = |rows: BTreeMap<String, Bucket>| {
        rows.into_iter()
            .map(|(name, b)| {
                let app = attribution
                    .get(name.as_str())
                    .and_then(|counts| counts.iter().max_by_key(|(_, value)| **value))
                    .map(|(id, _)| *id);
                json!({
                    "name": name, "sessions": b.threads.len(), "tokens": b.tokens,
                    "responses": b.responses, "app": app
                })
            })
            .collect::<Vec<_>>()
    };
    let projects: Vec<_> = projects
        .into_iter()
        .map(|(name, tokens)| json!({"name": name.as_ref(), "tokens": tokens}))
        .collect();
    let totals = all.value();
    let fresh = totals["input"]
        .as_i64()
        .zip(totals["cached"].as_i64())
        .and_then(|(input, cached)| (input >= cached).then_some(input - cached));
    let mut result = json!({
        "year": year, "last": last, "peak":peak,"cumulative":cumulative, "dates": dates, "months": months,
        "days": active, "devices": devices, "chart": chart, "streak": streak, "streakEnd": streak_end,
        "workLevels": rhythm["levels"], "messages": messages,
        "totals": totals, "sessions": all.threads.len(), "tokens": all.tokens,
        "models": ranks(models), "apps": ranks(apps), "projects": projects,
        "fresh": fresh, "books": fresh.map(|n| n as f64 * 0.75 / 75000.0)
    });
    report_lost(&snapshot, &mut result)?;
    Ok(result)
}

/// Only the busiest day needs individual tool categories. Read its statistic
/// columns, never message text, commands, paths or tool arguments.
fn peak_day(
    snapshot: &Snapshot,
    selection: &Selection,
    range: [i64; 2],
    index: usize,
    day: &Point,
    messages: i64,
) -> Result<Value> {
    let mut calls = [0u64; CLASSES.len()];
    let mut hours = [0i64; 24];
    let mut projects = BTreeMap::<_, i64>::new();
    snapshot.each_session(
        range,
        days(range),
        selection,
        Want::default(),
        false,
        |_, segments| {
            for segment in segments {
                let scan = &segment.scan;
                for row in rows(scan) {
                    if !(range[0]..range[1]).contains(&row.time) {
                        continue;
                    }
                    let Some(&profile) = scan
                        .profiles(scan.linked[row.at])
                        .iter()
                        .find(|&&id| selection.has(id))
                    else {
                        continue;
                    };
                    if row.counted.kind.is_tool() {
                        calls[usize::from(row.counted.class)] += 1;
                    }
                    if let Some(n) = row.counted.usage.and_then(|usage| usage.total) {
                        let at = Local
                            .timestamp_millis_opt(row.time)
                            .single()
                            .context("Invalid activity time")?;
                        hours[at.hour() as usize] += n;
                        let project = snapshot.profile(profile)?.project;
                        if project != EMPTY {
                            *projects.entry(snapshot.name(project)?).or_default() += n;
                        }
                    }
                }
            }
            Ok(())
        },
    )?;
    let project = projects.iter().max_by_key(|(_, v)| **v);
    let stats = day.plot.stats.value();
    Ok(json!({
        "index":index, "hours":hours, "calls":calls, "messages":messages,
        "project":project.map(|(id,_)|id.as_ref()), "projectTokens":project.map(|(_,n)|n),
        "tools":stats["tools"],"responses":stats["responses"]
    }))
}
