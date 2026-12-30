//! Rows of source logs. A log keeps its row when it is compressed, archived or moved, so it is not
//! read again and the events in it still lead to their original text.
//!
//! ```text
//! path on disk -> number(path) -> row        most logs
//!              -> Files::moved -> row        logs with the flag MOVED
//! ```
use super::dims::Dims;
use crate::{
    activity::adapters::{App, CURSOR_SCHEMA, Cursor, reader::reader},
    infra::platform::path_key,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, Row, params};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

pub const PRESENT: u32 = 1;
/// It was read to its end.
pub const COMPLETE: u32 = 2;
/// The gateway's copy has a gap.
pub const GAPS: u32 = 4;
/// It could not be parsed. Try again when it changes.
pub const FAILED: u32 = 8;
/// Every event in it is a copy of one that another file holds.
pub const COPIES: u32 = 16;
/// The number is not the hash of the current path. Only this module changes it.
pub const MOVED: u32 = 32;

/// Bytes before an offset that `guard` covers.
const TAIL: u64 = 256;
/// Largest JSON of a cursor that is read back.
const CURSOR_LIMIT: u64 = 64 << 20;
/// A log that did not change for so long rarely grows again.
const CURSOR_DAYS: i64 = 30;

/// One row of `file` without its cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// Never changes, also when the log moves.
    pub id: i64,
    pub app: App,
    pub path: PathBuf,
    /// Size and modification time in nanoseconds when it was last seen on disk.
    pub size: i64,
    pub stamp: i64,
    /// Bytes that are in the store, decompressed for a packed log, and `guard` of the end of them.
    pub offset: i64,
    pub guard: i64,
    /// `CURSOR_SCHEMA` of the parser that read it.
    pub parser: u32,
    /// Lines that were skipped.
    pub bad: i64,
    pub flags: u32,
}
impl File {
    /// Events in the store point to this row. Only then is it worth finding a log that is gone, and
    /// only a row without them may be deleted.
    pub fn has_events(&self) -> bool {
        // A log that was emptied has read nothing, but the events of its old text stay.
        // One that a recovery lets be read again still has them too.
        (self.parser != 0 || self.offset > 0) && self.flags & COPIES == 0
    }

    /// The store has every line that the log had when it was last seen. `behind` asks the same of
    /// all rows at once.
    pub fn is_current(&self) -> bool {
        self.flags & COMPLETE != 0 && self.parser == CURSOR_SCHEMA
    }

    /// Whether the log at `path`, of the same app, is this one after it was compressed, archived or
    /// moved. Reads it only when the names agree. An error means that the log cannot be read, so
    /// nobody knows yet: it may still be being written.
    pub fn identify(&self, path: &Path) -> Result<Identity> {
        let blank = self.offset == 0;
        if blank || !self.has_events() || log_name(self.app, &self.path) != log_name(self.app, path)
        {
            return Ok(Identity::Other);
        }
        Ok(match End::read(path, self.offset)? {
            Some(end) if end.guard == self.guard => Identity::Same { grown: end.more },
            _ => Identity::Other,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Identity {
    Other,
    /// `grown`: something follows `offset`, so the row is no longer `COMPLETE`.
    Same {
        grown: bool,
    },
}

/// The part of a path that a log keeps wherever it goes: its name without `.zst`. Every agy log has
/// the same name, so there the folder of the conversation comes first.
pub fn log_name(app: App, path: &Path) -> Option<(&str, &str)> {
    let name = path.file_name()?.to_str()?;
    let folder = match app {
        App::Codex | App::Claude => "",
        App::Agy => path.ancestors().nth(3)?.file_name()?.to_str()?,
    };
    Some((folder, name.strip_suffix(".zst").unwrap_or(name)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End {
    pub guard: i64,
    pub more: bool,
}
impl End {
    /// None when the log ends before `offset`. Decompresses a packed log once, up to there.
    pub fn read(path: &Path, offset: i64) -> Result<Option<Self>> {
        let offset = u64::try_from(offset).context("Invalid offset of a log")?;
        let length = offset.min(TAIL);
        let packed = path.extension().is_some_and(|x| x == "zst");
        let mut log = reader(fs::File::open(path)?, packed, offset - length)?;
        let mut tail = Vec::new();
        (&mut log).take(length).read_to_end(&mut tail)?;
        if (tail.len() as u64) < length {
            return Ok(None);
        }
        Ok(Some(Self {
            guard: guard(&tail),
            more: io::copy(&mut log.take(1), &mut io::sink())? > 0,
        }))
    }
}

/// The rows of `file` by current path. Remembers in memory which logs have moved, because their
/// number is no longer the hash of their path.
#[derive(Default)]
pub struct Files {
    /// Row numbers by `number` of the current path, for rows with the flag `MOVED`. The hash takes
    /// a tenth of the memory of the path, and `find` compares the path of the row anyway.
    moved: HashMap<i64, i64>,
}
impl Files {
    /// Reads which logs have moved. The caller opens it again after a rollback.
    pub fn open(db: &Connection, dims: &mut Dims) -> Result<Self> {
        let mut statement = db.prepare("SELECT id,dir,name FROM file WHERE flags&?")?;
        let mut rows = statement.query([MOVED])?;
        let mut moved = HashMap::new();
        while let Some(row) = rows.next()? {
            let dir = dims.text(db, row.get(1)?)?;
            let path = Path::new(dir).join(row.get_ref(2)?.as_str()?);
            moved.insert(number(&path), row.get(0)?);
        }
        Ok(Self { moved })
    }

    pub fn find(&self, db: &Connection, dims: &mut Dims, path: &Path) -> Result<Option<File>> {
        let number = number(path);
        let id = self.moved.get(&number).copied().unwrap_or(number);
        let mut statement =
            db.prepare_cached(&format!("SELECT {COLUMNS},dir FROM file WHERE id=?"))?;
        let mut rows = statement.query([id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let file = file(row, dims.text(db, row.get(DIR)?)?)?;
        // The number of this path can belong to a log that has moved away.
        Ok((file.path == path).then_some(file))
    }

    /// Calls `visit` with every row, in no useful order. Meant for one pass per scan of the folders:
    /// it holds a single row in memory.
    pub fn each(&self, db: &Connection, mut visit: impl FnMut(File) -> Result<()>) -> Result<()> {
        // Not through `Dims`: this many folders would push everything else out of its caches.
        let mut statement = db.prepare_cached(&format!(
            "SELECT {COLUMNS},(SELECT text FROM name WHERE id=dir) FROM file"
        ))?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            visit(file(row, row.get_ref(DIR)?.as_str()?)?)?;
        }
        Ok(())
    }

    /// Adds a row for a log seen for the first time, with nothing read. The number differs from the
    /// hash of the path when a log that moved away already has that one.
    pub fn add(&mut self, db: &Connection, dims: &mut Dims, app: App, path: &Path) -> Result<File> {
        ensure!(
            self.find(db, dims, path)?.is_none(),
            "{} already has a row",
            path.display()
        );
        let (id, moved) = free_number(db, path)?;
        let file = File {
            id,
            app,
            path: path.into(),
            size: 0,
            stamp: 0,
            offset: 0,
            guard: guard(&[]),
            parser: 0,
            bad: 0,
            flags: if moved { PRESENT | MOVED } else { PRESENT },
        };
        let (dir, name) = split(path)?;
        db.prepare_cached(
            "INSERT INTO file(id,app,dir,name,size,stamp,offset,guard,parser,bad,flags)
             VALUES(?,?,?,?,?,?,?,?,?,?,?)",
        )?
        .execute(params![
            file.id,
            file.app.number(),
            dims.name(db, dir)?,
            name,
            file.size,
            file.stamp,
            file.offset,
            file.guard,
            file.parser,
            file.bad,
            file.flags
        ])?;
        if moved {
            self.moved.insert(number(path), id);
        }
        Ok(file)
    }

    /// Writes every column of a row except its path and cursor. `MOVED` stays as it is stored.
    pub fn save(&self, db: &Connection, file: &File) -> Result<()> {
        let File {
            id,
            app: _,
            path: _,
            size,
            stamp,
            offset,
            guard,
            parser,
            bad,
            flags,
        } = file;
        let changed = db
            .prepare_cached(
                "UPDATE file SET size=?1,stamp=?2,offset=?3,guard=?4,parser=?5,bad=?6,
                 flags=(?7&~?8)|(flags&?8) WHERE id=?9",
            )?
            .execute(params![
                size, stamp, offset, guard, parser, bad, flags, MOVED, id
            ])?;
        ensure!(changed == 1, "File {id} is not in the database");
        Ok(())
    }

    /// The log was compressed, archived or moved to `path`, as `File::identify` found. The caller
    /// has set `size` and `stamp` to what is at `path`, and cleared `COMPLETE` if the log has grown.
    /// Number, offset and cursor stay, and `FAILED` goes, so that the log is tried once more. A row
    /// at `path` that no event points to is removed.
    pub fn moved(
        &mut self,
        db: &Connection,
        dims: &mut Dims,
        file: &mut File,
        path: &Path,
    ) -> Result<()> {
        if let Some(other) = self.find(db, dims, path)?
            && other.id != file.id
        {
            ensure!(
                !other.has_events(),
                "{} already has events of its own",
                path.display()
            );
            db.prepare_cached("DELETE FROM file WHERE id=?")?
                .execute([other.id])?;
        }
        self.moved.remove(&number(&file.path));
        let number = number(path);
        // The hash of the path fits again after a log came back.
        file.flags = file.flags & !(MOVED | FAILED) | PRESENT;
        if number == file.id {
            self.moved.remove(&number);
        } else {
            self.moved.insert(number, file.id);
            file.flags |= MOVED;
        }
        file.path = path.into();
        let (dir, name) = split(path)?;
        db.prepare_cached("UPDATE file SET dir=?,name=?,flags=? WHERE id=?")?
            .execute(params![dims.name(db, dir)?, name, file.flags, file.id])?;
        self.save(db, file)
    }

    /// Where parsing continues. None when the cursor was dropped and the log must be read again.
    pub fn cursor(&self, db: &Connection, file: i64) -> Result<Option<Cursor>> {
        let packed: Option<Vec<u8>> = db
            .prepare_cached("SELECT cursor FROM file WHERE id=?")?
            .query_row([file], |r| r.get(0))?;
        let Some(packed) = packed else {
            return Ok(None);
        };
        let mut json = Vec::new();
        zstd::Decoder::new(&packed[..])?
            .take(CURSOR_LIMIT)
            .read_to_end(&mut json)?;
        let cursor = serde_json::from_slice(&json)
            .with_context(|| format!("The cursor of file {file} is damaged"))?;
        Ok(Some(cursor))
    }

    pub fn set_cursor(&self, db: &Connection, file: i64, cursor: Option<&Cursor>) -> Result<()> {
        let packed = cursor
            .map(|cursor| -> Result<_> {
                Ok(zstd::encode_all(&serde_json::to_vec(cursor)?[..], 3)?)
            })
            .transpose()?;
        db.prepare_cached("UPDATE file SET cursor=? WHERE id=?")?
            .execute(params![packed, file])?;
        Ok(())
    }

    /// Drops the cursors of logs that were read to their end and have not changed for 30 days before
    /// `now`, in milliseconds. Returns how many. If such a log grows, it is read from the start and
    /// the index of keys sorts out the copies.
    pub fn drop_cursors(&self, db: &Connection, now: i64) -> Result<usize> {
        let oldest = (now - CURSOR_DAYS * super::DAY).saturating_mul(1_000_000);
        Ok(db
            .prepare_cached(
                "UPDATE file SET cursor=NULL WHERE cursor IS NOT NULL AND stamp<? AND flags&?",
            )?
            .execute(params![oldest, COMPLETE])?)
    }
}

pub fn get(db: &Connection, id: i64) -> Result<Option<File>> {
    select(db, "WHERE id=?", id).map(|rows| rows.into_iter().next())
}

/// Whether a log on disk has more than the store, and whether one of these was never read by this
/// parser. A log that failed is left out, because it waits for a change.
///
/// The time of such a log says nothing about when the events in it begin: `stamp` is that of its
/// last change.
pub fn behind(db: &Connection) -> Result<[bool; 2]> {
    // `File::is_current` in SQL.
    let answer = db
        .prepare_cached(
            "SELECT count(*)>0, coalesce(max(parser<>?1),0) FROM file
             WHERE flags&?2=?3 AND NOT(flags&?4 AND parser=?1)",
        )?
        .query_row(
            params![CURSOR_SCHEMA, PRESENT | FAILED, PRESENT, COMPLETE],
            |r| Ok([r.get(0)?, r.get(1)?]),
        )?;
    Ok(answer)
}

fn select(db: &Connection, rest: &str, value: i64) -> Result<Vec<File>> {
    let mut statement = db.prepare_cached(&format!(
        "SELECT {COLUMNS},(SELECT text FROM name WHERE id=dir) FROM file {rest}"
    ))?;
    let mut rows = statement.query([value])?;
    let mut files = Vec::new();
    while let Some(row) = rows.next()? {
        files.push(file(row, row.get_ref(DIR)?.as_str()?)?);
    }
    Ok(files)
}

const COLUMNS: &str = "id,app,name,size,stamp,offset,guard,parser,bad,flags";
const DIR: usize = 10;

fn file(row: &Row, dir: &str) -> Result<File> {
    let app = row.get(1)?;
    Ok(File {
        id: row.get(0)?,
        app: App::from_number(app).with_context(|| format!("Unknown app {app}"))?,
        path: Path::new(dir).join(row.get_ref(2)?.as_str()?),
        size: row.get(3)?,
        stamp: row.get(4)?,
        offset: row.get(5)?,
        guard: row.get(6)?,
        parser: row.get(7)?,
        bad: row.get(8)?,
        flags: row.get(9)?,
    })
}

fn split(path: &Path) -> Result<(&str, &str)> {
    path.parent()
        .and_then(Path::to_str)
        .zip(path.file_name().and_then(|name| name.to_str()))
        .with_context(|| format!("{} cannot be stored as a log path", path.display()))
}

/// The number for a new row, and whether it differs from the hash of the path.
fn free_number(db: &Connection, path: &Path) -> Result<(i64, bool)> {
    let mut taken = db.prepare_cached("SELECT 1 FROM file WHERE id=?")?;
    let mut id = number(path);
    let mut attempt = 0;
    while taken.exists([id])? {
        attempt += 1;
        let mut hash = blake3::Hasher::new();
        hash.update(&path_key(path));
        hash.update(format!("\0{attempt}").as_bytes());
        id = first_63_bits(hash.finalize());
    }
    Ok((id, attempt > 0))
}

pub fn number(path: &Path) -> i64 {
    first_63_bits(blake3::hash(&path_key(path)))
}

fn first_63_bits(hash: blake3::Hash) -> i64 {
    (first_64_bits(hash) >> 1) as i64
}
fn first_64_bits(hash: blake3::Hash) -> u64 {
    let mut bytes = [0; 8];
    bytes.copy_from_slice(&hash.as_bytes()[..8]);
    u64::from_be_bytes(bytes)
}

/// The first 8 bytes of blake3 over the last 256 decompressed bytes before an offset, or over all
/// of them when there are fewer. It tells whether two files start alike without reading them. Of a
/// longer `tail` only the end counts.
pub fn guard(tail: &[u8]) -> i64 {
    let start = tail.len().saturating_sub(TAIL as usize);
    first_64_bits(blake3::hash(&tail[start..])) as i64
}
