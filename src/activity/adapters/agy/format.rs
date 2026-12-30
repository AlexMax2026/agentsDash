//! The formats of Antigravity's logs and what they mean for reading. A log shows its format by its
//! name or its content. The version of the client and the operating system decide nothing.
//!
//! | format | a log shows it by | seen | reading |
//! |---|---|---|---|
//! | full | the name `transcript_full.jsonl` | desktop app up to 2.42.0 and CLI, 2026-12-07 to 2026-12-20 | every text is whole, an argument of a call is the value itself |
//! | short | the name `transcript.jsonl`, beside a full log with the same first row | beside every full log | not read: the same rows with long texts cut |
//! | short alone | the same name without such a full log | not yet | an argument is JSON inside a text, long texts are cut |
//! | short, plain | the same, and an argument that is no JSON inside a text | older versions | an argument is the value itself |
//!
//! The client appends a row to the short log first and to the full one less than 10 ms later.
use super::super::reader::{read_line, reader};
use serde_json::{Map, Value as V};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

const FOLDER: &str = ".system_generated/logs";
const FULL: &str = "transcript_full.jsonl";
const SHORT: &str = "transcript.jsonl";
const CUT: &str = "\n<truncated ";

/// Expects a path relative to the `brain` folder.
pub(crate) fn is_log(path: &Path) -> bool {
    let named = |name| path.ends_with(Path::new(FOLDER).join(name));
    path.components().count() == 4 && [FULL, SHORT].into_iter().any(named)
}

/// A full log with another first row began later than the short one, which then has more.
pub(crate) fn is_chosen(log: &Path) -> bool {
    let full = log.with_file_name(FULL);
    let full = match first_row(&log.with_file_name(SHORT)) {
        Some(row) => first_row(&full) == Some(row),
        None => is_file(&full),
    };
    full == log.ends_with(FULL)
}

/// The caller knows that no folder above is a symbolic link, but the other log can be one.
fn is_file(log: &Path) -> bool {
    fs::symlink_metadata(log).is_ok_and(|m| m.is_file())
}

pub(crate) fn short(log: &Path) -> Option<PathBuf> {
    log.ends_with(FULL).then(|| log.with_file_name(SHORT))
}

fn first_row(log: &Path) -> Option<[V; 3]> {
    if !is_file(log) {
        return None;
    }
    let mut line = Vec::new();
    let mut log = reader(File::open(log).ok()?, false, 0).ok()?;
    let (_, whole) = read_line(&mut *log, &mut line).ok()?;
    let row: V = serde_json::from_slice(&line).ok().filter(|_| whole)?;
    Some(["step_index", "type", "created_at"].map(|field| row[field].clone()))
}

pub(crate) fn arguments(args: &V) -> V {
    let inside = |(name, value): (&String, &V)| Some((name.clone(), decoded(value.as_str()?)?));
    let all = |args: &Map<String, V>| args.iter().map(inside).collect::<Option<_>>();
    let decoded = args.as_object().and_then(all).map(V::Object);
    decoded.unwrap_or_else(|| args.clone())
}

fn decoded(text: &str) -> Option<V> {
    if let Ok(value) = serde_json::from_str(text) {
        return Some(value);
    }
    let (start, _) = text.rsplit_once(CUT)?;
    if !start.starts_with(['"', '[', '{']) {
        return None;
    }
    // The cut can go through an escape, which has up to six characters.
    let rest = (0..6).find_map(|cut| {
        let start = start.get(..start.len().checked_sub(cut)?)?;
        serde_json::from_str(&format!("{start}\"")).ok()
    });
    // Only a text can be used without its end.
    Some(rest.unwrap_or_else(|| text.into()))
}
