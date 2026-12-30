//! The bars of Overview: what is left of each limit, and whether it lasts at the pace since it began.
//!
//! ```text
//! books of all computers -> the accounts of the Usage page -+-> bars of the one signed in here
//!                                                           `-> otherAccounts, one for each client
//! ```
//!
//! The account that is signed in here is the one that counts. An answer from another computer about it
//! can be newer, but one about another account is another number and not a newer one.
use super::{CLIENTS, Limit, Outcome, QUIET, page::books::latest};
use crate::infra::paths::Paths;
use anyhow::Context;
use serde::Serialize;
use serde_json::{Map, Value, json};

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Left {
    /// Empty when the limit covers every model.
    models: String,
    minutes: i64,
    time: i64,
    left: f64,
    /// The share of the period before the reset. None when the client does not say when that is.
    rest: Option<f64>,
    resets_in: Option<i64>,
    /// None when it lasts until the reset.
    empty_in: Option<i64>,
    state: State,
    /// The one that reported it. None while there is only this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    computer: Option<String>,
}

/// The limits of a group, each with the place of the computer that told it.
struct Told {
    models: String,
    limits: Vec<(Limit, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum State {
    Enough,
    Short,
    Critical,
}

#[derive(Debug, PartialEq, Serialize)]
struct Bar {
    /// One word for the models of the limit that it shows. None for a main limit, which goes by its
    /// length.
    name: Option<String>,
    /// The models that all these limits are for. None when they differ.
    models: Option<String>,
    limits: Vec<Left>,
    /// The one with the least left, which it shows.
    least: usize,
}

impl Left {
    fn new(models: &str, limit: &Limit, now: i64) -> Self {
        let left = (1. - limit.used / 100.).clamp(0., 1.);
        let mut found = Self {
            models: models.into(),
            minutes: limit.minutes,
            time: limit.time,
            left,
            rest: None,
            resets_in: None,
            empty_in: None,
            state: State::Enough,
            computer: None,
        };
        let Some(resets) = limit.resets.filter(|_| limit.minutes > 0) else {
            return found;
        };
        let period = limit.minutes as f64 * 60_000.;
        found.rest = Some(((resets - now) as f64 / period).clamp(0., 1.));
        found.resets_in = Some(resets - now);
        if limit.used > 0. {
            // The client measured this a moment ago, so its own time decides the pace.
            let elapsed = ((limit.time - resets) as f64 + period).max(0.);
            let empty = limit.time as f64 + left * 100. / limit.used * elapsed;
            if empty < resets as f64 {
                found.empty_in = Some((empty as i64 - now).max(0));
                found.state = if left <= 0.2 {
                    State::Critical
                } else {
                    State::Short
                };
            }
        }
        found
    }
}

/// The main limits have the first two places, and all others share the third. `computers` has the
/// identifiers by place. It is empty while there is only one.
fn bars(groups: &[Told], computers: &[String], now: i64) -> [Option<Bar>; 3] {
    let mut places = [const { Vec::new() }; 3];
    for (index, group) in groups.iter().enumerate() {
        // GPT-5.3-Codex-Spark becomes Spark.
        let first = group.models.split(' ').next().unwrap_or_default();
        let word = first.rsplit('-').next().unwrap_or_default();
        let name = (index > 0).then(|| word.to_owned());
        let known = group.limits.iter();
        let known = known.filter(|(limit, _)| limit.resets.is_none_or(|resets| resets > now));
        for (place, (limit, computer)) in known.enumerate() {
            let place = if index == 0 { place.min(2) } else { 2 };
            let left = Left {
                computer: computers.get(*computer).cloned(),
                ..Left::new(&group.models, limit, now)
            };
            places[place].push((name.clone(), limit.used, left));
        }
    }
    places.map(|limits| {
        let least = |a: usize, b: usize| if limits[b].1 > limits[a].1 { b } else { a };
        let least = (0..limits.len()).reduce(least)?;
        let name = limits[least].0.clone();
        let limits: Vec<_> = limits.into_iter().map(|(.., left)| left).collect();
        let same = limits.iter().all(|limit| limit.models == limits[0].models);
        Some(Bar {
            name,
            models: same.then(|| limits[0].models.clone()),
            limits,
            least,
        })
    })
}

/// Puts the bars of every client into the answer of `overview`. They are the limits of the Usage page,
/// so that both pages show one percentage. A client that uses another account on another computer
/// has a row of its own. One that has not answered yet is missing.
pub(in crate::app) fn left(paths: &Paths, overview: &mut Value) -> Outcome<()> {
    let now = overview["now"].as_i64().context("Missing time")?;
    let found = latest(paths, now)?;
    let computers = if found.computers.len() > 1 {
        &found.computers[..]
    } else {
        &[]
    };
    let mut clients = Map::new();
    let mut accounts = Vec::new();
    for (app, _) in CLIENTS {
        let all = || found.accounts.iter().filter(|account| account.app == app);
        // Without an account here it is the one that another computer uses.
        let here = all().find(|account| account.here);
        let Some(own) = here.or_else(|| all().find(|account| account.signed)) else {
            continue;
        };
        let mut groups = Vec::<Told>::new();
        for (models, limit, place) in &own.limits {
            let limit = (limit.clone(), *place);
            match groups.iter_mut().find(|group| group.models == *models) {
                Some(group) => group.limits.push(limit),
                None => groups.push(Told {
                    models: models.clone(),
                    limits: vec![limit],
                }),
            }
        }
        for group in &mut groups {
            group.limits.sort_by_key(|(limit, _)| limit.minutes);
        }
        if !groups.is_empty() || own.issue.is_some() {
            let bars = bars(&groups, computers, now);
            clients.insert(
                app.label().into(),
                json!({"bars":bars,"issue":own.issue,"plan":own.plan}),
            );
        }
        let least = all()
            .filter(|other| here.is_some() && !other.here)
            .filter_map(|other| {
                let place = other.elsewhere?;
                let recent = other.limits.iter().filter(|(_, v, _)| now - v.time < QUIET);
                let left = recent.map(|(models, limit, _)| Left::new(models, limit, now));
                let least = left.min_by(|a, b| a.left.total_cmp(&b.left))?;
                Some((other, place, least))
            })
            .min_by(|(.., a), (.., b)| a.left.total_cmp(&b.left));
        if let Some((other, place, least)) = least {
            accounts.push(
                json!({"app":app.label(),"key":other.key,"computer":found.computers[place],
                "left":least.left,"resetsIn":least.resets_in}),
            );
        }
    }
    overview["otherAccounts"] = Value::Array(accounts);
    overview["limits"] = Value::Object(clients);
    Ok(())
}
