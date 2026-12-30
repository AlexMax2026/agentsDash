use super::*;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Statement {
    pub source: String,
    pub number: i64,
    pub format: u32,
    pub body: Vec<u8>,
}
impl Statement {
    fn time(&self) -> i64 {
        serde_json::from_slice::<serde_json::Value>(&self.body)
            .ok()
            .and_then(|v| v[0].as_i64().or_else(|| v["time"].as_i64()))
            .unwrap_or_default()
    }
    pub(super) fn version(&self) -> (i64, i64) {
        (self.number, self.time())
    }
}
pub(super) fn list(db: &Connection, id: i64, head: i64) -> Result<Vec<Statement>> {
    let mut query = db.prepare_cached(
        "SELECT source,number,format,body FROM coverage WHERE book=? AND number<=? ORDER BY source",
    )?;
    let mut rows = query.query(params![id, head])?;
    let mut out = vec![];
    while let Some(row) = rows.next()? {
        let mut s = Statement {
            source: row.get(0)?,
            number: row.get(1)?,
            format: row.get(2)?,
            body: row.get(3)?,
        };
        if let Some(app) = s.source.strip_prefix("comparison:") {
            s.source = format!("comparison/{app}");
        }
        if let Some(key) = s.source.strip_prefix("account:") {
            // The original check contains a local error string, sometimes a path.
            let Some((app, account)) = key.split_once(':') else {
                continue;
            };
            let (asked, issue): (i64, serde_json::Value) = serde_json::from_slice(&s.body)?;
            s.source = format!("limits/{app}/{account}");
            s.body = serde_json::to_vec(&(asked, !issue.is_null()))?;
        }
        out.push(s);
    }
    if id == 1 && buffered(db)? {
        let mut q = db.prepare_cached(
            "SELECT c.source,c.number,c.body FROM observed_coverage c JOIN book b
            ON b.id=1 AND b.uid=c.uid AND b.life=c.life WHERE c.number<=? ORDER BY c.source",
        )?;
        let mut scan = q.query([head])?;
        while let Some(r) = scan.next()? {
            let pending = Statement {
                source: r.get(0)?,
                number: r.get(1)?,
                format: 1,
                body: r.get(2)?,
            };
            match out.iter_mut().find(|v| v.source == pending.source) {
                Some(current) if current.version() < pending.version() => *current = pending,
                Some(_) => {}
                None => out.push(pending),
            }
        }
        out.sort_by(|a, b| a.source.cmp(&b.source));
    }
    Ok(out)
}
pub(crate) fn stated_db(db: &Connection) -> Result<i64> {
    let head = db.query_row("SELECT head FROM book WHERE id=1", [], |r| r.get(0))?;
    let times = list(db, 1, head)?.iter().map(Statement::time).max();
    Ok(times.unwrap_or_default())
}
/// A book ends at its own last statements (clients without logs emit none),
/// or at its last event if it never had a statement.
pub(super) fn end(db: &Connection, id: i64) -> Result<Option<i64>> {
    use crate::activity::adapters::APPS;
    let head: i64 = db.query_row("SELECT head FROM book WHERE id=?", [id], |r| r.get(0))?;
    let mut logs: Option<i64> = None;
    let mut asked: Option<i64> = None;
    for s in list(db, id, head)? {
        let time = s.time();
        if time <= 0 {
            continue;
        }
        if APPS.iter().any(|app| app.label() == s.source) {
            let body: serde_json::Value = serde_json::from_slice(&s.body)?;
            if body[2]["discovered"] != 0 {
                logs = Some(logs.map_or(time, |t| t.min(time)));
            }
        } else if s.source.starts_with("limits/") {
            asked = asked.max(Some(time));
        }
    }
    if logs.or(asked).is_some() {
        return Ok(logs.or(asked));
    }
    Ok(
        db.query_row("SELECT max(last) FROM part WHERE book=?", [id], |r| {
            r.get(0)
        })?,
    )
}
pub(crate) fn end_db(db: &Connection, uid: Id) -> Result<Option<i64>> {
    let id: Option<i64> = db
        .query_row(
            "SELECT id FROM book WHERE uid=? AND role<5 ORDER BY id LIMIT 1",
            [uid],
            |r| r.get(0),
        )
        .optional()?;
    id.map(|id| end(db, id)).transpose().map(Option::flatten)
}

/// What a computer last said about its logs, by client, and as `comparison/<client>` how these stood
/// against the client's own totals (numbers and codes only, never a path).
pub(crate) fn said_db(db: &Connection, uid: Id) -> Result<BTreeMap<String, serde_json::Value>> {
    let book: Option<(i64, i64)> = db
        .query_row(
            "SELECT id,head FROM book WHERE uid=? AND role<5 ORDER BY id LIMIT 1",
            [uid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match book {
        Some((id, head)) => said(db, id, head),
        None => Ok(BTreeMap::new()),
    }
}
pub(crate) fn own_db(db: &Connection) -> Result<BTreeMap<String, serde_json::Value>> {
    let head = db.query_row("SELECT head FROM book WHERE id=1", [], |r| r.get(0))?;
    said(db, 1, head)
}
fn said(db: &Connection, id: i64, head: i64) -> Result<BTreeMap<String, serde_json::Value>> {
    // A newer app can say it in a form that is unknown here. Then this computer is only silent.
    let said = list(db, id, head)?.into_iter().filter(|s| s.format == 1);
    said.map(|s| Ok((s.source, serde_json::from_slice(&s.body)?)))
        .collect()
}

pub(crate) fn compared_db(
    db: &Connection,
    results: &HashMap<String, crate::activity::totals::Compared>,
) -> Result<()> {
    for (app, result) in results {
        db.execute(
            "INSERT INTO coverage SELECT 1,'comparison:'||?,head,1,? FROM book WHERE id=1
             ON CONFLICT(book,source) DO UPDATE SET number=excluded.number,body=excluded.body
             WHERE coverage.body IS NOT excluded.body",
            params![app, serde_json::to_vec(result)?],
        )?;
    }
    Ok(())
}

pub(super) fn store(db: &Connection, id: i64, p: &Page) -> Result<()> {
    ensure!(p.last, "Incomplete history cannot advance coverage");
    let current = list(db, id, p.to)?;
    for s in &p.coverage {
        ensure!(
            s.number >= 0 && s.number <= p.to && !s.source.starts_with("account:"),
            "Invalid statement"
        );
        if current
            .iter()
            .any(|v| v.source == s.source && v.version() >= s.version())
        {
            continue;
        }
        db.prepare_cached("INSERT OR REPLACE INTO coverage VALUES(?,?,?,?,?)")?
            .execute(params![id, s.source, s.number, s.format, s.body])?;
    }
    Ok(())
}

fn buffered(db: &Connection) -> Result<bool> {
    Ok(db.prepare_cached("SELECT EXISTS(SELECT 1 FROM sqlite_temp_master WHERE type='table' AND name='observed_coverage')")?.query_row([],|r|r.get(0))?)
}

/// Called by the collector only when the changed-log queue has drained.
/// Pin both the timestamp and the sequence now, not at the next maintenance wakeup.
pub(crate) fn observed_db(db: &Connection, time: i64) -> Result<()> {
    use crate::{
        activity::{
            adapters::APPS,
            index::{Count, Health},
        },
        history::store::meta,
    };
    db.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS observed_coverage(
        source TEXT PRIMARY KEY, uid BLOB NOT NULL, life INTEGER NOT NULL,
        number INTEGER NOT NULL, time INTEGER NOT NULL, body BLOB NOT NULL
    ) STRICT, WITHOUT ROWID",
    )?;
    for app in APPS {
        let source = app.label();
        let Some(health) = meta::text(db, &format!("health:{source}"))? else {
            continue;
        };
        let health: Health = serde_json::from_str(&health)?;
        let Some(count) = meta::text(db, &format!("count:{source}"))? else {
            continue;
        };
        let count: Count = serde_json::from_str(&count)?;
        if count.discovered.saturating_sub(count.indexed) > health.failures {
            continue;
        }
        let body = serde_json::to_vec(&(time, health, count, crate::history::READER))?;
        db.prepare_cached("INSERT INTO observed_coverage SELECT ?1,uid,life,head,?2,?3 FROM book WHERE id=1
            ON CONFLICT(source) DO UPDATE SET uid=excluded.uid, life=excluded.life, number=excluded.number,
            time=excluded.time,body=excluded.body WHERE excluded.uid<>uid OR excluded.life<>life OR excluded.time>=time")?
            .execute(params![source,time,body])?;
    }
    Ok(())
}

pub(crate) fn flush_db(db: &Connection) -> Result<()> {
    if buffered(db)? {
        db.execute("INSERT INTO coverage SELECT 1,c.source,c.number,1,c.body FROM observed_coverage c
            JOIN book b ON b.id=1 AND c.uid=b.uid AND c.life=b.life AND c.number<=b.head WHERE true
            ON CONFLICT(book,source) DO UPDATE SET number=excluded.number,format=1,body=excluded.body
            WHERE coverage.number<=excluded.number AND coverage.body IS NOT excluded.body",[])?;
    }
    Ok(())
}
