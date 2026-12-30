//! File and workspace of the selected session. Neither depends on the time range.
//! A logged workspace is display text only. Never open it or look for a matching folder.
use crate::{
    activity::{
        adapters::{App, project, reader::reader},
        index::agy_workspace,
    },
    history::store::{
        files::PRESENT,
        read::{Selection, Snapshot},
    },
    infra::paths::Paths,
};
use anyhow::Result;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{BufRead, Read},
    path::Path,
};

pub(in crate::activity::reports) fn read(
    paths: &Paths,
    snapshot: &Snapshot,
    id: u32,
    project_id: u32,
) -> Result<Value> {
    let session = snapshot.session(id)?;
    let Some(last) = snapshot.last(id, [i64::MIN, i64::MAX], &Selection::default())? else {
        return Ok(Value::Null);
    };
    let Some(file) = snapshot.file(last.fact.file)? else {
        return Ok(Value::Null);
    };
    let path = &file.path;
    let app = session.app;
    if file.app != app || file.flags & PRESENT == 0 || !paths.readable(app, path) {
        return Ok(Value::Null);
    }
    let Some(size) = path
        .metadata()
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
    else {
        return Ok(Value::Null);
    };
    let name = snapshot.name(project_id)?;
    let thread = &session.thread;
    let workspace = workspace(path, app, thread, &name).or_else(|| {
        if app != App::Agy {
            return None;
        }
        let (workspace, _) = agy_workspace(path, paths.source(app, path)?, thread);
        matching(&json!(workspace), &name)
    });
    // A local ID distinguishes two folders with the same name across clients and sessions.
    let key = workspace.as_ref().map(|path| {
        let hash = blake3::hash(path.as_bytes()).to_hex();
        format!("prj-{}", &hash[..8])
    });
    Ok(json!({"fileBytes":size, "projectPath":workspace, "projectID":key}))
}

fn matching(value: &Value, name: &str) -> Option<String> {
    let text = value.as_str()?;
    // A Mac workspace in a log read on Windows is absolute in its original filesystem.
    let absolute = Path::new(text).is_absolute() || (cfg!(windows) && text.starts_with('/'));
    if !absolute || text.contains('\0') || (!name.is_empty() && project(value) != name) {
        return None;
    }
    Some(text.trim_end_matches(std::path::is_separator).to_owned()).filter(|s| !s.is_empty())
}

/// Only the opening metadata is needed. Bound the decompressed bytes even for a huge first line.
fn workspace(path: &Path, app: App, thread: &str, name: &str) -> Option<String> {
    let packed = path.extension().is_some_and(|ext| ext == "zst");
    let input = reader(File::open(path).ok()?, packed, 0).ok()?;
    let mut current = false;
    for line in input.take(1 << 20).split(b'\n').take(64) {
        let Ok(row) = serde_json::from_slice::<Value>(&line.ok()?) else {
            continue;
        };
        let value = match app {
            App::Codex => {
                let p = &row["payload"];
                if row["type"] == "session_meta" {
                    current = p["id"] == thread;
                }
                if !current || !(row["type"] == "session_meta" || row["type"] == "turn_context") {
                    continue;
                }
                &p["cwd"]
            }
            App::Claude if row["sessionId"] == thread.split('/').next()? => &row["cwd"],
            App::Claude => continue,
            App::Agy => &row["workspace"],
        };
        if let Some(path) = matching(value, name) {
            return Some(path);
        }
    }
    None
}
