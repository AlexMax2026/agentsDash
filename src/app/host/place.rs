//! Handles a folder moved or copied to another machine. The original may still run there, so this
//! one must neither pay for the same evaluations nor count its traffic under the same identity.
use crate::{
    app::connection::machine,
    eval,
    gateway::storage,
    history::{
        Folder,
        local::{Id, Local},
        write::queue::Queue,
    },
    infra::paths::Paths,
};
use anyhow::Result;

/// The machine that this folder was used on last, in here.sqlite3.
const MACHINE: &str = "machine";

/// Before the gateway and the schedule start. It can be repeated when something fails in between.
pub(super) fn check(paths: &Paths, history: &Queue) -> Result<()> {
    let folder = Folder::new(&paths.state)?;
    let (here, machine, last) = compare(&folder)?;
    if last == Some(machine) {
        return Ok(());
    }
    if last.is_some() {
        eprintln!(
            "This folder comes from another computer. Evaluations wait until they are resumed."
        );
        eval::halt(paths, history)?;
        storage::depart(paths)?;
    }
    here.set(MACHINE, &machine)
}

/// This machine, and the last one when that is known.
fn compare(folder: &Folder) -> Result<(Local, Id, Option<Id>)> {
    let here = folder.local()?;
    let machine = machine::of(folder)?;
    let last = match here.get::<Id>(MACHINE)? {
        Some(last) => Some(last),
        // The pairing knew it before this setting existed.
        None => match folder.snapshot()? {
            Some(history) => machine::bound(&history.db)?,
            None => None,
        },
    };
    Ok((here, machine, last))
}
