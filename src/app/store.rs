//! Checks the history and prints its events. The resident process repairs what it can on its own.
use crate::{
    activity::adapters::APPS,
    history::{
        Folder,
        derive::session,
        store::{
            dump::{self, Wanted},
            ids::day,
        },
    },
    infra::paths::Paths,
};
use anyhow::{Context, Result, bail, ensure};
use chrono::NaiveDate;
use serde_json::json;
use std::io::Write;

pub(super) fn command(paths: &Paths, args: &[String], out: impl Write) -> Result<()> {
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["verify"] => check(paths, out),
        ["dump", ref options @ ..] => dump(paths, options, out),
        _ => bail!("Expected: store verify | {DUMP}"),
    }
}

/// Reads everything that the history has, and fails at the first damage: the file, the hash of every
/// record, the sums that prove that none is missing, and the events of every session.
fn check(paths: &Paths, mut out: impl Write) -> Result<()> {
    let history = Folder::new(&paths.state)?.snapshot()?;
    let history = history.context("There is no history yet")?;
    let records = history.verify()?;
    let events = session::verify(&history.db)?;
    writeln!(out, "{}", json!({"records":records,"events":events}))?;
    Ok(out.flush()?)
}

const DUMP: &str = "store dump (--day YYYY-MM-DD | --app APP --thread ID) [--limit N]";

fn dump(paths: &Paths, options: &[&str], out: impl Write) -> Result<()> {
    let (options, limit) = match options {
        [rest @ .., "--limit", limit] => (rest, limit.parse().context("Expected a limit")?),
        rest => (rest, usize::MAX),
    };
    let wanted = match options {
        ["--day", date] => {
            let date: NaiveDate = date.parse().context("Expected a day as YYYY-MM-DD")?;
            let midnight = date.and_time(Default::default()).and_utc();
            ensure!(midnight.timestamp() >= 0, "The store begins in 1970");
            Wanted::Day(day(midnight.timestamp_millis())?)
        }
        ["--app", app, "--thread", thread] => {
            let app = APPS.into_iter().find(|known| known.label() == *app);
            let Some(app) = app else {
                bail!("Expected an app: Codex, Claude Code or agy");
            };
            Wanted::Session(app, thread)
        }
        _ => bail!("Expected: {DUMP}"),
    };
    dump::dump(paths, wanted, limit, out)
}
