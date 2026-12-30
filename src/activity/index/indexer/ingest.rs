use super::*;
use crate::history::facts::{Paused, damage};

struct Progress<'a, A> {
    source: Source,
    /// What the history keeps of a log beside its events.
    side: history::write::source::Source,
    row: File,
    cursor: Cursor,
    /// Lines before the next one.
    line: u64,
    usage_seen: bool,
    archive: Option<&'a A>,
    archive_failed: bool,
    /// Events of the current batch.
    events: usize,
    /// The events that it had before were removed.
    replaces: bool,
}

impl Indexer {
    /// Reads what is new in a log and returns the number of events. A log that cannot be read is
    /// counted in the health of its app, so that the next one can follow.
    pub fn index(
        &mut self,
        archive: &mut impl Archive,
        app: App,
        path: &Path,
        full: bool,
    ) -> Result<usize> {
        // The known log can have moved away before another one took its path. Its events have to follow
        // it first.
        if let Some(file) = self.find(path)?
            && file.has_events()
            && matches!(file.identify(path), Ok(Identity::Other))
        {
            self.discover(full)?;
        }
        self.index_found(archive, app, path, full)
    }

    /// `index` after a search of the folders.
    pub(super) fn index_found(
        &mut self,
        archive: &mut impl Archive,
        app: App,
        path: &Path,
        full: bool,
    ) -> Result<usize> {
        let mut opened = None;
        let error = match self.open_and_read(archive, app, path, full, &mut opened) {
            Ok(events) => return Ok(events),
            Err(error) => error,
        };
        self.rollback()?;
        // What is wrong with the history is for its writer. A log is counted, and the next one follows.
        let own = error.chain().any(|cause| cause.is::<rusqlite::Error>())
            || damage::found(&error).is_some()
            || error.is::<Paused>();
        if own {
            return Err(error);
        }
        self.begin()?;
        let reported = self.report(app, path, opened, &error);
        self.finish(reported)?;
        Ok(0)
    }

    /// `opened`: size and time of the log before it was read. A log that was replaced meanwhile then
    /// differs from its row, and is read again.
    fn report(
        &mut self,
        app: App,
        path: &Path,
        opened: Option<(i64, i64)>,
        error: &anyhow::Error,
    ) -> Result<()> {
        let temporary = is_temporary(error);
        // Only the user can give a missing permission.
        self.retry |= temporary && !is_denied(error);
        if !temporary && let Some(before) = self.row(app, path)? {
            let mut file = before.clone();
            file.flags |= FAILED;
            if let Some((size, stamp)) = opened {
                (file.size, file.stamp) = (size, stamp);
                file.flags &= !COMPLETE;
            }
            self.files.save(&self.writer.db, &file)?;
            self.recount(Some(&before), &file)?;
        }
        let db = &self.writer.db;
        let mut health: Health = read(db, "health", app)?.unwrap_or_default();
        health.failures += 1;
        health.status = "Partial".into();
        write(db, "health", app, &health)
    }

    fn open_and_read(
        &mut self,
        archive: &mut impl Archive,
        app: App,
        path: &Path,
        full: bool,
        opened: &mut Option<(i64, i64)>,
    ) -> Result<usize> {
        let paths = self.paths.clone();
        let relative = paths.source(app, path).context("Unknown log directory")?;
        if !app.accepts(relative) || !paths.approved(app, path) || !app.is_chosen(path) {
            return Ok(0);
        }
        let meta = fs::metadata(path)?;
        if !meta.is_file() {
            return Ok(0);
        }
        path.to_str().context("Non-UTF8 transcript path")?;
        *opened = Some((i64::try_from(meta.len())?, stamp(&meta)));
        let known = self.row(app, path)?;
        let unread = known.as_ref().is_none_or(|file| file.parser == 0);
        if unread && !full && !is_recent(&meta) {
            return Ok(0);
        }
        let log = Log {
            app,
            path,
            relative,
            file: fs::File::open(path)?,
            size: meta.len(),
            stamp: stamp(&meta),
            packed: path.extension().is_some_and(|x| x == "zst"),
        };
        let finished = |file: &File| {
            let same = file.size as u64 == log.size && file.stamp == log.stamp;
            // A log that failed waits for a change.
            same && (file.is_current() || file.flags & FAILED != 0)
        };
        if known.as_ref().is_some_and(finished) {
            return Ok(0);
        }

        self.begin()?;
        let row = match self.row(app, path)? {
            Some(row) => row,
            None => {
                let Some(row) = self.arrive(&log)? else {
                    self.rollback()?;
                    return Ok(0);
                };
                if finished(&row) {
                    self.writer.commit(Instant::now(), 0)?;
                    return Ok(0);
                }
                row
            }
        };
        self.read_log(archive, &log, row)
    }

    /// The row for a log that no search of the folders has seen. It can be a known log at a new
    /// place. None when that cannot be decided yet.
    fn arrive(&mut self, log: &Log) -> Result<Option<File>> {
        let found = log.found()?;
        for mut file in self.namesakes(log)? {
            if file.path.exists() {
                continue;
            }
            let before = file.clone();
            match file.identify(log.path) {
                Ok(Identity::Same { grown }) => {
                    self.relocate(&mut file, &found, grown)?;
                    self.recount(Some(&before), &file)?;
                    return Ok(Some(file));
                }
                Ok(Identity::Other) => {}
                Err(_) => return Ok(None),
            }
        }
        let file = self.update(&found, None)?;
        self.recount(None, &file)?;
        Ok(Some(file))
    }

    /// Rows with events whose log had the same name, in the order of their paths.
    fn namesakes(&mut self, log: &Log) -> Result<Vec<File>> {
        let Some((_, plain)) = log_name(log.app, log.path) else {
            return Ok(Vec::new());
        };
        let mut paths = self
            .writer
            .db
            .prepare_cached(
                "SELECT (SELECT text FROM name WHERE id=dir),name FROM file
                 WHERE app=?1 AND name IN (?2,?2||'.zst')",
            )?
            .query_map(params![log.app.number(), plain], |row| {
                let dir: String = row.get(0)?;
                Ok(Path::new(&dir).join(row.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        paths.retain(|path| name(log.app, path) == name(log.app, log.path));
        paths.sort_unstable();
        let mut files = Vec::new();
        for path in paths {
            files.extend(self.find(&path)?.filter(File::has_events));
        }
        Ok(files)
    }

    /// Reads a log whose row was found in the open batch, and commits.
    fn read_log(&mut self, archive: &mut impl Archive, log: &Log, mut row: File) -> Result<usize> {
        // The row still has the place of a poorer log, which had the same rows.
        let richer = row.path != log.path;
        // What an older parser made of this text goes. When the text is no longer there, its events stay.
        let replaces = row.parser != 0
            && row.parser != CURSOR_SCHEMA
            && (richer || matches!(row.identify(log.path)?, Identity::Same { .. }));
        let mut cursor = None;
        if log.continues(&row)? {
            cursor = self.files.cursor(&self.writer.db, row.id)?;
            // A log that changed but has nothing new at its end was rewritten, unless it waits.
            let grown = log.size > row.offset as u64;
            cursor = cursor.filter(|cursor| grown || !cursor.waiting.is_empty());
        }
        let again = cursor.is_none() && row.offset > 0;
        let mut cursor = cursor.unwrap_or_else(|| {
            row.offset = 0;
            row.bad = 0;
            Cursor::for_path(log.app, log.relative)
        });
        if log.app == App::Agy && cursor.project.is_empty() {
            agy::describe(log.path, log.relative, &mut cursor);
        }
        let mut lines = log.lines(row.offset as u64)?;
        if richer {
            let before = row.clone();
            self.relocate(&mut row, &log.found()?, true)?;
            self.recount(Some(&before), &row)?;
        }
        if replaces {
            if self.holders.is_none() {
                self.holders = Some(self.writer.holders()?);
            }
            let sessions = self.holders.as_ref().and_then(|all| all.get(&row.id));
            self.writer
                .clear(row.id, sessions.map_or(&[], Vec::as_slice))?;
        }
        let ready = archive.ready(&self.paths);
        let mut progress = Progress {
            source: Source::new(log.app, row.id, again),
            side: history::write::source::Source::start(&self.writer.db, &row, again)?,
            row,
            line: cursor.line,
            usage_seen: cursor.usage_seen,
            cursor,
            // A full or unavailable archive must never stop the collection.
            archive_failed: ready.is_err(),
            archive: ready.unwrap_or(false).then_some(&*archive),
            events: 0,
            replaces,
        };
        // There is no way to continue inside a packed log, and readers should not see half of a log
        // that is read again.
        let whole = log.packed || again;
        let limit = self.batch;
        let mut total = 0;
        loop {
            let started = Instant::now();
            progress.events = 0;
            let finished = self.read_batch(log, &mut lines, &mut progress, |events| {
                !whole && (events >= limit || started.elapsed() >= BATCH_TIME)
            })?;
            let waiting = &mut progress.cursor.waiting;
            for (event, pos) in agy::settle(log.path, log.relative, waiting, now()) {
                self.writer.put(&mut progress.source, &event, None, pos)?;
            }
            self.save_progress(log, &lines, &mut progress, finished)?;
            progress.side.save(&self.writer.db)?;
            self.writer.commit(started, progress.events)?;
            total += progress.events;
            if finished {
                if !progress.cursor.waiting.is_empty() {
                    self.waiting.insert(log.path.into());
                }
                return Ok(total);
            }
            self.begin()?;
        }
    }

    /// Reads lines until the end of the log, which returns true, or until the batch is full.
    fn read_batch<A: Archive>(
        &mut self,
        log: &Log,
        lines: &mut Lines,
        progress: &mut Progress<'_, A>,
        full: impl Fn(usize) -> bool,
    ) -> Result<bool> {
        let first = progress.line;
        let mut buffer = Vec::new();
        loop {
            let end = progress.row.offset as u64 >= log.size;
            if progress.line > first && !end && full(progress.events) {
                return Ok(false);
            }
            let (bytes, complete) = read_line(lines, &mut buffer)?;
            // The end of a packed log is final. A plain one may still be in the middle of a line.
            if bytes == 0 || !complete && !log.packed {
                return Ok(true);
            }
            let start = progress.row.offset;
            progress.row.offset += i64::try_from(bytes)?;
            // Adapters may reset the cursor, so the physical line is counted here.
            progress.cursor.line = progress.line;
            progress.line += 1;
            let row = (bytes <= MAX_LINE)
                .then(|| serde_json::from_slice(&buffer).ok())
                .flatten();
            let usable = match row {
                Some(row) => {
                    let digest = blake3::hash(&buffer).to_hex();
                    self.read_row(log.app, progress, &row, &digest, start)?
                }
                None => false,
            };
            if !usable {
                progress.row.bad += 1;
            }
        }
    }

    /// Stores the events of one line. False when the store cannot hold one of them.
    fn read_row<A: Archive>(
        &mut self,
        app: App,
        progress: &mut Progress<'_, A>,
        row: &Value,
        digest: &str,
        start: i64,
    ) -> Result<bool> {
        let cursor = &mut progress.cursor;
        let was_modern = cursor.modern;
        let events = cursor.parse(app, row, digest);
        if app == App::Codex
            && row["type"] == "event_msg"
            && row["payload"]["type"] == "task_started"
            && row["payload"]["turn_id"] == cursor.turn
            && !cursor.turn.is_empty()
            && let Some(time) = timestamp(&row["timestamp"])
        {
            cursor.turn_start = Some(TurnStart {
                time,
                line: progress.line,
                pos: start as u64,
            });
        }
        if !was_modern && cursor.modern {
            self.writer.drop_counters(cursor)?;
        }
        let mut usable = true;
        let hints = progress.side.line(&self.paths, app, start, row, &events)?;
        for (number, mut event) in events.into_iter().enumerate() {
            if app == App::Codex {
                if let Some(key) = codex_identity(&event, row)? {
                    event.key = key;
                }
                let seen = &mut progress.usage_seen;
                if !self
                    .writer
                    .reconcile(&progress.source, cursor, seen, &mut event)?
                {
                    continue;
                }
            }
            let author = (event.kind == "Prompt").then(|| author(app, row));
            let source = &mut progress.source;
            if !self.writer.put(source, &event, author, start)? {
                usable = false;
                continue;
            }
            if let Some(&hint) = hints.get(number)
                && hint != Default::default()
            {
                let key = crate::history::store::ids::key(&event.key);
                self.writer.journal.extras.insert(key, hint);
            }
            if let Some(archive) = progress.archive
                && !progress.archive_failed
                && archive.record(&self.paths, app, &event, row).is_err()
            {
                progress.archive_failed = true;
            }
            progress.events += 1;
            if app == App::Agy && event.source_type == "PLANNER_RESPONSE" && event.kind == "Usage" {
                cursor.waiting.push((event, start));
            }
        }
        Ok(usable)
    }

    fn save_progress<A>(
        &mut self,
        log: &Log,
        lines: &Lines,
        progress: &mut Progress<'_, A>,
        finished: bool,
    ) -> Result<()> {
        let before = self
            .find(log.path)?
            .context("The row of the log is missing")?;
        let row = &mut progress.row;
        let (mut size, mut modified) = (log.size, log.stamp);
        if finished {
            let meta = log.file.metadata()?;
            (size, modified) = (meta.len(), stamp(&meta));
        }
        row.size = i64::try_from(size)?;
        row.stamp = modified;
        row.guard = match &lines.tail {
            Some(tail) => guard(tail),
            None => log.guard(row.offset as u64)?,
        };
        row.parser = CURSOR_SCHEMA;
        row.flags = before.flags & !(COMPLETE | FAILED | COPIES) | PRESENT;
        let waits = !progress.cursor.waiting.is_empty();
        if finished && !waits && (size, modified) == (log.size, log.stamp) {
            row.flags |= COMPLETE;
        }
        if progress.archive_failed {
            row.flags |= GAPS;
        }
        if !progress.source.owns && (progress.replaces || !before.has_events()) {
            row.flags |= COPIES;
        }
        self.files.save(&self.writer.db, row)?;

        let cursor = &mut progress.cursor;
        cursor.line = progress.line;
        cursor.usage_seen = progress.usage_seen;
        cursor.schema = CURSOR_SCHEMA;
        // Nothing continues inside a packed log.
        let cursor = (!log.packed).then_some(&*cursor);
        self.files.set_cursor(&self.writer.db, row.id, cursor)?;
        self.recount(Some(&before), &progress.row)
    }
}
