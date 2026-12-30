//! What the user chose. Prices, marks and evaluations are records of the history, and the settings of
//! this computer are in here.sqlite3.
//!
//! The previous version kept all of it in files of its own. It moved them itself before this version
//! was installed, and said so in here.sqlite3. In a folder where it did not, this version leaves the
//! files alone and says on every page what is missing.
use super::{Folder, local::Local};
use crate::{history::store::meta, infra::paths::Paths};
use anyhow::{Context, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// In here.sqlite3: nothing is left in the files. The previous version gave it this name.
const MOVED: &str = "report/personal";
/// In the history, for the time after here.sqlite3 was lost: it was there, and nothing is left in the
/// files of the previous version.
const KNOWN: &str = "moved";
/// The events of the previous version. This version never opens the file.
const PREVIOUS: &str = "activity-v2.sqlite3";
const STARTUP: &str = "startup.initialized";
const DAMAGE: &str = "damage";

fn known(folder: &Folder) -> Result<bool> {
    let history = folder.snapshot()?;
    let known = history.map(|history| meta::int(&history.db, KNOWN));
    Ok(known.transpose()?.flatten() == Some(1))
}

/// Whether prices, marks, evaluations and settings are still in the files of the previous version.
pub(crate) fn left_behind(paths: &Paths) -> Result<bool> {
    if !paths.state.join(PREVIOUS).try_exists()? {
        return Ok(false);
    }
    let folder = Folder::new(&paths.state)?;
    let moved = || -> Result<Option<bool>> {
        let here = folder.local_snapshot()?;
        Ok(here.map(|here| here.get(MOVED)).transpose()?.flatten())
    };
    let moved = moved();
    if matches!(moved, Ok(Some(true))) || known(&folder)? {
        return Ok(false);
    }
    moved.map(|_| true)
}

pub(crate) const LEFT_BEHIND: &str =
    "The previous version of agentsDash still has your prices, marks and evaluations.";

/// Refuses what would show or store them as if there were none.
pub(crate) fn ready(paths: &Paths) -> Result<()> {
    anyhow::ensure!(!left_behind(paths)?, LEFT_BEHIND);
    Ok(())
}

pub(super) fn remember(paths: &Paths, db: &Connection) -> Result<()> {
    if meta::int(db, KNOWN)? != Some(1) && !left_behind(paths)? {
        meta::set_int(db, KNOWN, 1)?;
    }
    Ok(())
}

/// The settings of this computer. None before anything was set, and an error when they are lost.
pub(crate) fn here(paths: &Paths) -> Result<Option<Local>> {
    let folder = Folder::new(&paths.state)?;
    let here = folder.local_snapshot()?;
    anyhow::ensure!(
        here.is_some() || !known(&folder)?,
        "Local settings are missing"
    );
    Ok(here)
}

/// Settings of this computer that could not be read, until the user knows of it.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Damage {
    at: i64,
    file: Option<String>,
}

impl Damage {
    pub fn title(&self) -> String {
        let day = chrono::DateTime::from_timestamp_millis(self.at).map(|at| {
            let day = at.with_timezone(&chrono::Local).format("%-d %b");
            format!(" on {day}")
        });
        format!(
            "Local settings could not be read{}",
            day.unwrap_or_default()
        )
    }
    pub fn detail(&self) -> String {
        let lost = "agentsDash went on with the default ones. Check whether collecting is paused, the island, Resources and the evaluation schedule, choose the backup folder again and pair your other computers again. Prices, marks and results were not in this file.";
        match &self.file {
            Some(file) => format!("{lost} The damaged file is still in the data folder as {file}."),
            None => lost.into(),
        }
    }
}

/// Call before the resident process uses the settings; returns what the user has to know.
pub(crate) fn mend(paths: &Paths) -> Result<Option<Damage>> {
    let folder = Folder::new(&paths.state)?;
    // A damaged history is repaired later, and says nothing now.
    let lost = folder.mend_local(known(&folder).unwrap_or(false))?;
    let Some(here) = folder.local_snapshot()? else {
        return Ok(None);
    };
    let Some(lost) = lost else {
        return here.get(DAMAGE);
    };
    let damage = Damage {
        at: crate::infra::now(),
        file: lost.kept,
    };
    drop(here);
    let here = folder.local()?;
    here.set(DAMAGE, &damage)?;
    // The first start is over, so nothing may decide again about the start at sign-in.
    here.set(STARTUP, &true)?;
    Ok(Some(damage))
}

pub(crate) fn forget_damage(paths: &Paths) -> Result<()> {
    Folder::new(&paths.state)?.local()?.clear(DAMAGE)
}

/// One process owns these choices. Whoever reads one and then writes it holds this meanwhile.
pub(crate) fn hold() -> MutexGuard<'static, ()> {
    static CHOICES: Mutex<()> = Mutex::new(());
    CHOICES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether this computer has ever decided about starting at sign-in. An error is no answer. A folder of
/// the previous version has decided.
pub fn startup_known(paths: &Paths) -> Result<bool> {
    let known = here(paths)?.map(|here| here.get(STARTUP)).transpose()?;
    Ok(known.flatten() == Some(true) || left_behind(paths)?)
}

pub fn startup_decided(paths: &Paths) -> Result<()> {
    let folder = Folder::new(&paths.state)?;
    folder.local()?.set(STARTUP, &true)
}

/// The settings for a change. They are made when there are none yet.
pub(crate) fn change(paths: &Paths) -> Result<Local> {
    drop(here(paths)?);
    Folder::new(&paths.state)?
        .local()
        .context("Could not open local settings")
}
