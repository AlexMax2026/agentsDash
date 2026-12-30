//! On-demand inventory only. Local project discovery is independent of transcript contents.
//! Clients receive opaque IDs. Cleanup rediscovers those IDs and has no path input.
mod catalog;
mod cleanup;
pub(crate) mod disk;
mod docker;
mod webpack;

use anyhow::{Context, Result};
use serde::Serialize;
use std::{
    collections::HashSet,
    env,
    path::{Path, PathBuf},
};

#[derive(Default, Serialize)]
pub(super) struct Inventory {
    rows: Vec<Row>,
    findings: Vec<Finding>,
    pub(super) warnings: Vec<String>,
}

#[derive(Serialize)]
struct Row {
    id: String,
    #[serde(rename = "type")]
    category: &'static str,
    name: String,
    project: String,
    path: String,
    mb: u64,
    days: i64,
    kind: &'static str,
    reason: String,
}

#[derive(Serialize)]
struct Finding {
    id: String,
    title: &'static str,
    name: &'static str,
    project: String,
    path: String,
    advice: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cache {
    Cargo,
    Webpack,
    Report,
}

struct Target {
    project: String,
    index_group: Option<usize>,
    path: PathBuf,
    category: &'static str,
    name: &'static str,
    kind: &'static str,
    reason: &'static str,
    cache: Cache,
}

struct Inspected {
    row: Row,
    cost: disk::Cost,
}

impl Target {
    fn inspect(&self, budget: &mut disk::Budget, js: &webpack::Activity) -> Option<Inspected> {
        let tree = disk::measure(&self.path, &self.path, self.cache, budget)?;
        if tree.bytes == 0 && tree.complete {
            return None;
        }
        let (kind, reason) = if !tree.complete {
            (
                "protected",
                "Partial size. Some entries were unavailable or exceeded the scan limit.",
            )
        } else if self.cache != Cache::Report {
            if !tree.generated {
                (
                    "protected",
                    "This folder contains links or files outside the expected build cache layout.",
                )
            } else if tree.days < cleanup::MIN_AGE {
                ("protected", "The cache changed within the last seven days.")
            } else if self.cache == Cache::Webpack {
                if webpack::verified(&self.path) && js.idle(budget.time_left()) {
                    (
                        "ready",
                        "Only verified Webpack packs qualify. The next Next.js build may take longer.",
                    )
                } else {
                    (
                        "protected",
                        "A JavaScript tool may be running or the Next.js project and locks could not be verified.",
                    )
                }
            } else if self.build_lock().is_none() {
                (
                    "protected",
                    "The build is active or the Cargo cache and its lock could not be verified.",
                )
            } else {
                (
                    "ready",
                    "Only verified incremental compiler files qualify. The next build may take longer.",
                )
            }
        } else {
            (self.kind, self.reason)
        };
        let row = Row {
            id: tree.id,
            category: self.category,
            name: self.name.to_owned(),
            project: self.project.clone(),
            path: self.path.display().to_string(),
            mb: tree.bytes.div_ceil(1_000_000),
            days: tree.days as i64,
            kind,
            reason: reason.into(),
        };
        Some(Inspected {
            row,
            cost: tree.cost,
        })
    }
}

pub(super) fn capacity() -> Option<(u64, u64)> {
    disk::capacity(&disk::home()?)
}

fn isolated() -> bool {
    env::var_os("AGENTSDASH_HOME").is_some() || env::var_os("AGENTSDASH_STATE").is_some()
}

pub(super) fn scan() -> Inventory {
    let Some(home) = disk::home() else {
        return Inventory {
            warnings: vec!["The local home folder is unavailable.".into()],
            ..Inventory::default()
        };
    };
    let system = !isolated();
    inventory(&home, system, &webpack::Activity::local(system), None)
}

// One discovery and inventory per request. Unselected trees are read exactly once,
// including read-only sizes. No directory timestamps are used as subtree versions.
fn inventory(
    home: &Path,
    system: bool,
    js: &webpack::Activity,
    mut selection: Option<&mut cleanup::Selection>,
) -> Inventory {
    let mut report = Inventory::default();
    let mut budget = disk::Budget::new();
    let mut targets = catalog::projects(home, system, &mut report, &budget);
    catalog::shared(home, &mut targets);
    // Check eligible caches and session files before large dependency directories.
    targets.sort_by_key(|t| (t.cache == Cache::Report, t.category != "logs"));
    let mut indexed = HashSet::new();
    for mut target in targets {
        if !budget.available() {
            break;
        }
        let Some(mut item) = target.inspect(&mut budget, js) else {
            continue;
        };
        if let Some(plan) = &mut selection
            && plan.wants(&item.row)
        {
            plan.apply(&target, &item, &budget, js, &mut report);
            // A new tree at the old path is measured independently and never removed.
            target.refresh_after_action();
            let Some(current) = target.inspect(&mut budget, js) else {
                continue;
            };
            item = current;
        }
        if target
            .index_group
            .is_some_and(|group| indexed.insert(group))
        {
            report.indexing(&target);
        }
        report.rows.push(item.row);
    }
    if system && !budget.time_left().is_zero() {
        docker::append(home, &mut report, &budget);
    }
    if !budget.available() {
        report.warnings.push(
            "Scan limit reached. Sizes are partial and unchecked items cannot be cleaned.".into(),
        );
    }
    report.rows.sort_by_key(|r| std::cmp::Reverse(r.mb));
    report
}

pub(super) fn clean(ids: &[String]) -> Result<(String, Inventory)> {
    let home = disk::home().context("The local home folder is unavailable")?;
    let system = !isolated();
    cleanup::selected(&home, system, ids, &webpack::Activity::local(system))
}
