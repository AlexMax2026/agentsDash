//! Logs that are asked one by one whether they have changed. A client that keeps its log open
//! writes to it without any notification from macOS.
//!
//! ```text
//! search of the folders, notification -> Watchlist -> look -> changed logs -> Indexer::index
//! ```
use super::indexer::{Found, stamp};
use crate::{activity::adapters::App, infra::paths::Paths};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Rule {
    every: Duration,
    /// The last value is the time since the log was written.
    takes: fn(&Paths, App, &Path, Duration) -> bool,
}

impl Rule {
    fn holds(&self, paths: &Paths, path: &Path, seen: &Seen) -> bool {
        (self.takes)(paths, seen.app, path, seen.age())
    }
}

/// Logs that their client may still hold open.
pub const OPEN: Rule = Rule {
    every: Duration::from_secs(1),
    takes: |paths, app, path, age| {
        age <= DAY
            && match app {
                // Open for the whole session. Archived and packed logs are finished.
                App::Codex => {
                    path.starts_with(paths.root(app))
                        && path.extension().is_some_and(|x| x == "jsonl")
                }
                // Nobody knows how agy writes its transcripts, and asking costs next to nothing.
                App::Agy => true,
                // Closes its log after every line, which macOS reports.
                App::Claude => false,
            }
    },
};

/// Logs that can still change. Finds what no notification has told, long before the next search.
pub const RECENT: Rule = Rule {
    every: Duration::from_secs(60),
    takes: |_, app, path, age| {
        // Codex can continue a session of any age as long as its log is not packed.
        age <= 7 * DAY || app == App::Codex && path.extension().is_some_and(|x| x == "jsonl")
    },
};

#[derive(Clone, Copy, PartialEq)]
struct Seen {
    app: App,
    size: i64,
    stamp: i64,
}
impl Seen {
    /// Queries the path directly, since Windows directory listings can report a stale size.
    fn at(app: App, path: &Path) -> Option<Self> {
        let meta = fs::symlink_metadata(path).ok().filter(|m| m.is_file())?;
        Some(Self {
            app,
            size: i64::try_from(meta.len()).ok()?,
            stamp: stamp(&meta),
        })
    }
    fn age(&self) -> Duration {
        let written = SystemTime::UNIX_EPOCH + Duration::from_nanos(self.stamp as u64);
        written.elapsed().unwrap_or_default()
    }
}

pub struct Watchlist {
    paths: Paths,
    rule: Rule,
    logs: HashMap<PathBuf, Seen>,
    looked: Instant,
}

impl Watchlist {
    pub fn new(paths: &Paths, rule: Rule) -> Self {
        Self {
            paths: paths.clone(),
            rule,
            logs: HashMap::new(),
            looked: Instant::now(),
        }
    }

    pub fn fill(&mut self, found: &[Found]) {
        self.logs.clear();
        for log in found {
            let seen = Seen {
                app: log.app,
                size: log.size,
                stamp: log.stamp,
            };
            if self.rule.holds(&self.paths, &log.path, &seen) {
                self.logs.insert(log.path.clone(), seen);
            }
        }
    }

    /// A notification named this log, which is about to be read. A log that is already in the list
    /// stays as the last look saw it, so the next one makes up for a read that failed.
    pub fn add(&mut self, app: App, path: &Path) {
        if !self.logs.contains_key(path)
            && let Some(seen) = Seen::at(app, path)
            && self.rule.holds(&self.paths, path, &seen)
        {
            self.logs.insert(path.into(), seen);
        }
    }

    pub fn due(&self) -> Option<Instant> {
        (!self.logs.is_empty()).then(|| self.looked + self.rule.every)
    }

    pub fn is_due(&self) -> bool {
        self.due().is_some_and(|due| Instant::now() >= due)
    }

    /// The logs that have changed since the last look. Forgets those that are gone, which is no
    /// failure: they were moved or deleted, and the next search finds their new place.
    pub fn look(&mut self) -> Vec<(PathBuf, App)> {
        self.looked = Instant::now();
        let mut changed = Vec::new();
        self.logs.retain(|path, seen| {
            let Some(now) = Seen::at(seen.app, path) else {
                return false;
            };
            if now != *seen {
                changed.push((path.clone(), seen.app));
                *seen = now;
            }
            self.rule.holds(&self.paths, path, seen)
        });
        changed
    }
}
