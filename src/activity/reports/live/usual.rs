//! How long each step takes and where the time goes on this computer, and how much all of them use,
//! measured over the last seven days.
use super::{
    super::{Prices, report_lost},
    COLUMNS, column,
    logs::Logs,
    rows::Rows,
    threads::{Loader, Spend, roots},
    waits::{WAITS, pieces, split, thought},
};
use crate::{history::store::read::Snapshot, infra::paths::Paths};
use anyhow::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const SPAN: i64 = 7 * 86_400_000;
// Fewer samples say too little about the slowest one in a hundred.
const STEPS: usize = 30;
const COMPACTIONS: usize = 3;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UsualScope {
    /// The lengths of the time axis that the reader can choose from, in minutes.
    pub windows: Vec<i64>,
    pub prices: Option<Prices>,
}

fn quantile(sorted: &[i64], part: f64) -> i64 {
    sorted[((sorted.len() as f64 * part) as usize).min(sorted.len() - 1)]
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_unstable_by(f64::total_cmp);
    values.get(values.len() / 2).copied()
}

/// The median column of a time axis, and the median sum of all its columns, at the times when
/// something was used.
fn level(used: impl Iterator<Item = (i64, f64)>, width: i64, from: i64) -> Option<[f64; 2]> {
    let mut columns = BTreeMap::<i64, f64>::new();
    for (time, value) in used.filter(|(_, value)| *value > 0.) {
        *columns.entry(time.div_euclid(width)).or_default() += value;
    }
    let columns: Vec<_> = columns.into_iter().collect();
    let (mut first, mut sum) = (0, 0.);
    let mut sums = Vec::new();
    for (at, value) in &columns {
        let start = at - COLUMNS + 1;
        sum += value;
        while columns[first].0 < start {
            sum -= columns[first].1;
            first += 1;
        }
        // An axis that starts before `from` would miss some of its usage.
        if start * width >= from {
            sums.push(sum);
        }
    }
    let column = median(columns.into_iter().map(|(_, value)| value).collect())?;
    Some([column, median(sums)?])
}

pub fn usual(paths: &Paths, s: &UsualScope) -> Result<Value> {
    let snapshot = Snapshot::for_page(paths, "")?;
    let now = crate::infra::now();
    let from = now - SPAN;
    let mut rows = Rows::new(paths);
    let prices = s.prices.as_ref().map(|prices| &prices.table);
    let mut loader = Loader::new(&snapshot, prices, &mut rows);
    let mut threads = loader.load(from)?;
    let mut names = loader.names;
    let since = vec![from; threads.len()];
    Logs {
        paths,
        since: &since,
        long: None,
    }
    .classify(&mut threads, &mut names);
    let names = names.list;
    // Without its transcript, nothing tells when a thread thought and what it wrote.
    let known: Vec<_> = threads
        .iter()
        .map(|t| t.here && (t.hinted || rows.has(t.app, &t.log.path)))
        .collect();
    let mut steps = BTreeMap::<String, Vec<i64>>::new();
    let mut thinking = BTreeMap::<String, Vec<i64>>::new();
    let mut compactions = BTreeMap::<String, Vec<i64>>::new();
    for (t, &known) in threads.iter().zip(&known).filter(|(t, _)| t.here) {
        let key = |name: usize| format!("{}|{}", t.app.label(), names[name]);
        for r in &t.track.replies {
            steps.entry(key(r.model)).or_default().push(r.end - r.start);
            if known && !r.whole {
                let thought = thought(r, &t.track.calls);
                thinking.entry(key(r.model)).or_default().push(thought);
            }
        }
        for c in &t.track.calls {
            if let (Some(end), Some(_)) = (c.end, c.failed) {
                steps.entry(key(c.tool)).or_default().push(end - c.start);
            }
        }
        // A conversation only shrinks when it is compacted.
        for w in t.spend.windows(2) {
            if w[0].model == w[1].model && w[0].input >= 100_000 && w[1].input < w[0].input / 2 {
                let sizes = compactions.entry(key(w[0].model)).or_default();
                sizes.push(w[0].input);
            }
        }
    }
    steps.retain(|_, v| v.len() >= STEPS);
    thinking.retain(|_, v| v.len() >= STEPS);
    compactions.retain(|_, v| v.len() >= COMPACTIONS);
    let steps: BTreeMap<_, _> = steps
        .into_iter()
        .map(|(name, mut v)| {
            v.sort_unstable();
            (name, [0.5, 0.95, 0.99].map(|p| quantile(&v, p)))
        })
        .collect();
    let middle = |lists: BTreeMap<String, Vec<i64>>| -> BTreeMap<_, _> {
        let middle = |(name, mut v): (_, Vec<_>)| {
            v.sort_unstable();
            (name, quantile(&v, 0.5))
        };
        lists.into_iter().map(middle).collect()
    };

    // A session counts once at any moment, however many subagents it has.
    let mut sessions = BTreeMap::<usize, Vec<_>>::new();
    for (i, root) in roots(&threads)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| known[*i])
    {
        let session = sessions.entry(root).or_default();
        session.extend(pieces(&threads[i].track));
    }
    let mut waits = [0; WAITS];
    for pieces in sessions.values() {
        for (all, ms) in waits.iter_mut().zip(split(pieces.iter(), from, now)) {
            *all += ms;
        }
    }
    let all = waits.iter().sum::<i64>();
    let waits = (all > 0).then(|| waits.map(|ms| ms as f64 / all as f64));

    let spend = || threads.iter().flat_map(|t| &t.spend);
    let usage = |minutes: &i64| {
        let width = column(*minutes)?;
        let level =
            |value: fn(&Spend) -> f64| level(spend().map(|u| (u.time, value(u))), width, from);
        let levels = json!({
            "tokens": level(|u| u.tokens as f64),
            "usd": level(|u| u.usd.unwrap_or(0.)),
        });
        Ok((*minutes, levels))
    };
    let usage = s
        .windows
        .iter()
        .map(usage)
        .collect::<Result<BTreeMap<_, _>>>()?;
    let mut result = json!({
        "steps": steps,
        "thinking": middle(thinking),
        "waits": waits,
        "compactions": middle(compactions),
        "usage": usage,
    });
    report_lost(&snapshot, &mut result)?;
    Ok(result)
}
