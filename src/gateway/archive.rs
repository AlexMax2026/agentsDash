use super::config::load;
use crate::{
    activity::{
        adapters::{App, Event},
        index,
    },
    history::store::ids,
    infra::{
        http::LIMIT,
        now,
        paths::Paths,
        secrets::{seal, signature, unseal},
    },
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde_json::Value;
use std::time::Duration;

pub fn body(db: &Connection, paths: &Paths, flow: i64, side: &str, bytes: &[u8]) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO bodies VALUES(?,?,?)",
        params![flow, side, seal(paths, &format!("{flow}:{side}"), bytes)?],
    )?;
    Ok(())
}

/// The visible text of an event, by its key in the event store.
pub(super) fn local_body(db: &Connection, paths: &Paths, key: i64) -> Result<Vec<u8>> {
    let uid = ids::key_text(key.try_into()?);
    let data = db.query_row("SELECT data FROM local_bodies WHERE uid=?", [&uid], |r| {
        r.get(0)
    })?;
    unseal(paths, &uid, data)
}

// Only newly observed, visible transcript material belongs in the Dev vault.
// Unrelated raw rows can contain auth metadata or hidden provider state.
#[derive(Default)]
pub struct Archive {
    db: Option<Connection>,
    since: i64,
}

impl index::Archive for Archive {
    fn ready(&mut self, paths: &Paths) -> Result<bool> {
        let file = paths.state.join("gateway.sqlite3");
        if !file.is_file() {
            self.db = None;
            return Ok(false);
        }
        // After an error the next log opens the file again.
        let db = match self.db.take() {
            Some(db) => db,
            None => {
                let db = Connection::open(file)?;
                db.busy_timeout(Duration::from_secs(5))?;
                db
            }
        };
        self.since = db
            .prepare_cached("SELECT coalesce((SELECT dev_since FROM epochs WHERE id=1),0)")?
            .query_row([], |r| r.get(0))?;
        let ready = self.since > 0 || load(&db)?.enabled;
        self.db = Some(db);
        Ok(ready)
    }

    fn record(&self, paths: &Paths, app: App, event: &Event, row: &Value) -> Result<()> {
        if (self.since > 0 && event.time >= self.since)
            || (app == App::Agy && event.kind == "Usage")
        {
            let db = self.db.as_ref().context("The archive is not open")?;
            archive_event(db, paths, event, row)?;
        }
        Ok(())
    }
}

fn archive_event(db: &Connection, paths: &Paths, event: &Event, row: &Value) -> Result<()> {
    let uid = ids::key_text(ids::key(&event.key));
    if event.app == "agy"
        && event.kind == "Usage"
        && now() - event.time < 86400000
        && let Some(text) = row["content"].as_str().filter(|s| !s.is_empty())
    {
        db.execute(
            "INSERT OR REPLACE INTO hints VALUES(?,?,?)",
            params![uid, event.time, signature(paths, text)?],
        )?;
    }
    // The body of a tool result already holds its images.
    if event.kind == "Attachment" && !event.call.is_empty() {
        return Ok(());
    }
    if !matches!(
        event.kind.as_str(),
        "Prompt"
            | "Reply"
            | "Command"
            | "Tool result"
            | "File tool"
            | "Tool call"
            | "Image tool"
            | "Attachment"
            | "Response attachment"
            | "Execution"
            | "Output"
    ) {
        return Ok(());
    }
    let mut visible = serde_json::Map::new();
    for field in [
        "/payload/content",
        "/payload/arguments",
        "/payload/input",
        "/payload/output",
        "/payload/message",
        "/payload/item/content",
        "/payload/item/command",
        "/message/content",
        "/attachment/prompt",
        "/content",
        "/tool_calls",
    ] {
        if let Some(v) = row.pointer(field) {
            let mut v = v.clone();
            if let Some(a) = v.as_array_mut() {
                a.retain(|block| {
                    !matches!(
                        block["type"].as_str(),
                        Some("thinking" | "redacted_thinking" | "reasoning")
                    )
                });
            }
            visible.insert(field.to_string(), v);
        }
    }
    if !visible.is_empty() {
        let encoded = serde_json::to_vec(&visible)?;
        ensure!(encoded.len() <= LIMIT, "Event exceeds archive size");
        let data = seal(paths, &uid, &encoded)?;
        db.execute("INSERT OR IGNORE INTO local_bodies SELECT ?1,?2,?3 WHERE EXISTS(SELECT 1 FROM epochs WHERE dev_since>0 AND dev_since<=?2)",params![uid,event.time,data])?;
    }
    Ok(())
}
