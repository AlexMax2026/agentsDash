use super::*;

/// What the folders of every client have now. It shares the allowlist with `index` and needs no
/// history, so the collector does it. `polled` are clients with a folder that cannot be watched.
/// Without `full`, a log that the history does not know is only read when it is recent.
pub fn survey(
    paths: &Paths,
    polled: &[App],
    full: bool,
    mut progress: impl FnMut(App, usize),
) -> Result<Inventory> {
    let mut found = Vec::new();
    let mut health = <[Health; 3]>::default();
    for app in APPS {
        progress(app, found.len());
        let mut available = false;
        let mut failures = 0;
        for root in paths.roots(app) {
            if !paths.approved(app, &root) || !root.is_dir() {
                continue;
            }
            available = true;
            for entry in WalkDir::new(&root).follow_links(false).max_depth(6) {
                let Ok(entry) = entry else {
                    failures += 1;
                    continue;
                };
                let accepted = app.accepts(entry.path().strip_prefix(&root)?);
                if !entry.file_type().is_file() || !accepted {
                    continue;
                }
                // Windows directory entries can retain an old size while the client keeps
                // the log open. Query the path as the live watcher does.
                let (Some(_), Ok(meta)) =
                    (entry.path().to_str(), fs::symlink_metadata(entry.path()))
                else {
                    failures += 1;
                    continue;
                };
                if !app.is_chosen(entry.path()) {
                    continue;
                }
                progress(app, found.len() + 1);
                found.push(Found {
                    app,
                    size: i64::try_from(meta.len())?,
                    stamp: stamp(&meta),
                    eligible: full || is_recent(&meta),
                    path: entry.into_path(),
                });
            }
        }
        health[slot(app)] = Health {
            status: if !available {
                "Unavailable"
            } else if failures > 0 {
                "Partial"
            } else if polled.contains(&app) {
                "Polling"
            } else {
                "Readable"
            }
            .into(),
            scanned: Some(now()),
            failures,
        };
    }
    Ok(Inventory {
        health,
        polled: polled.to_vec(),
        found,
        pending: Vec::new(),
    })
}

impl Indexer {
    /// Brings the rows of `file` up to date in one transaction. A log that was compressed, archived
    /// or moved is recognized before anything is read again.
    pub fn discover(&mut self, full: bool) -> Result<Inventory> {
        let inventory = survey(&self.paths, &self.polled, full, |_, _| ())?;
        self.discovered(inventory)
    }

    /// Directory metadata is independent of the store. Always recompute the
    /// pending list from this writer's cursors, including after a restart.
    pub fn discovered(&mut self, inventory: Inventory) -> Result<Inventory> {
        self.holders = None;
        let Inventory {
            found,
            health,
            polled,
            ..
        } = inventory;
        self.begin()?;
        let pending = self.compare(&found, health.clone());
        let mut pending = self.finish(pending)?;
        self.polled.clone_from(&polled);
        self.retry = false;
        // The first log with a copied event keeps it, so logs of the same time need an order too.
        // Otherwise a search after a crash could give the event to another session.
        pending.sort_unstable_by_key(|&i| (Reverse(found[i].stamp), &found[i].path));
        Ok(Inventory {
            health,
            polled,
            pending: pending
                .into_iter()
                .map(|i| (found[i].app, found[i].path.clone()))
                .collect(),
            found,
        })
    }

    /// Returns the positions in `found` of the logs to read.
    fn compare(&mut self, found: &[Found], mut health: [Health; 3]) -> Result<Vec<usize>> {
        let (mut rows, gone) = self.known(found)?;
        let mut waiting = vec![false; found.len()];
        let mut counts = <[Count; 3]>::default();
        // Where a log that is gone can be now: at a place without events of its own.
        let mut free = HashMap::<_, Vec<usize>>::new();
        for (i, log) in found.iter().enumerate() {
            if !rows[i].as_ref().is_some_and(File::has_events) {
                free.entry(name(log.app, &log.path)).or_default().push(i);
            }
        }
        for places in free.values_mut() {
            places.sort_unstable_by_key(|&i| &found[i].path);
        }
        for mut file in gone {
            let places = free.get(&name(file.app, &file.path)).cloned();
            if let Some(places) = places.filter(|_| file.has_events()) {
                self.follow(&mut file, &places, found, &mut rows, &mut waiting)?;
            }
            if file.flags & PRESENT == 0 {
                counts[slot(file.app)].add(Count::of(&file));
            }
        }

        for i in 0..found.len() {
            self.replaced(i, &free, found, &mut rows, &mut waiting)?;
        }

        self.link_subagents(found)?;
        let mut pending = Vec::new();
        for (i, (log, row)) in found.iter().zip(rows).enumerate() {
            let app = slot(log.app);
            let mut failed = waiting[i];
            if row.is_some() || !waiting[i] {
                let file = self.update(log, row)?;
                counts[app].add(Count::of(&file));
                failed |= file.flags & FAILED != 0;
                if !failed && !file.is_current() && (log.eligible || file.parser != 0) {
                    pending.push(i);
                }
            }
            if failed {
                health[app].failures += 1;
                health[app].status = "Partial".into();
            }
        }

        let db = &self.writer.db;
        if self.cleaned.is_none_or(|last| last.elapsed() > CLEANING) {
            self.files.drop_cursors(db, now())?;
            self.cleaned = Some(Instant::now());
        }
        for app in APPS {
            let health = &health[slot(app)];
            let known: Option<Health> = read(db, "health", app)?;
            if known.is_none_or(|known| !known.says(health)) {
                write(db, "health", app, health)?;
            }
            if read(db, "count", app)? != Some(counts[slot(app)]) {
                write(db, "count", app, &counts[slot(app)])?;
            }
        }
        Ok(pending)
    }

    fn link_subagents(&mut self, found: &[Found]) -> Result<()> {
        if !found.iter().any(|log| log.app == App::Agy) {
            return Ok(());
        }
        let missing: HashMap<String, u32> = self
            .writer
            .db
            .prepare_cached("SELECT thread,id FROM session WHERE app=? AND parent=0")?
            .query_map([App::Agy.number()], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        if missing.is_empty() {
            return Ok(());
        }
        for root in self.paths.roots(App::Agy) {
            if !self.paths.approved(App::Agy, &root) {
                continue;
            }
            let threads = found
                .iter()
                .filter(|log| log.app == App::Agy && log.path.starts_with(&root))
                .filter_map(|log| {
                    let (thread, _) = log_name(log.app, &log.path)?;
                    Some((thread, *missing.get(thread)?))
                });
            for (id, parent) in agy::parents(&root, threads) {
                self.writer.fill_parent(id, &parent)?;
            }
        }
        Ok(())
    }

    /// One pass over the table: the row of each found log, and the rows whose log is gone.
    fn known(&mut self, found: &[Found]) -> Result<(Vec<Option<File>>, Vec<File>)> {
        let places: HashMap<&Path, usize> = found
            .iter()
            .enumerate()
            .map(|(i, log)| (log.path.as_path(), i))
            .collect();
        let mut rows: Vec<Option<File>> = found.iter().map(|_| None).collect();
        let mut gone = Vec::new();
        self.files.each(&self.writer.db, |file| {
            match places.get(file.path.as_path()) {
                Some(&i) => rows[i] = Some(file),
                None => gone.push(file),
            }
            Ok(())
        })?;
        // The row of a poorer log goes to the one that is read in its place.
        for (row, log) in rows.iter_mut().zip(found) {
            let poorer = log.app.poorer(&log.path).filter(|_| row.is_none());
            if let Some(i) = poorer.and_then(|path| gone.iter().position(|f| f.path == path)) {
                *row = Some(gone.swap_remove(i));
            }
        }
        // Several logs can have the same name. Always decide between them in the same order.
        gone.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        for file in &mut gone {
            if file.flags & PRESENT == 0 {
                continue;
            }
            file.flags &= !PRESENT;
            if file.parser == 0 && file.offset == 0 {
                self.writer
                    .db
                    .prepare_cached("DELETE FROM file WHERE id=?")?
                    .execute([file.id])?;
            } else {
                self.files.save(&self.writer.db, file)?;
            }
        }
        Ok((rows, gone))
    }

    /// A known log can move away while another one takes its path. Then only its text tells.
    fn replaced(
        &mut self,
        i: usize,
        free: &HashMap<Name, Vec<usize>>,
        found: &[Found],
        rows: &mut [Option<File>],
        waiting: &mut [bool],
    ) -> Result<()> {
        let log = &found[i];
        let Some(places) = free.get(&name(log.app, &log.path)) else {
            return Ok(());
        };
        let changed = |file: &&File| file.size != log.size || file.stamp != log.stamp;
        let Some(file) = rows[i].as_ref().filter(changed) else {
            return Ok(());
        };
        if !file.has_events() || !matches!(file.identify(&log.path), Ok(Identity::Other)) {
            return Ok(());
        }
        let mut file = file.clone();
        self.follow(&mut file, places, found, rows, waiting)?;
        if file.path != log.path {
            rows[i] = None;
        }
        Ok(())
    }

    fn follow(
        &mut self,
        file: &mut File,
        places: &[usize],
        found: &[Found],
        rows: &mut [Option<File>],
        waiting: &mut [bool],
    ) -> Result<()> {
        for &i in places {
            let log = &found[i];
            if rows[i].as_ref().is_some_and(File::has_events) {
                // Another one that is gone was first.
                continue;
            }
            match file.identify(&log.path) {
                Ok(Identity::Same { grown }) => {
                    self.relocate(file, log, grown)?;
                    rows[i] = Some(file.clone());
                    waiting[i] = false;
                    return Ok(());
                }
                Ok(Identity::Other) => {}
                // Perhaps it is still being written. The next search tries again.
                Err(_) => waiting[i] = true,
            }
        }
        Ok(())
    }

    pub(super) fn relocate(&mut self, file: &mut File, log: &Found, grown: bool) -> Result<()> {
        file.size = log.size;
        file.stamp = log.stamp;
        file.flags &= !FAILED;
        if grown {
            file.flags &= !COMPLETE;
        }
        self.files
            .moved(&self.writer.db, &mut self.writer.dims, file, &log.path)
    }

    pub(super) fn update(&mut self, log: &Found, row: Option<File>) -> Result<File> {
        let mut file = match row {
            Some(file) => file,
            None => self
                .files
                .add(&self.writer.db, &mut self.writer.dims, log.app, &log.path)?,
        };
        let same = file.size == log.size && file.stamp == log.stamp;
        if !same || file.flags & PRESENT == 0 {
            if !same {
                file.flags &= !(COMPLETE | FAILED);
            }
            file.flags |= PRESENT;
            file.size = log.size;
            file.stamp = log.stamp;
            self.files.save(&self.writer.db, &file)?;
        }
        Ok(file)
    }
}
