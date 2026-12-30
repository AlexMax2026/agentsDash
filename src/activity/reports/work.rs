//! When the user works: every message they sent themself, over all history. Tokens would also count
//! the hours in which agents run alone.
use super::{
    history::charts::{HeatScale, Steps},
    report_lost,
};
use crate::{
    history::store::read::{Filter, Part, Reach, Snapshot},
    infra::paths::Paths,
};
use anyhow::Result;
use chrono::{DateTime, Datelike, TimeZone, Timelike};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorkScope {
    pub app: String,
    pub project: String,
    pub model: String,
    pub search: String,
    /// Also the quarter hours themselves, for command line users.
    pub slots: bool,
    /// Whose statistics: empty for all computers, "here" for this one, or an identifier.
    pub computer: String,
}

/// Messages by the start of their quarter of an hour.
type Slots = BTreeMap<i64, i64>;

/// The messages of each hour of the week, on the clock of this computer. Subagents get their
/// messages from the session that started them, so those are left out. A message belongs to every
/// model that answered in its turn.
pub fn work(paths: &Paths, s: &WorkScope) -> Result<Value> {
    let term = s.search.trim().to_lowercase();
    let snapshot = Snapshot::open_wide_for(paths, &Reach::new(paths, &s.computer)?)?;
    let chosen = snapshot.select(&Filter {
        app: &s.app,
        project: &s.project,
        model: &s.model,
        ..Filter::default()
    })?;
    let subagents = snapshot.subagents()?;
    let always = [i64::MIN, i64::MAX];
    let found = snapshot.spread_parts(&always, &chosen, |snapshot, slots: &mut Slots, part| {
        let own = part.sums.person > 0 && !subagents.contains(&part.session);
        if own && (term.is_empty() || matches(snapshot, part, &term)?) {
            *slots.entry(part.slot).or_default() += part.sums.person;
        }
        Ok(())
    })?;
    let mut slots = Slots::new();
    for (slot, messages) in found.into_iter().flatten() {
        *slots.entry(slot).or_default() += messages;
    }
    let mut result = week(&slots, &chrono::Local);
    if s.slots {
        result["slots"] = json!(slots.into_iter().collect::<Vec<_>>());
    }
    report_lost(&snapshot, &mut result)?;
    Ok(result)
}

pub(super) fn week<Tz: TimeZone>(slots: &Slots, zone: &Tz) -> Value {
    let mut messages = [0; 7 * 24];
    let mut days = vec![BTreeSet::new(); messages.len()];
    for (&slot, &count) in slots {
        let Some(time) = DateTime::from_timestamp_millis(slot) else {
            continue;
        };
        let time = time.with_timezone(zone);
        let hour = (time.weekday().num_days_from_monday() * 24 + time.hour()) as usize;
        messages[hour] += count;
        days[hour].insert(time.date_naive());
    }
    let highest = |values: &[i64]| {
        let high = values.iter().copied().max().filter(|&high| high > 0)?;
        values.iter().position(|&value| value == high)
    };
    let weekdays: Vec<i64> = messages.chunks(24).map(|day| day.iter().sum()).collect();
    // Even steps make habits stand out. The calendar has to keep its quiet days visible instead.
    let scale = HeatScale::new(&messages, Steps::Even);
    let cells = messages.iter().zip(&days);
    json!({"cells": cells.map(|(&messages, days)| (messages, days.len())).collect::<Vec<_>>(),
        "since": slots.keys().next(), "total": messages.iter().sum::<i64>(),
        "peak": highest(&messages), "day": highest(&weekdays),
        "levels": messages.iter().map(|&value| scale.level(value)).collect::<Vec<_>>(),
        "top": scale.top()})
}

/// Expects `term` to already be lowercase.
fn matches(snapshot: &Snapshot, part: &Part, term: &str) -> Result<bool> {
    let session = snapshot.session(part.session)?;
    for &profile in part.profiles {
        let profile = snapshot.profile(profile)?;
        let text = [
            session.app.label(),
            &snapshot.name(profile.project)?,
            &session.thread,
            &snapshot.name(profile.model)?,
        ];
        if text.join(" ").to_lowercase().contains(term) {
            return Ok(true);
        }
    }
    Ok(false)
}
