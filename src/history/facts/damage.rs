//! Corruption or missing data encountered by a history reader. Readers only leave a sidecar note; the resident process diagnoses and repairs it.
use super::Row;
use anyhow::Result;
use rusqlite::{Connection, functions::FunctionFlags};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Damaged {
    /// An index from event keys to sessions.
    Keys,
    /// A record or a derived row of this session.
    Session(u32),
    /// A record, by its row number.
    Row(i64),
}
impl std::fmt::Display for Damaged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Keys => write!(f, "Damaged key index"),
            Self::Session(id) => write!(f, "Damaged rows of session {id}"),
            Self::Row(id) => write!(f, "Damaged record {id}"),
        }
    }
}
impl std::error::Error for Damaged {}

/// One number for each, as `mend` stores them.
impl From<Damaged> for i64 {
    fn from(value: Damaged) -> Self {
        match value {
            Damaged::Keys => 0,
            Damaged::Session(id) => id.into(),
            Damaged::Row(id) => -id,
        }
    }
}
impl From<i64> for Damaged {
    fn from(value: i64) -> Self {
        match u32::try_from(value) {
            Ok(0) => Self::Keys,
            Ok(id) => Self::Session(id),
            Err(_) => Self::Row(value.saturating_neg()),
        }
    }
}

/// Says where an error comes from, unless SQLite itself failed.
pub(crate) fn blame<T>(result: Result<T>, what: Damaged) -> Result<T> {
    result.map_err(|error| {
        if failed(&error) || found(&error).is_some() {
            error
        } else {
            error.context(what)
        }
    })
}
pub(crate) fn failed(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        let cause = cause.downcast_ref::<rusqlite::Error>();
        cause.is_some_and(|error| error.sqlite_error_code().is_some())
    })
}
pub(crate) fn found(error: &anyhow::Error) -> Option<Damaged> {
    error.downcast_ref().copied()
}

/// True for a record `r` of the book `b` whose bytes are those that it was stored with.
pub(crate) const SOUND: &str = "CASE WHEN EXISTS(SELECT 1 FROM missing m
    WHERE m.book=r.book AND m.kind=r.kind AND m.key=r.key) THEN 0
    ELSE sound(r.id,b.uid,r.kind,r.key,r.month,r.life,r.number,r.format,r.hash,r.body) END";

pub(crate) fn register(db: &Connection) -> Result<()> {
    let notes = notes(db);
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    db.create_scalar_function("sound", 10, flags, move |args| {
        let check = || -> Result<()> {
            let row = Row {
                kind: args.get(2)?,
                key: args.get_raw(3).as_blob()?,
                month: args.get(4)?,
                format: args.get(7)?,
                body: args.get_raw(9).as_blob_or_null()?,
            };
            row.verify(&args.get(1)?, args.get(5)?, args.get(6)?, args.get(8)?)
        };
        let sound = check().is_ok();
        if let (false, Some(notes)) = (sound, &notes) {
            leave(notes, Damaged::Row(args.get(0)?));
        }
        Ok(sound)
    })?;
    Ok(())
}

/// The notes of the history that this connection has open. None for any other file.
pub(crate) fn notes(db: &Connection) -> Option<PathBuf> {
    let path = Path::new(db.path()?);
    let history = crate::history::Folder::is_history(path);
    history.then(|| path.with_file_name("history.repair"))
}
pub(crate) fn note(db: &Connection, what: Damaged) {
    if let Some(notes) = notes(db) {
        leave(&notes, what);
    }
}
/// Pages of any process can do this, and several at once.
pub(crate) fn leave(notes: &Path, what: Damaged) {
    const ENOUGH: usize = 1 << 16;
    let line = format!("{}\n", i64::from(what));
    let known = fs::read_to_string(notes).unwrap_or_default();
    if known.len() > ENOUGH || known.split_inclusive('\n').any(|known| known == line) {
        return;
    }
    let file = fs::File::options().create(true).append(true).open(notes);
    if let Err(error) = file.and_then(|mut file| file.write_all(line.as_bytes())) {
        eprintln!("Could not note the damaged history: {error}");
    }
}
/// Takes the notes away. One that is left meanwhile stays for the next time.
pub(crate) fn collect(notes: &Path) -> Result<Vec<Damaged>> {
    let taken = notes.with_extension("repairing");
    if !taken.try_exists()? {
        if !notes.try_exists()? {
            return Ok(Vec::new());
        }
        fs::rename(notes, &taken)?;
    }
    let text = String::from_utf8_lossy(&fs::read(&taken)?).into_owned();
    fs::remove_file(taken)?;
    let numbers = text.lines().filter_map(|line| line.parse::<i64>().ok());
    Ok(numbers.map(Damaged::from).collect())
}
