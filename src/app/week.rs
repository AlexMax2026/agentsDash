//! Only the resident caches the week baseline for `live`. Refresh hourly and after price changes to
//! avoid a one-second measurement per query.
use crate::{
    activity::reports::{Prices, Usual, UsualScope},
    history::{Folder, write::queue::Queue},
    infra::{now, paths::Paths},
};
use anyhow::Result;
use rusqlite::OptionalExtension;
use serde::Deserialize;
use serde_json::{Value, json};

/// Raise this when `live-usual` measures in another way. Then an older answer no longer counts.
const RULE: i64 = 2;
const HOUR: i64 = 3_600_000;

#[derive(Deserialize)]
struct Week {
    rule: i64,
    time: i64,
    windows: Vec<i64>,
    /// The digest of the prices behind the dollars. None without dollars.
    prices: Option<String>,
    usual: Usual,
}

fn read(paths: &Paths) -> Option<Week> {
    let week: Week = serde_json::from_str(&stored(paths).ok()??).ok()?;
    (week.rule == RULE).then_some(week)
}
fn stored(paths: &Paths) -> Result<Option<String>> {
    let Some(history) = Folder::new(&paths.state)?.snapshot()? else {
        return Ok(None);
    };
    let found = history
        .db
        .query_row("SELECT data FROM usual WHERE book=1", [], |r| r.get(0));
    Ok(found.optional()?)
}

fn write(history: &Queue, time: i64, scope: &UsualScope, usual: &Value) -> Result<()> {
    let prices = scope.prices.as_ref().map(Prices::digest);
    let week =
        json!({"rule":RULE,"time":time,"windows":scope.windows,"prices":prices,"usual":usual});
    let data = week.to_string();
    history.wait(move |index| {
        let sql = "INSERT OR REPLACE INTO usual VALUES(1,?,?)";
        let db = &index.writer.db;
        db.execute(sql, rusqlite::params![time, data])?;
        Ok(())
    })
}

/// For a report with these prices. None before the first measurement. An old one counts until there
/// is a new one, but its dollars only at the same prices.
pub(super) fn usual(paths: &Paths, prices: Option<&Prices>) -> Option<Usual> {
    let mut week = read(paths)?;
    if week.prices.as_deref() != prices.map(Prices::digest) {
        week.usual.forget_dollars();
    }
    Some(week.usual)
}

/// Whether the answer to this question has to be measured again. A price can change at any time,
/// also during a measurement, so the answer tells which ones it has.
pub(super) fn is_old(paths: &Paths, scope: &UsualScope) -> bool {
    !read(paths).is_some_and(|week| {
        (0..HOUR).contains(&(now() - week.time))
            && week.windows == scope.windows
            && week.prices.as_deref() == scope.prices.as_ref().map(Prices::digest)
    })
}

pub(super) fn keep(history: &Queue, scope: &UsualScope, usual: &Value) -> Result<()> {
    write(history, now(), scope, usual)
}

/// Fall back to thresholds for steps without history if measurement fails.
pub(super) fn assume(paths: &Paths, history: &Queue) -> Result<()> {
    match read(paths) {
        Some(_) => Ok(()),
        None => write(history, 0, &UsualScope::default(), &json!({})),
    }
}
