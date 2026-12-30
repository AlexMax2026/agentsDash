//! Whether this computer collects, and until when it did. `app.lock` tells whether the resident
//! process runs, and the history tells the rest, so nothing is written while no agent is active.
use super::{Folder, follow};
use crate::{history::store::meta, infra::paths::Paths};
use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

const KEY: &str = "service";

/// The last collection. It is written when one begins and when it ends.
#[derive(Default, Deserialize, Serialize)]
struct Service {
    started: i64,
    /// The program that collects, so that a window of another version can tell.
    version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stopped: Option<i64>,
}

fn read(db: &Connection) -> Result<Service> {
    let text = meta::text(db, KEY)?;
    let service = text.map(|text| serde_json::from_str(&text)).transpose()?;
    Ok(service.unwrap_or_default())
}
fn write(db: &Connection, service: &Service) -> Result<()> {
    meta::set_text(db, KEY, &serde_json::to_string(service)?)
}

pub(crate) fn begin(db: &Connection, version: &str, now: i64) -> Result<()> {
    write(
        db,
        &Service {
            started: now,
            version: version.into(),
            stopped: None,
        },
    )
}
/// Nothing is read any more, by a pause or at the end of the app.
pub(crate) fn end(db: &Connection, now: i64) -> Result<()> {
    let mut service = read(db)?;
    service.stopped = Some(now);
    write(db, &service)
}

/// A collection that a crash or a full disk cut off never said that it ended. The next writer says
/// it, at the time that `heartbeat` already shows for it, before it begins or stays paused.
pub(crate) fn settle(db: &Connection) -> Result<()> {
    let mut service = read(db)?;
    if service.version.is_empty() || service.stopped.is_some() {
        return Ok(());
    }
    service.stopped = Some(follow::stated_db(db)?.max(service.started));
    write(db, &service)
}

pub fn collecting(paths: &Paths) -> Result<bool> {
    let folder = Folder::new(&paths.state)?;
    if !folder.claimed()? {
        return Ok(false);
    }
    let Some(history) = folder.snapshot()? else {
        return Ok(false);
    };
    let service = read(&history.db)?;
    Ok(!service.version.is_empty() && service.stopped.is_none())
}

/// Until when this computer read its logs, and whether this program is the version that collects.
/// `collecting` is the answer of the function above. After a crash the last statement about the logs
/// has the time.
pub(crate) fn heartbeat(db: &Connection, collecting: bool, now: i64) -> Result<(i64, bool)> {
    let service = read(db)?;
    let current = service.version == env!("CARGO_PKG_VERSION");
    let time = match service.stopped {
        _ if collecting => now,
        Some(stopped) => stopped,
        None => follow::stated_db(db)?.max(service.started),
    };
    Ok((time, current))
}
