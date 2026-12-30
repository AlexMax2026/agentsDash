//! Finds the logs and feeds their lines to the writer.
//!
//! ```text
//! discover   folders -> rows of `file`: new, changed, gone, moved -> logs to read, newest first
//! index      log -> adapter -> Writer::put ... -> position in the log -> commit
//! ```
use super::{Archive, agy};
use crate::{
    activity::adapters::{
        APPS, App, CURSOR_SCHEMA, Cursor, TurnStart, author, codex_identity,
        reader::{MAX_LINE, read_line, reader},
        timestamp,
    },
    history::{
        self,
        store::{
            files::{
                COMPLETE, COPIES, FAILED, File, Files, GAPS, Identity, PRESENT, guard, log_name,
            },
            meta,
            write::{Source, Writer},
        },
    },
    infra::{now, paths::Paths, platform},
};
use anyhow::{Context, Result};
use rusqlite::{Connection, ErrorCode, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    fs::{self, Metadata},
    io::{self, BufRead, Read},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};
use walkdir::WalkDir;

// A batch ends at the first line after one of these.
pub const BATCH_EVENTS: usize = 24_576;
const BATCH_TIME: Duration = Duration::from_millis(500);
/// Without `full`, a log that the store does not know is only read when it changed since.
const INITIAL_DAYS: u64 = 3;
/// How often old cursors are looked for.
const CLEANING: Duration = Duration::from_secs(24 * 60 * 60);

/// `meta.health:{app}`: how the last search of the folders went. A log that failed counts until it
/// changes. `scanned` is the first search with this result.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Health {
    pub status: String,
    pub scanned: Option<i64>,
    pub failures: i64,
}
impl Health {
    fn says(&self, other: &Self) -> bool {
        (&self.status, self.failures) == (&other.status, other.failures)
    }
}

/// `meta.count:{app}`: the rows of `file`, added up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Count {
    /// Logs that were read, and those of them that are gone.
    pub files: i64,
    pub retained: i64,
    /// Logs on disk, and those of them that are read to their end.
    pub discovered: i64,
    pub indexed: i64,
    /// Damaged lines.
    pub skipped: i64,
    pub vault_gaps: i64,
}
impl Count {
    pub fn of(file: &File) -> Self {
        let has = |flag| file.flags & flag != 0;
        let read = file.parser != 0;
        Self {
            files: read.into(),
            retained: (read && !has(PRESENT)).into(),
            discovered: has(PRESENT).into(),
            indexed: (has(PRESENT) && file.is_current()).into(),
            skipped: file.bad,
            vault_gaps: has(GAPS).into(),
        }
    }
    pub fn add(&mut self, other: Self) {
        self.files += other.files;
        self.retained += other.retained;
        self.discovered += other.discovered;
        self.indexed += other.indexed;
        self.skipped += other.skipped;
        self.vault_gaps += other.vault_gaps;
    }
    fn negative(self) -> Self {
        Self {
            files: -self.files,
            retained: -self.retained,
            discovered: -self.discovered,
            indexed: -self.indexed,
            skipped: -self.skipped,
            vault_gaps: -self.vault_gaps,
        }
    }
}

pub struct Inventory {
    health: [Health; 3],
    polled: Vec<App>,
    pub found: Vec<Found>,
    /// The logs to read, newest first.
    pub pending: Vec<(App, PathBuf)>,
}

pub struct Found {
    pub(super) app: App,
    pub(super) path: PathBuf,
    pub(super) size: i64,
    pub(super) stamp: i64,
    /// Whether to read it when the store does not know it yet.
    eligible: bool,
}

pub struct Indexer {
    paths: Paths,
    pub writer: Writer,
    files: Files,
    /// `Writer::holders`, from the first log of an older parser until the next search of the folders.
    holders: Option<HashMap<i64, Vec<u32>>>,
    cleaned: Option<Instant>,
    /// Apps with a folder that cannot be watched, so their logs are only searched from time to time.
    polled: Vec<App>,
    /// Since the last search, a log could not be read for a reason that can be over in a moment. Only
    /// another search finds it again and corrects the health of its app.
    pub retry: bool,
    /// Logs that miss something which is not in them. It can come without any change of the log, so
    /// the caller takes these out and reads them again after a while.
    pub waiting: HashSet<PathBuf>,
    /// `BATCH_EVENTS`, unless a test wants more commits.
    pub batch: usize,
}

impl Indexer {
    pub fn history(paths: &Paths, history: crate::history::History) -> Result<Self> {
        let mut writer = history.writer()?;
        Ok(Self {
            paths: paths.clone(),
            files: Files::open(&writer.db, &mut writer.dims)?,
            writer,
            holders: None,
            cleaned: None,
            polled: Vec::new(),
            retry: false,
            waiting: HashSet::new(),
            batch: BATCH_EVENTS,
        })
    }

    /// Logs and folders of all apps that could not be read.
    pub fn failures(&self) -> Result<i64> {
        APPS.into_iter()
            .map(|app| {
                let health: Option<Health> = read(&self.writer.db, "health", app)?;
                Ok(health.unwrap_or_default().failures)
            })
            .sum()
    }

    /// Frees the memory that a long import has filled.
    pub fn release(&mut self) -> Result<()> {
        self.holders = None;
        self.writer.release()
    }

    /// Reads every log that has something new. Returns how many logs and events.
    pub fn scan(&mut self, archive: &mut impl Archive, full: bool) -> Result<(usize, usize)> {
        let (mut logs, mut events) = (0, 0);
        for (app, path) in self.discover(full)?.pending {
            events += self.index_found(archive, app, &path, full)?;
            logs += 1;
        }
        Ok((logs, events))
    }

    fn begin(&mut self) -> Result<()> {
        if self.writer.begin()? {
            self.holders = None;
            self.files = Files::open(&self.writer.db, &mut self.writer.dims)?;
        }
        Ok(())
    }

    fn rollback(&mut self) -> Result<()> {
        self.writer.rollback()?;
        self.files = Files::open(&self.writer.db, &mut self.writer.dims)?;
        Ok(())
    }

    fn finish<T>(&mut self, result: Result<T>) -> Result<T> {
        let result = result.and_then(|value| {
            self.writer.commit(Instant::now(), 0)?;
            Ok(value)
        });
        if result.is_err() {
            self.rollback()?;
        }
        result
    }

    fn find(&mut self, path: &Path) -> Result<Option<File>> {
        self.files
            .find(&self.writer.db, &mut self.writer.dims, path)
    }

    fn row(&mut self, app: App, path: &Path) -> Result<Option<File>> {
        match (self.find(path)?, app.poorer(path)) {
            (None, Some(poorer)) => self.find(&poorer),
            (row, _) => Ok(row),
        }
    }

    fn recount(&self, before: Option<&File>, after: &File) -> Result<()> {
        let old = before.map(Count::of).unwrap_or_default();
        let new = Count::of(after);
        if old == new {
            return Ok(());
        }
        let db = &self.writer.db;
        let mut count: Count = read(db, "count", after.app)?.unwrap_or_default();
        count.add(old.negative());
        count.add(new);
        write(db, "count", after.app, &count)
    }
}

fn read<T: for<'a> Deserialize<'a>>(db: &Connection, what: &str, app: App) -> Result<Option<T>> {
    let text = meta::text(db, &format!("{what}:{}", app.label()))?;
    Ok(text.map(|text| serde_json::from_str(&text)).transpose()?)
}
fn write(db: &Connection, what: &str, app: App, value: &impl Serialize) -> Result<()> {
    let key = format!("{what}:{}", app.label());
    meta::set_text(db, &key, &serde_json::to_string(value)?)
}

/// Modification time in nanoseconds. 0 when the file system has none.
pub(super) fn stamp(meta: &Metadata) -> i64 {
    let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let age = modified.duration_since(SystemTime::UNIX_EPOCH);
    age.unwrap_or_default().as_nanos() as i64
}
fn is_recent(meta: &Metadata) -> bool {
    let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    modified.elapsed().unwrap_or_default() <= Duration::from_secs(INITIAL_DAYS * 86_400)
}

/// What a log keeps wherever it goes: its app and `log_name`.
type Name<'a> = (u32, Option<(&'a str, &'a str)>);
fn name(app: App, path: &Path) -> Name<'_> {
    (app.number(), log_name(app, path))
}

fn slot(app: App) -> usize {
    app.number() as usize - 1
}

mod discovery;
pub use discovery::survey;

struct Log<'a> {
    app: App,
    path: &'a Path,
    /// Its path below the folder of the app.
    relative: &'a Path,
    file: fs::File,
    /// As it was when it was opened. What is appended later waits for the next call, even when a
    /// client writes faster than this reads.
    size: u64,
    stamp: i64,
    packed: bool,
}
impl Log<'_> {
    fn lines(&self, offset: u64) -> Result<Lines> {
        let length = if self.packed {
            u64::MAX
        } else {
            self.size - offset
        };
        Ok(Lines {
            reader: reader(platform::stream(&self.file)?, self.packed, offset)?.take(length),
            tail: self.packed.then(Vec::new),
        })
    }

    /// `files::guard` of a log that is not packed. Does not move the reader.
    fn guard(&self, offset: u64) -> Result<i64> {
        let mut tail = vec![0; offset.min(TAIL as u64) as usize];
        let start = offset - tail.len() as u64;
        platform::read_exact_at(&self.file, &mut tail, start)?;
        Ok(guard(&tail))
    }

    fn continues(&self, row: &File) -> Result<bool> {
        let offset = row.offset as u64;
        Ok(!self.packed
            && row.parser == CURSOR_SCHEMA
            && (1..=self.size).contains(&offset)
            && self.guard(offset)? == row.guard)
    }

    fn found(&self) -> Result<Found> {
        Ok(Found {
            app: self.app,
            path: self.path.into(),
            size: i64::try_from(self.size)?,
            stamp: self.stamp,
            eligible: true,
        })
    }
}
/// Bytes that `files::guard` covers.
const TAIL: usize = 256;

/// The rest of a log. Remembers the end of a packed one, where nothing can be read twice.
struct Lines {
    reader: io::Take<Box<dyn BufRead>>,
    tail: Option<Vec<u8>>,
}
impl Read for Lines {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let count = self.fill_buf()?.read(out)?;
        self.consume(count);
        Ok(count)
    }
}
impl BufRead for Lines {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.reader.fill_buf()
    }
    fn consume(&mut self, count: usize) {
        if let Some(tail) = &mut self.tail
            && let Ok(block) = self.reader.fill_buf()
        {
            let block = &block[..count.min(block.len())];
            tail.extend_from_slice(&block[block.len().saturating_sub(TAIL)..]);
            tail.drain(..tail.len().saturating_sub(TAIL));
        }
        self.reader.consume(count);
    }
}

mod ingest;

/// Missing permissions and other errors of the system pass. A log that cannot be understood stays so until
/// it changes.
fn is_temporary(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        let io = cause.downcast_ref::<io::Error>();
        io.is_some_and(|error| error.raw_os_error().is_some())
    })
}

fn is_denied(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        let io = cause.downcast_ref::<io::Error>();
        io.is_some_and(|error| error.kind() == io::ErrorKind::PermissionDenied)
    })
}

/// The store itself cannot be written now, but the same work can succeed later.
pub fn is_passing(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        let error = cause.downcast_ref::<rusqlite::Error>();
        matches!(
            error.and_then(rusqlite::Error::sqlite_error_code),
            Some(
                ErrorCode::DiskFull
                    | ErrorCode::DatabaseBusy
                    | ErrorCode::DatabaseLocked
                    | ErrorCode::SystemIoFailure
            )
        )
    })
}
