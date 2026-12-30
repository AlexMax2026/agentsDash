//! agy transcripts name neither the workspace nor the parent of a conversation. Both apps
//! keep them in a summary database beside the `brain` folder, and the CLI also logs the
//! workspace in its history. A new conversation can reach its transcript first. The thinking tokens
//! of a response are in the database of the conversation.
mod proto;
mod thinking;

pub(super) use thinking::settle;
pub(in crate::activity) use thinking::{Request, answered, step_of};

use crate::activity::adapters::{Cursor, project};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::Duration,
};
use url::Url;

/// Fill in what the cursor of an approved transcript, `relative` to its `brain` folder, lacks.
pub(super) fn describe(transcript: &Path, relative: &Path, cursor: &mut Cursor) {
    let (workspace, parent) = workspace(transcript, relative, &cursor.thread);
    cursor.project = project(&json!(workspace));
    if !parent.is_empty() {
        cursor.parent = parent;
    }
}

/// The selected session also needs the full workspace, which the index does not keep.
pub(in crate::activity) fn workspace(
    transcript: &Path,
    relative: &Path,
    thread: &str,
) -> (String, String) {
    let Some(data) = data(transcript, relative) else {
        return Default::default();
    };
    let summaries = data.join("conversation_summaries.db");
    let (workspaces, parent) = plain(&summaries)
        .then(|| query(&summaries, |db| summary(db, thread)))
        .flatten()
        .unwrap_or_default();
    if let Ok(list) = serde_json::from_str::<Vec<String>>(&workspaces)
        && let Some(uri) = list.first()
        && let Ok(url) = Url::parse(uri)
        && url.scheme() == "file"
    {
        if let Ok(path) = url.to_file_path() {
            return (path.to_string_lossy().into_owned(), parent);
        }
        // An imported Unix file URL has no drive letter. Keep its original display path.
        #[cfg(windows)]
        if url.host_str().is_none() && url.path().starts_with('/') {
            let path = percent_encoding::percent_decode_str(url.path()).decode_utf8_lossy();
            return (path.into_owned(), parent);
        }
    }
    let history = data.join("history.jsonl");
    if plain(&history)
        && let Ok(file) = File::open(history)
    {
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if let Ok(item) = serde_json::from_str::<Value>(&line)
                && item["conversationId"] == thread
                && item["type"] != "slash_command"
                && let Some(path) = item["workspace"].as_str()
            {
                return (path.to_owned(), parent);
            }
        }
    }
    (String::new(), parent)
}

/// The folder of the client that `brain` is in.
fn data<'a>(transcript: &'a Path, relative: &Path) -> Option<&'a Path> {
    transcript
        .ancestors()
        .nth(relative.components().count() + 1)
}

/// The folders above an approved transcript hold no symbolic link, so only the file can be one.
fn plain(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

// Older clients have no raw_summary column. Read optional fields by name.
const SUMMARY: &str = "SELECT * FROM conversation_summaries WHERE conversation_id=?";

fn summary(db: &Connection, conversation: &str) -> rusqlite::Result<(String, String)> {
    db.prepare(SUMMARY)?.query_row([conversation], |row| {
        let workspaces = row
            .get::<_, Option<String>>("workspace_uris")?
            .unwrap_or_default();
        Ok((workspaces, parent(row, conversation)))
    })
}

fn parent(row: &Row<'_>, conversation: &str) -> String {
    let explicit = row
        .get_ref("parent_conversation_id")
        .ok()
        .and_then(|v| v.as_str().ok());
    let delegated = || {
        use proto::Fields;
        // Workflow tasks leave the parent column empty. The delegation names the
        // caller in 17.12.1.1. Field 17.6 alone also occurs on main conversations.
        let raw = row.get_ref("raw_summary").ok()?.as_blob().ok()?;
        let meta = Fields(raw).message(17)?;
        let task = Fields(meta).message(12)?;
        let reference = Fields(task).message(1)?;
        let caller = Fields(reference).message(1)?;
        (caller == Fields(meta).message(6)?).then_some(std::str::from_utf8(caller).ok()?)
    };
    explicit
        .filter(|id| !id.is_empty())
        .or_else(delegated)
        .filter(|id| *id != conversation && id.len() <= 256 && !id.chars().any(char::is_control))
        .unwrap_or_default()
        .to_owned()
}

/// A summary can arrive after the last transcript event. Look up only sessions
/// still missing a parent, using one read-only connection per client.
pub(super) fn parents<'a>(
    root: &Path,
    threads: impl Iterator<Item = (&'a str, u32)>,
) -> Vec<(u32, String)> {
    let path = root.with_file_name("conversation_summaries.db");
    if !plain(&path) {
        return Vec::new();
    }
    query(&path, |db| {
        let mut select = db.prepare(SUMMARY)?;
        let mut links = Vec::new();
        for (thread, id) in threads {
            if let Some(parent) = select
                .query_row([thread], |r| Ok(parent(r, thread)))
                .optional()?
                && !parent.is_empty()
            {
                links.push((id, parent));
            }
        }
        Ok(links)
    })
    .unwrap_or_default()
}

fn database(log: &Path, relative: &Path) -> Option<PathBuf> {
    let folder = data(log, relative)?.join("conversations");
    let conversation = relative.iter().next()?.to_str()?;
    let database = folder.join(format!("{conversation}.db"));
    (!folder.is_symlink() && plain(&database)).then_some(database)
}

/// A failed request can leave no transcript row. Only a completed error (type 17,
/// status 3) immediately after the indexed tail can end this turn. Rewinds reuse
/// step numbers, so the error must also be at least as recent as the last row.
pub(in crate::activity) fn failure(
    log: &Path,
    relative: &Path,
    step: u64,
    since: i64,
) -> Option<(i64, Option<u16>)> {
    use proto::Fields;
    let next = i64::try_from(step.checked_add(1)?).ok()?;
    query(&database(log, relative)?, |db| {
        db.query_row(
            "SELECT metadata, CASE WHEN length(step_payload)<=65536 THEN step_payload END
             FROM steps WHERE idx=?1 AND step_type=17 AND status=3 AND length(metadata)<=65536
             AND NOT EXISTS (SELECT 1 FROM steps WHERE idx>?1)",
            [next],
            |row| {
                let metadata = row.get_ref(0)?.as_blob()?;
                let payload = row.get_ref(1)?.as_blob().ok();
                let time = error_time(metadata).filter(|time| *time >= since);
                // Provider diagnostics can include headers and private text. Read only
                // the numeric HTTP status from the error details (24.3.7).
                let code = payload.and_then(|data| {
                    let error = Fields(data).message(24)?;
                    let details = Fields(error).message(3)?;
                    let code = Fields(details).integer(7)?;
                    (400..600).contains(&code).then_some(code as u16)
                });
                Ok(time.map(|time| (time, code)))
            },
        )
    })?
}

fn error_time(metadata: &[u8]) -> Option<i64> {
    use proto::Fields;
    let timestamp = Fields(metadata).message(1)?;
    let seconds = i64::try_from(Fields(timestamp).integer(1)?).ok()?;
    let nanos = Fields(timestamp).integer(2).unwrap_or(0);
    if nanos >= 1_000_000_000 {
        return None;
    }
    Some(chrono::DateTime::from_timestamp(seconds, nanos as u32)?.timestamp_millis())
}

/// What a database of a client answers. None when it is missing, locked or says something else.
pub(in crate::activity) fn query<T>(
    path: &Path,
    ask: impl FnOnce(&Connection) -> rusqlite::Result<T>,
) -> Option<T> {
    let mut uri = Url::from_file_path(path).ok()?;
    // Also a connection that only reads makes the sidecar files that a WAL database lacks. They are
    // absent only while the app is closed, when nothing else can change the database.
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    let closed = !Path::new(&log).exists();
    uri.set_query(Some(if closed { "immutable=1" } else { "mode=ro" }));
    let db = Connection::open_with_flags(
        uri.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .ok()?;
    db.busy_timeout(Duration::from_millis(50)).ok()?;
    ask(&db).ok()
}
