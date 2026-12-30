//! Opens the history of this computer for writing, in whatever state its files are.
//!
//! ```text
//! damaged file -------> rescue -------+
//! only a backup ------> recover ------+-> History -> compared with its backup
//! nothing ------------> a new one ----+           -> its identifier in here.sqlite3
//! ```
use super::{
    Folder, History, backup,
    folder::{self, Lease},
    local::Id,
    personal,
};
use crate::infra::{paths::Paths, secrets};
use anyhow::{Result, ensure};
use rusqlite::Connection;

/// In here.sqlite3, so that a history that is made again is still that of this computer. Its copies on
/// other computers can then fill it.
const BOOK: &str = "book";

/// The identifier of this computer in every history.
pub fn uid(paths: &Paths) -> Result<Id> {
    if let Some(uid) = Folder::new(&paths.state)?.own_id()? {
        return Ok(uid);
    }
    identity(paths)
}
fn identity(paths: &Paths) -> Result<Id> {
    let here = Folder::new(&paths.state)?.local_snapshot()?;
    if let Some(id) = here.map(|here| here.get(BOOK)).transpose()?.flatten() {
        return Ok(id);
    }
    let id = secrets::id()?;
    ensure!(id.len() == 32, "Invalid computer ID");
    Ok(u128::from_str_radix(&id, 16)?.to_be_bytes())
}

pub fn open(paths: &Paths) -> Result<History> {
    let lease = Folder::new(&paths.state)?.lease()?;
    open_with(paths, lease)
}
pub(crate) fn open_with(paths: &Paths, lease: Lease) -> Result<History> {
    let folder = Folder::new(&paths.state)?;
    let history = found(paths, &folder, lease)?;
    let uid: Id = history
        .db
        .query_row("SELECT uid FROM book WHERE id=1", [], |r| r.get(0))?;
    // Settings that cannot be opened wait for their repair, and the history goes on without them.
    if let Err(error) = keep(paths, &folder, &history.db, uid) {
        folder.note(&error);
    }
    Ok(history)
}
fn keep(paths: &Paths, folder: &Folder, db: &Connection, uid: Id) -> Result<()> {
    let here = personal::here(paths)?;
    let known: Option<Id> = here.map(|here| here.get(BOOK)).transpose()?.flatten();
    if known != Some(uid) {
        folder.local()?.set(BOOK, &uid)?;
    }
    personal::remember(paths, db)
}
fn found(paths: &Paths, folder: &Folder, lease: Lease) -> Result<History> {
    let rescue = || backup::rescue(folder, &lease, || identity(paths));
    rescue()?;
    if !folder.path().try_exists()? && folder.saved()?.is_some() {
        return folder.recover_with(lease);
    }
    let start = || folder.initialize(uid(paths)?, lease.clone(), |_| Ok(()));
    let mut history = match start() {
        // Damage outside the first pages shows only now.
        Err(error) if folder::corrupt(&error) => {
            folder.suspect(&error);
            ensure!(rescue()?, "Damaged history file");
            start()?
        }
        result => result?,
    };
    // The backup is a holder too. Without it, or with an unreadable one,
    // collection goes on with this file.
    if let Err(error) = history.consult_backup() {
        folder.suspect(&error);
        folder.note(&error);
        eprintln!("Could not compare the history with its backup: {error}");
    }
    Ok(history)
}
