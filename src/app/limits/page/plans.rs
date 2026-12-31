//! A provider can change the allowance without changing the reset date, or vice versa.
use super::*;

/// Apply aliases only to the report, never to the original evidence in the book.
pub(super) fn normalize(app: App, plan: &mut String) {
    plan.make_ascii_lowercase();
    let name = plan.trim();
    let key = match (app, name) {
        (_, "unknown") => "",
        (App::Codex, "pro_100") => "prolite",
        (App::Codex, "pro_200") => "pro",
        (App::Agy, "google ai pro") => "pro",
        (App::Agy, "google ai ultra") => "ultra",
        _ => name,
    };
    if plan != key {
        *plan = key.to_owned();
    }
}

/// In time order, fill missing plans from another computer to avoid false switches. Within the
/// period, prefer the last named plan before the reading, then the first after. A same-computer
/// match leaves the plan unknown. Leave unnamed logs for `windows` to assign to the preceding plan.
pub(super) fn agree(readings: &mut [(usize, Reading)]) {
    let before = named(readings, 0..readings.len());
    let after = named(readings, (0..readings.len()).rev());
    let found: Vec<_> = before
        .into_iter()
        .zip(after)
        .enumerate()
        .filter(|(at, _)| readings[*at].1.plan.is_empty() && !unnamed_log(&readings[*at].1))
        .filter_map(|(at, (before, after))| {
            let other = |from: &usize| readings[*from].0 != readings[at].0;
            let from = before.or(after).filter(other)?;
            Some((at, readings[from].1.plan.clone()))
        })
        .collect();
    for (at, plan) in found {
        readings[at].1.plan = plan;
    }
}

/// Anonymous rejection logs can confirm exhaustion without identifying a tier.
fn unnamed_log(reading: &Reading) -> bool {
    reading.account.is_empty() && reading.plan.is_empty()
}

/// For each reading the nearest one in this order that names the plan of the same period.
fn named(readings: &[(usize, Reading)], order: impl Iterator<Item = usize>) -> Vec<Option<usize>> {
    let mut nearest = vec![None; readings.len()];
    let mut periods = Vec::<(i64, usize)>::new();
    for at in order {
        let reading = &readings[at].1;
        let same = |(resets, _): &&mut (i64, usize)| (*resets - reading.resets).abs() < HOUR;
        let period = periods.iter_mut().rev().find(same);
        if reading.plan.is_empty() {
            nearest[at] = period.map(|(_, from)| *from);
        } else {
            match period {
                Some((_, from)) => *from = at,
                None => periods.push((reading.resets, at)),
            }
        }
    }
    nearest
}

/// Read in observation order. A new plan can even have an earlier scheduled reset.
pub(super) fn windows(readings: impl AsRef<[Reading]>, spent: &Used) -> Vec<Window> {
    let mut ordered: Vec<_> = readings
        .as_ref()
        .iter()
        .filter(|r| r.time >= r.resets - r.minutes * MINUTE - HOUR && r.time <= r.resets)
        .collect();
    ordered.sort_by_key(|r| (r.time, r.until));
    // Idle zeros borrow the previous reset. Drop late echoes of that exhausted period before
    // restart looks ahead, even after a single zero.
    let mut exhausted = None;
    let mut returned = false;
    ordered.retain(|r| {
        if r.used == 0. {
            returned = !r.account.is_empty() && exhausted == Some(r.resets);
        } else {
            if returned && r.account.is_empty() && r.used == 100. && exhausted == Some(r.resets) {
                return false;
            }
            returned = false;
            exhausted = (r.used == 100.).then_some(r.resets);
        }
        true
    });
    let mut windows = Vec::<Window>::new();
    for (i, &reading) in ordered.iter().enumerate() {
        let nominal = reading.resets - reading.minutes * MINUTE;
        let mut start = nominal;
        let mut baseline = 0.;
        if let Some((old, earlier)) = windows.split_last_mut() {
            let same_reset = (old.resets - reading.resets).abs() < HOUR;
            let changed = old.plan != reading.plan && !(same_reset && unnamed_log(reading));
            let starts_after = nominal >= old.last().until - MINUTE;
            if changed {
                // A lagging session can still echo the plan and reset of a superseded
                // period. A direct response or a new reset can confirm a real return.
                if reading.account.is_empty()
                    && !same_reset
                    && earlier.iter().rev().any(|period| {
                        period.plan == reading.plan && (period.resets - reading.resets).abs() < HOUR
                    })
                {
                    continue;
                }
                // Use the new period only if its start is consistent with both observations.
                // Otherwise the first new reading is a baseline, never a charge or a free refill.
                let fresh =
                    starts_after && (!same_reset || (old.resets - reading.resets).abs() > MINUTE);
                if !fresh {
                    start = reading.time;
                    baseline = reading.used;
                }
                old.ends_at_change = true;
            } else if same_reset {
                let next = ordered
                    .get(i + 1)
                    .copied()
                    .filter(|r| r.plan == reading.plan && (r.resets - reading.resets).abs() < HOUR);
                let Some(restart) = old.restart(reading, next, spent) else {
                    old.add(reading.clone());
                    continue;
                };
                start = restart;
                // A sustained partial adjustment with no observed zero does not prove
                // the counter restarted at zero. Recalibrate from the first lower sample.
                if reading.used > 0. && old.last().used < 100. {
                    old.ends_at_change = true;
                    start = reading.time;
                    baseline = reading.used;
                }
            } else if reading.resets < old.resets {
                continue;
            } else if old.last().used == 0. && old.readings.len() == 1 {
                // `books::returns` assigns idle zeros to the previous reset. Anchor the estimate at
                // first use, when the provider announces the new reset.
                let boundary = earlier.last_mut();
                let first = boundary
                    .as_ref()
                    .map_or(nominal, |v| v.last().until.max(nominal));
                old.start = first.min(reading.time);
                if let Some(previous) = boundary {
                    previous.end = previous.resets.min(old.start);
                }
                old.resets = reading.resets;
                old.end = reading.resets;
                old.readings.clear();
                old.readings.push(reading.clone());
                continue;
            } else if !starts_after {
                start = reading.time;
                baseline = reading.used;
            }
            start = start.max(old.last().time).min(reading.time);
            old.end = old.end.min(start);
        }
        windows.push(Window {
            plan: reading.plan.clone(),
            baseline,
            ends_at_change: false,
            start,
            end: reading.resets,
            resets: reading.resets,
            readings: vec![reading.clone()],
        });
    }
    windows
}

// Tiers are used only for the direction label. The allowance always comes from readings.
fn direction(app: App, before: &str, after: &str) -> &'static str {
    if after.is_empty() {
        return if app == App::Agy {
            "Plan not reported"
        } else {
            "Plan unknown"
        };
    }
    if before == after {
        return "New allowance";
    }
    let tiers: &[&str] = match app {
        App::Codex => &["free", "go", "plus", "prolite", "pro", "pro_500"],
        App::Claude => &["free", "pro", "max_5x", "max_20x"],
        App::Agy => &["free", "pro", "ultra"],
    };
    let rank = |plan: &str| tiers.iter().position(|tier| *tier == plan);
    match (rank(before), rank(after)) {
        (Some(a), Some(b)) if a < b => "Upgrade",
        (Some(a), Some(b)) if a > b => "Downgrade",
        _ => "Plan changed",
    }
}

pub(super) fn change(app: App, windows: &[Window]) -> Option<Value> {
    let [.., old, new] = windows else { return None };
    if !old.ends_at_change || old.plan.is_empty() {
        return None;
    }
    let action = direction(app, &old.plan, &new.plan);
    let fresh = new.baseline == 0. && (new.resets - old.resets).abs() > MINUTE;
    Some(json!({
        "at":new.start, "before":old.plan, "after":new.plan,
        "previous":old.last().used, "baseline":new.baseline, "fresh":fresh,
        "blocked":new.baseline >= 100., "action":action
    }))
}

/// The caller already isolated the account, model family, duration and plan.
pub(super) fn median(mut history: Vec<Size>) -> Option<Value> {
    history.retain(|s| s.readings >= 3 && s.used >= ENOUGH);
    let count = history.len();
    if count == 0 {
        return None;
    }
    let mut middle = |amount: fn(&Size) -> f64| {
        history.sort_unstable_by(|a, b| amount(a).total_cmp(&amount(b)));
        (amount(&history[(count - 1) / 2]) + amount(&history[count / 2])) * 0.5
    };
    let tokens = middle(|s| s.tokens);
    let usd = middle(|s| s.usd);
    Some(json!({"count":count,"tokens":tokens,"usd":usd}))
}
