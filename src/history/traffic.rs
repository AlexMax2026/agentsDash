//! Transfer aggregate counts only. A gateway epoch survives expiry and
//! remains distinct after a clear, even if an old review is still open.
//!
//! ```text
//! gateway.sqlite3 --- once a minute, while the app runs ---> history --+-> History, Network
//!                `--- what the history does not have yet --------------+
//! ```
use super::{
    Folder,
    facts::{self, Change, Kind, SOUND},
};
use crate::{
    gateway::storage::WHOLE_FILE,
    history::store::{
        DAY, SLOT,
        codec::{Reader, put},
        read::Reach,
    },
    infra::paths::Paths,
};
use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

type Buckets = BTreeMap<(i64, String, String, String), [i64; 3]>;
type Days = BTreeMap<Vec<u8>, Buckets>;

fn encode(rows: &Buckets) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    put(&mut data, rows.len().try_into()?);
    for ((slot, app, model, returned), totals) in rows {
        put(&mut data, (*slot).try_into()?);
        for text in [app, model, returned] {
            facts::field(&mut data, text.as_bytes());
        }
        for v in totals {
            put(&mut data, (*v).try_into()?);
        }
    }
    Ok(data)
}
fn merge(data: &[u8], rows: &mut Buckets) -> Result<()> {
    let mut r = Reader::new(data);
    for _ in 0..r.count(1 << 20) {
        let slot = i64::try_from(r.unsigned())?;
        let mut text =
            || -> Result<String> { Ok(std::str::from_utf8(facts::take(&mut r)?)?.to_owned()) };
        let totals = rows.entry((slot, text()?, text()?, text()?)).or_default();
        for v in totals {
            *v = (*v).max(i64::try_from(r.unsigned())?);
        }
    }
    facts::end(&r)
}
pub(crate) fn maximum(a: &[u8], b: &[u8]) -> Result<Vec<u8>> {
    let mut rows = Buckets::new();
    merge(a, &mut rows)?;
    merge(b, &mut rows)?;
    encode(&rows)
}
const PASSED: &str =
    "SELECT epoch,slot,app,model,returned,count,sent,received FROM traffic_archive UNION ALL
    SELECT (SELECT stamp FROM flow_versions WHERE day=?1),ts/?2,coalesce(app,''),coalesce(model,''),
        coalesce(returned,''),1,coalesce(sent,0),coalesce(received,0)
    FROM flows WHERE id>(SELECT flow FROM traffic_floor)";

/// The file of the gateway at one moment. None before it has counted anything.
fn source(folder: &Folder) -> Result<Option<Connection>> {
    let Some(source) = folder.gateway_snapshot()? else {
        return Ok(None);
    };
    let counts = crate::infra::has_table(&source, "traffic_archive")?;
    Ok(counts.then_some(source))
}

pub(crate) fn capture(folder: &Folder, db: &Connection) -> Result<()> {
    match source(folder)? {
        Some(source) => follow(&source, db),
        None => Ok(()),
    }
}

/// Changes with every request in the file of the gateway.
fn stamp(source: &Connection) -> Result<[u8; 32]> {
    let mut h = blake3::Hasher::new();
    let mut versions = source.prepare("SELECT day,stamp FROM flow_versions ORDER BY day")?;
    let mut rows = versions.query([])?;
    while let Some(r) = rows.next()? {
        h.update(&r.get::<_, i64>(0)?.to_le_bytes())
            .update(r.get_ref(1)?.as_blob()?);
    }
    Ok(*h.finalize().as_bytes())
}
fn followed(db: &Connection, stamp: [u8; 32]) -> Result<bool> {
    let sql = "SELECT EXISTS(SELECT 1 FROM source_state WHERE name='traffic' AND data=?)";
    Ok(db.query_row(sql, [stamp], |r| r.get(0))?)
}
fn days(
    source: &Connection,
    mut visit: impl FnMut(Vec<u8>, i64, Buckets) -> Result<()>,
) -> Result<()> {
    let mut q = source.prepare(&format!(
        "SELECT epoch,slot,app,model,returned,sum(count),sum(sent),sum(received) FROM ({PASSED})
         GROUP BY 1,2,3,4,5 ORDER BY 1,2,3,4,5"
    ))?;
    let mut rows = q.query([WHOLE_FILE, SLOT])?;
    let mut current = None;
    let mut buckets = Buckets::new();
    let mut save = |(epoch, day): ([u8; 16], i64), rows: Buckets| -> Result<()> {
        let mut key = epoch.to_vec();
        put(&mut key, day.try_into()?);
        visit(key, day, rows)
    };
    while let Some(r) = rows.next()? {
        let slot: i64 = r.get(1)?;
        let next = (r.get(0)?, slot / (DAY / SLOT));
        if let Some(done) = current.replace(next)
            && done != next
        {
            save(done, std::mem::take(&mut buckets))?;
        }
        buckets.insert(
            (slot, r.get(2)?, r.get(3)?, r.get(4)?),
            [r.get(5)?, r.get(6)?, r.get(7)?],
        );
    }
    current.map_or(Ok(()), |done| save(done, buckets))
}

fn follow(source: &Connection, db: &Connection) -> Result<()> {
    let stamp = stamp(source)?;
    if followed(db, stamp)? {
        return Ok(());
    }
    days(source, |key, day, mut rows| {
        if let Some(prior) = facts::own_body(db, Kind::Traffic, &key)? {
            merge(&prior, &mut rows)?;
        }
        let month = facts::Dating::Day.month(day)?;
        let change = Change::new(Kind::Traffic, key, month, encode(&rows)?);
        facts::put_record(db, &change).map(drop)
    })?;
    db.execute(
        "INSERT OR REPLACE INTO source_state VALUES('traffic',?)",
        [stamp],
    )?;
    Ok(())
}

#[derive(Default)]
struct Passed {
    days: Days,
    /// The identity of the file that the gateway of this computer has now.
    file: Option<[u8; 16]>,
}
impl Passed {
    fn read(paths: &Paths, computer: &str) -> Result<Self> {
        let folder = Folder::new(&paths.state)?;
        let snapshot = folder.snapshot()?;
        let db = snapshot.as_ref().map(|snapshot| &snapshot.db);
        let wanted = |id: i64, uid: [u8; 16]| {
            computer.is_empty()
                || computer == "here" && id == 1
                || format!("{:032x}", u128::from_be_bytes(uid)) == computer
        };
        let mut passed = Self::default();
        let mut own = [0; 16];
        if let Some(db) = db {
            passed.recorded(db, wanted)?;
            own = db.query_row("SELECT uid FROM book WHERE id=1", [], |r| r.get(0))?;
        }
        if wanted(1, own)
            && let Err(error) = passed.waiting(&folder, db)
        {
            eprintln!("Could not read the latest requests of the gateway: {error:#}");
        }
        Ok(passed)
    }
    fn recorded(&mut self, db: &Connection, wanted: impl Fn(i64, [u8; 16]) -> bool) -> Result<()> {
        let mut q = db.prepare(&format!(
            "SELECT b.id,b.uid,r.key,r.body FROM record r JOIN book b ON r.book=b.id
            WHERE b.role IN(1,2,4) AND r.kind=7 AND r.body IS NOT NULL AND r.format=1 AND {SOUND}"
        ))?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            if !wanted(id, row.get(1)?) {
                continue;
            }
            let body = row.get_ref(3)?.as_blob()?;
            if id != 1 && merge(body, &mut Buckets::new()).is_err() {
                // One of a newer version.
                continue;
            }
            merge(body, self.days.entry(row.get(2)?).or_default())?;
        }
        Ok(())
    }
    /// Adds what the writer would take over now. It does so once a minute, and only while the app
    /// runs. `db` is a history that was read before the file of the gateway.
    fn waiting(&mut self, folder: &Folder, db: Option<&Connection>) -> Result<()> {
        let Some(source) = source(folder)? else {
            return Ok(());
        };
        let sql = "SELECT stamp FROM flow_versions WHERE day=?";
        self.file = Some(source.query_row(sql, [WHOLE_FILE], |r| r.get(0))?);
        if let Some(db) = db
            && followed(db, stamp(&source)?)?
        {
            return Ok(());
        }
        days(&source, |key, _, rows| {
            merge(&encode(&rows)?, self.days.entry(key).or_default())
        })
    }
}

/// Reuse the existing calendar's slot boundaries and alias rules. The
/// projection has no original requests, host names, routes or linked IDs.
pub(crate) fn series(paths: &Paths, mut q: serde_json::Value) -> Result<serde_json::Value> {
    use serde_json::json;
    let previous = q.as_object_mut().and_then(|v| v.remove("revision"));
    let passed = Passed::read(paths, q["computer"].as_str().unwrap_or_default())?;
    let mut db = crate::history::memory()?;
    let tx = db.transaction()?;
    tx.execute_batch("CREATE TABLE flows(ts,sent,received,host,ip,session,model,returned,app,endpoint,project,run,response,status,key);
        CREATE TABLE flow_sums(slot,app,model,returned,count,sent,received);")?;
    for cells in passed.days.into_values() {
        for ((slot, app, requested, returned), [count, sent, received]) in cells {
            tx.prepare_cached("INSERT INTO flow_sums VALUES(?,?,?,?,?,?,?)")?
                .execute(params![
                    slot, app, requested, returned, count, sent, received
                ])?;
        }
    }
    let mut value = crate::gateway::admin::read_flows(&tx, &q, None, vec![])?;
    Reach::new(paths, "")?.describe(&mut value);
    if let Some(previous) = previous {
        // Another folder has another one, even with the same numbers.
        let revision = blake3::hash(&serde_json::to_vec(&(&q, passed.file, &value))?)
            .to_hex()
            .to_string();
        if previous == revision {
            return Ok(json!({"revision":revision,"unchanged":true}));
        }
        return Ok(json!({"revision":revision,"data":value}));
    }
    Ok(value)
}

pub(crate) fn bytes(
    paths: &Paths,
    start: i64,
    end: i64,
    model: &str,
    computer: &str,
) -> Result<i64> {
    let mut bytes = 0i64;
    for cells in Passed::read(paths, computer)?.days.into_values() {
        for ((slot, _, requested, returned), [_, sent, received]) in cells {
            if (start..end).contains(&slot.checked_mul(SLOT).context("Invalid traffic slot")?)
                && (model.is_empty() || model == requested || model == returned)
            {
                bytes = bytes
                    .checked_add(sent)
                    .and_then(|v| v.checked_add(received))
                    .context("Traffic overflow")?;
            }
        }
    }
    Ok(bytes)
}
