//! Whether collection runs, and how far it got with the logs of each app.
//!
//! ```text
//! this computer    collector -> meta --------------------- sources -+-> one block for each computer
//! other computers  collector -> coverage -> their books -- others --'
//! ```
use super::{
    Snapshot, heartbeat,
    words::{Notice, Who},
};
use crate::{
    activity::{
        adapters::{APPS, App},
        index::{Count, Health},
        totals,
    },
    history::{Folder, follow, store::read::Reach},
    infra::{now, paths::Paths},
};
use anyhow::{Context, Result};
use serde_json::{Value, json};

/// `collector-status`. `active` is the answer of `service::collecting`. `with_sources` adds the counts
/// of each app, which show how many logs the first import has found and read, and what the last
/// comparison with the app's own totals found. That is null before the first one.
pub fn status(paths: &Paths, active: bool, with_sources: bool) -> Result<Value> {
    // A paused dashboard asks too, so the store is only opened when it has something to tell.
    let snapshot = (active || with_sources)
        .then(|| Snapshot::open(&paths.store()))
        .transpose()?;
    // Before the collector has created the store, there is neither a report nor a source.
    let snapshot = snapshot.filter(|snapshot| snapshot.generation != 0);
    let (time, current) = match &snapshot {
        Some(snapshot) if active => heartbeat(snapshot, active)?,
        _ => (0, true),
    };
    let mut result = json!({"active":active,"heartbeat":time,"needsRestart":active && !current});
    if with_sources {
        let rows = snapshot.as_ref().map(sources);
        let mut rows = rows.transpose()?.unwrap_or_default();
        let compared = totals::last(paths)?;
        for row in &mut rows {
            let app = APPS.into_iter().find(|app| row["app"] == app.label());
            let found = app.and_then(|app| compared.get(app.label()));
            row["compared"] = json!(found);
            if let Some((app, found)) = app.zip(found)
                && found.missing > 0
            {
                let notice = Notice::Uncounted {
                    app: app.title().into(),
                    sessions: found.missing,
                };
                row["compared"]["text"] = json!(notice.long(
                    Who {
                        name: "",
                        here: true
                    },
                    now()
                ));
            }
        }
        result["sources"] = json!(rows);
        Reach::new(paths, "")?.describe(&mut result);
        others(paths, "", &mut result)?;
    }
    Ok(result)
}

/// Returns `(latest_comparison_time, total_missing_sessions)` across all other computers.
pub fn compared_elsewhere(paths: &Paths) -> Result<(i64, i64)> {
    let mut result = json!({});
    Reach::new(paths, "")?.describe(&mut result);
    others(paths, "", &mut result)?;
    let rows = result["sources"].as_array().into_iter().flatten();
    let compared = rows.map(|row| &row["compared"]);
    Ok(compared.fold((0, 0), |(time, missing), row| {
        let number = |name: &str| row[name].as_i64().unwrap_or_default();
        (time.max(number("time")), missing + number("missing"))
    }))
}

/// The state of each app's logs here. The collector keeps the counts, so nothing is counted here.
pub(super) fn sources(snapshot: &Snapshot) -> Result<Vec<Value>> {
    let said = follow::own_db(snapshot.records())?;
    let read = |what: &str, app: App| snapshot.meta_text(&format!("{what}:{}", app.label()));
    APPS.into_iter()
        .map(|app| {
            let health = read("health", app)?.map(|text| serde_json::from_str(&text));
            let count = read("count", app)?.map(|text| serde_json::from_str(&text));
            Ok(row(
                app,
                &health.transpose()?.unwrap_or_default(),
                &count.transpose()?.unwrap_or_default(),
                said.get(app.label()).and_then(|said| said[0].as_i64()),
            ))
        })
        .collect()
}

/// `last` is when it had read everything last. The counts only have the first search with this result.
fn row(app: App, health: &Health, count: &Count, last: Option<i64>) -> Value {
    let status = match health.status.as_str() {
        "" => "Pending",
        status => status,
    };
    let mut row = json!(count);
    row["app"] = json!(app.label());
    row["status"] = json!(status);
    row["scanned"] = json!(
        health
            .scanned
            .map(|first| last.map_or(first, |last| last.max(first)))
    );
    row["failures"] = json!(health.failures);
    row
}

/// Adds `origin` to local `sources` rows and appends latest log rows for matching remote `computers` (`filter` follows `Reach::new`).
/// Remote computers supply raw counts only, not display text.
pub(super) fn others(paths: &Paths, filter: &str, result: &mut Value) -> Result<()> {
    let Some(computers) = result["computers"].as_array() else {
        return Ok(());
    };
    let history = Folder::new(&paths.state)?.snapshot()?;
    let history = history.context("Missing history")?;
    let mut own = result["sources"].as_array().cloned().unwrap_or_default();
    let mut rows = Vec::new();
    let mut here = false;
    for computer in computers {
        let is_here = computer["here"] == true;
        let id = computer["id"].as_str().context("Computer without a name")?;
        if !(filter.is_empty() || filter == id || filter == "here" && is_here) {
            continue;
        }
        let book = u128::from_str_radix(id, 16)?.to_be_bytes();
        let said = follow::said_db(&history.db, book)?;
        let origin = json!({"id":id,"name":computer["name"],"here":is_here});
        if is_here {
            here = true;
            for row in &mut own {
                let time = row["app"].as_str().and_then(|app| said.get(app));
                row["asOf"] = time.map_or(Value::Null, |said| said[0].clone());
                row["reader"] = json!(crate::history::READER);
                row["origin"] = origin.clone();
            }
            continue;
        }
        for app in APPS {
            // A computer that has not said anything yet has the same row as an app before its first
            // search.
            let (time, health, count) = match said.get(app.label()) {
                Some(said) => (
                    said[0].as_i64(),
                    serde_json::from_value(said[1].clone())?,
                    serde_json::from_value(said[2].clone())?,
                ),
                None => <(Option<i64>, Health, Count)>::default(),
            };
            let mut row = row(app, &health, &count, time);
            row["asOf"] = json!(time);
            row["reader"] = said
                .get(app.label())
                .map_or(Value::Null, |said| said[3].clone());
            row["compared"] = json!(said.get(&format!("comparison/{}", app.label())));
            row["origin"] = origin.clone();
            rows.push(row);
        }
    }
    if !here {
        own.clear();
    }
    own.append(&mut rows);
    result["sources"] = json!(own);
    Ok(())
}
