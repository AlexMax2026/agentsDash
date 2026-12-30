//! The lists of sessions, and what is read of single sessions and requests: `detail` the turns of
//! one session and `trail` its events, with `nodes` for what is below each event, `source` the
//! original lines of the logs, and `records` the lists of requests.
//!
//! Order all matching sessions before taking a page. Live and indexed History
//! must use the same keys, including the tie-breaker at page boundaries.
pub(super) mod detail;
pub(super) mod info;
mod nodes;
pub(super) mod records;
mod source;
pub(super) mod trail;

use super::{Scope, Status, metrics::Bucket};
use nodes::uncached;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Column {
    Session,
    Status,
    #[default]
    LastCall,
    Tokens,
    Bytes,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SessionOrder {
    column: Column,
    ascending: bool,
}

pub(super) struct Row<'a> {
    pub app: &'static str,
    pub thread: String,
    pub parent: Arc<str>,
    pub project: Arc<str>,
    pub model: Arc<str>,
    pub time: i64,
    pub id: i64,
    pub status: Status,
    pub stats: &'a Bucket,
}

#[derive(Eq, PartialEq, Ord, PartialOrd)]
enum Field {
    Name(String),
    Status(String),
    Number(i64),
}

#[derive(Eq, PartialEq, Ord, PartialOrd)]
enum Primary {
    Ascending(Field),
    Descending(Reverse<Field>),
    Missing,
}

impl SessionOrder {
    /// Session and Status rank the root of a family, the other columns all of it.
    fn primary(self, root: &Row<'_>, stats: &Bucket, time: i64) -> Primary {
        let field = match self.column {
            Column::Session => {
                let name = match root.project.is_empty() {
                    true => root.app,
                    false => &*root.project,
                };
                Some(Field::Name(name.to_lowercase()))
            }
            Column::Status => Some(Field::Status(root.status.text.to_string())),
            Column::LastCall => Some(Field::Number(time)),
            Column::Tokens => stats.session_tokens().map(Field::Number),
            Column::Bytes => stats.total_bytes().map(Field::Number),
        };
        match field {
            None => Primary::Missing,
            Some(v) if self.ascending => Primary::Ascending(v),
            Some(v) => Primary::Descending(Reverse(v)),
        }
    }
}

/// Tie-breaker for sessions with the same timestamp. Session numbers differ across computers, so
/// pages over all books sort by name instead.
#[derive(Eq, PartialEq, Ord, PartialOrd)]
enum Tie {
    Number(Reverse<i64>),
    Name(String, String),
}

/// Families on one page.
const PAGE: usize = 60;
/// The subagents of a family that clients list before "Show all".
const SHOWN: usize = 10;
/// Subagents of subagents, and so on, as `Snapshot::family` reaches them.
const LEVELS: usize = 16;

/// The app, the thread and the parent of a session.
pub(super) type Link<'a> = (&'static str, &'a str, &'a str);

/// A session with every matched session below it, see `families`.
struct Family {
    /// Places in `SessionPage::rows`, the root first.
    members: Vec<usize>,
    stats: Bucket,
    key: (Primary, Reverse<i64>, Tie),
}

pub(super) struct SessionPage<'a> {
    scope: &'a Scope,
    named: bool,
    rows: Vec<Row<'a>>,
}

impl<'a> SessionPage<'a> {
    pub fn new(scope: &'a Scope, named: bool) -> Self {
        Self {
            scope,
            named,
            rows: Vec::new(),
        }
    }

    pub fn push(&mut self, row: Row<'a>) {
        self.rows.push(row);
    }

    fn tie(&self, row: &Row<'_>) -> Tie {
        match self.named {
            true => Tie::Name(row.app.into(), row.thread.clone()),
            false => Tie::Number(Reverse(row.id)),
        }
    }

    /// The families that the state filter keeps, in the order of the page.
    fn families(&self) -> Vec<Family> {
        let rows = &self.rows;
        let order = self.scope.session_order;
        let links: Vec<Link> = (rows.iter())
            .map(|row| (row.app, row.thread.as_str(), &*row.parent))
            .collect();
        let mut kept: Vec<Family> = families(&links)
            .into_iter()
            .filter(|members| (members.iter()).any(|&row| rows[row].status.fits(&self.scope.state)))
            .map(|members| {
                let root = &rows[members[0]];
                let mut stats = root.stats.clone();
                for &row in &members[1..] {
                    stats.merge(rows[row].stats);
                }
                let time = members.iter().map(|&row| rows[row].time).max();
                let primary = order.primary(root, &stats, time.unwrap_or_default());
                let key = (primary, Reverse(root.time), self.tie(root));
                Family {
                    members,
                    stats,
                    key,
                }
            })
            .collect();
        kept.sort_unstable_by(|a, b| a.key.cmp(&b.key));
        kept
    }

    /// Returns `Row::id` of the rows of the page in their order, and whether a client shows the
    /// latest event of the row: each root and its first subagents.
    pub fn write(self, result: &mut Value) -> Vec<(i64, bool)> {
        let families = self.families();
        result["threadCount"] = json!(families.len());
        let subagents: usize = families.iter().map(|family| family.members.len() - 1).sum();
        result["subagentCount"] = json!(subagents);
        let start = if self.scope.log { 0 } else { self.scope.offset };
        let (mut ids, mut threads, mut groups) = (Vec::new(), Vec::new(), Vec::new());
        for family in families.into_iter().skip(start).take(PAGE) {
            let mut members = family.members;
            let rows = &self.rows;
            members[1..].sort_by_cached_key(|&row| {
                let row = &rows[row];
                let tokens = row.stats.session_tokens();
                (Reverse(tokens), Reverse(row.time), self.tie(row))
            });
            let root = threads.len();
            let count = |state: &str| {
                let below = members[1..].iter();
                below
                    .filter(|&&row| rows[row].status.state == state)
                    .count()
            };
            let places: Vec<usize> = (root + 1..root + members.len()).collect();
            groups.push(
                json!({"root": root, "subagents": places, "running": count("Working"),
                "attention": count("Attention"), "stats": family.stats.value()}),
            );
            for (place, &row) in members.iter().enumerate() {
                ids.push((rows[row].id, place <= SHOWN));
                threads.push(value(&rows[row]));
            }
        }
        result["groups"] = Value::Array(groups);
        result["threads"] = Value::Array(threads);
        ids
    }
}

/// A row as the page reads it. Only the rows of the page get one.
fn value(row: &Row<'_>) -> Value {
    let stats = row.stats.value();
    let [input, read, write] = ["input", "cached", "written"].map(|name| stats[name].as_i64());
    json!({
        "app":row.app, "thread":row.thread, "parent":&*row.parent, "project":&*row.project,
        "model":&*row.model, "turn":"", "window":"",
        "lastKind":"", "lastStatusTime":row.time,
        "status":row.status.text, "state":row.status.state, "uncached":uncached(input, read, write),
        "stats":stats
    })
}

/// How many families the sessions form, and how many subagents these have.
pub(super) fn count(links: &[Link<'_>]) -> (usize, usize) {
    let families = families(links);
    (families.len(), links.len() - families.len())
}

/// A report lists every session on one level. This joins each session with the matched sessions
/// below it, by the parents that the rows name: the places of each family in `links`, its root
/// first. A subagent whose parent did not match is the root of its own. Like the detail of a
/// family, this reaches `LEVELS` levels, and a session further down stands alone.
fn families(links: &[Link<'_>]) -> Vec<Vec<usize>> {
    let mut index = HashMap::new();
    for (place, &(app, thread, _)) in links.iter().enumerate() {
        index.entry((app, thread)).or_insert(place);
    }
    // Broken logs can name each other as parents.
    let root = |start: usize| {
        let mut seen = HashSet::from([start]);
        let mut current = start;
        loop {
            let (app, _, parent) = links[current];
            let Some(&next) = index.get(&(app, parent)).filter(|_| !parent.is_empty()) else {
                return current;
            };
            if !seen.insert(next) || seen.len() > LEVELS {
                return start;
            }
            current = next;
        }
    };
    let mut members = BTreeMap::<usize, Vec<usize>>::new();
    for place in 0..links.len() {
        let root = root(place);
        let family = members.entry(root).or_insert_with(|| vec![root]);
        if place != root {
            family.push(place);
        }
    }
    members.into_values().collect()
}
