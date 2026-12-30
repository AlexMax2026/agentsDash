//! The log folders that the operating system reports changes in. A client installed or used for the first
//! time makes its folder while the collector runs, so they have to be looked for again.
use crate::{
    activity::adapters::{APPS, App},
    infra::paths::Paths,
};
use notify::{RecursiveMode, Watcher};
use std::{collections::HashSet, path::PathBuf};

pub(super) struct Folders<W, F> {
    paths: Paths,
    create: F,
    watcher: Option<W>,
    watched: HashSet<PathBuf>,
    /// Apps with a folder that cannot be watched. Their logs have to be searched for.
    pub unwatched: Vec<App>,
}

impl<W: Watcher, F: FnMut() -> notify::Result<W>> Folders<W, F> {
    pub(super) fn new(paths: &Paths, create: F) -> Self {
        Self {
            paths: paths.clone(),
            create,
            watcher: None,
            watched: HashSet::new(),
            unwatched: Vec::new(),
        }
    }

    /// Discard a failed event stream. A full discovery closes the gap when watches restart.
    pub(super) fn reset(&mut self) {
        self.watcher = None;
        self.watched.clear();
    }

    pub(super) fn empty(&self) -> bool {
        self.watched.is_empty() && self.unwatched.is_empty()
    }

    /// Starts to watch the folders that are new. True when anything changed: nobody has reported the
    /// logs that are already in a new folder, nor those that came to another one meanwhile.
    pub(super) fn check(&mut self) -> bool {
        let before = self.watched.len();
        self.watched.retain(|root| {
            let stays = self.paths.plain(root) && root.is_dir();
            if !stays && let Some(watcher) = &mut self.watcher {
                // It can come back as another folder. The watch may have ended with the old one.
                let _ = watcher.unwatch(root);
            }
            stays
        });
        let mut changed = self.watched.len() < before;
        let previous = std::mem::take(&mut self.unwatched);
        let mut tried = false;
        for app in APPS {
            for root in self.paths.roots(app) {
                if self.watched.contains(&root)
                    || !self.paths.approved(app, &root)
                    || !root.is_dir()
                {
                    continue;
                }
                // No subscription is needed before a client creates its first folder. If the
                // service is unavailable, try once per check and keep scanning all sources.
                if self.watcher.is_none() && !tried {
                    tried = true;
                    self.watcher = (self.create)().ok();
                }
                if self
                    .watcher
                    .as_mut()
                    .is_some_and(|watcher| watcher.watch(&root, RecursiveMode::Recursive).is_ok())
                {
                    self.watched.insert(root);
                    changed = true;
                } else if !self.unwatched.contains(&app) {
                    self.unwatched.push(app);
                }
            }
        }
        changed || previous != self.unwatched
    }
}
