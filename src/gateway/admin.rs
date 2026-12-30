//! Private control plane. Only the local helper can change rules and decisions.
//! Provider traffic never shares an HTTP endpoint with the control plane.
use super::{
    archive,
    config::{ROUTES, load, save},
    storage::{WHOLE_FILE, open, prune, reader, stored_bytes},
};
use crate::infra::{
    SLOT, now,
    paths::Paths,
    secrets::{route, unseal},
    slots_within,
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// What the gateway asks the activity store. Events have a key that stays and an ID that changes
/// when they move, so the gateway keeps keys, and its replies have IDs.
pub(crate) struct Activity {
    pub active: fn(&Paths) -> Result<bool>,
    pub event_key: fn(&Paths, i64) -> Result<Option<i64>>,
    /// The present IDs of linked events, without those that are gone.
    pub event_ids: fn(&Paths, &[Link]) -> Result<EventIds>,
    pub index_bytes: fn(&Paths) -> u64,
}

/// IDs by key.
pub(crate) type EventIds = BTreeMap<i64, i64>;

pub(crate) struct Link {
    pub key: i64,
    pub start: i64,
    pub elapsed: i64,
}

const NO_KEY: i64 = -1;

const PENDING: &str = "answer='' AND deadline>?";

pub(super) fn reviewing(db: &Connection) -> Result<bool> {
    let sql = format!("SELECT EXISTS(SELECT 1 FROM reviews WHERE {PENDING})");
    Ok(db.query_row(&sql, [now()], |r| r.get(0))?)
}

pub(crate) fn state(db: &Connection, active: bool) -> Result<Value> {
    let c = load(db)?;
    let (status, port, updated) = db
        .query_row("SELECT state,port,updated FROM relay WHERE id=1", [], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, u16>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .optional()?
        .unwrap_or_default();
    let recent = now() - updated < 10000;
    let mut stmt=db.prepare(&format!("SELECT flow,side,deadline,rule,app,model,session,host FROM reviews JOIN flows ON id=flow WHERE {PENDING} ORDER BY deadline"))?;
    let pending=stmt.query_map([now()],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"side":r.get::<_,String>(1)?,"deadline":r.get::<_,i64>(2)?,"rule":r.get::<_,i64>(3)?,"app":r.get::<_,String>(4)?,"model":r.get::<_,String>(5)?,"session":r.get::<_,String>(6)?,"host":r.get::<_,String>(7)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let state = if !c.enabled {
        "Off"
    } else if !active {
        "Collector stopped"
    } else if recent && status == "Listening" && port == c.port {
        "Listening"
    } else if recent && status == "Port unavailable" {
        "Port unavailable"
    } else {
        "Starting"
    };
    Ok(json!({"config":c,"state":state,"pending":pending}))
}

/// Whether captures are kept in full, for the evaluations.
pub(crate) fn dev(paths: &Paths) -> Result<bool> {
    Ok(load(&reader(paths)?)?.dev)
}

/// Changes with every new, finished or removed flow.
pub(crate) fn traffic(paths: &Paths) -> Result<String> {
    let mut hash = blake3::Hasher::new();
    hash_versions(&reader(paths)?, &mut hash, 0, i64::MAX)?;
    Ok(hash.finalize().to_hex().to_string())
}

/// Adds what changes with every new, changed or removed flow of a time range, see the triggers in
/// `storage`.
fn hash_versions(db: &Connection, hash: &mut blake3::Hasher, start: i64, end: i64) -> Result<()> {
    let mut stmt = db.prepare_cached(&format!(
        "SELECT day,stamp FROM flow_versions
         WHERE day={WHOLE_FILE} OR day BETWEEN ?1/86400000 AND ?2/86400000 ORDER BY day"
    ))?;
    let mut rows = stmt.query([start, end.saturating_sub(1)])?;
    while let Some(row) = rows.next()? {
        hash.update(&row.get::<_, i64>(0)?.to_le_bytes());
        hash.update(row.get_ref(1)?.as_blob()?);
    }
    Ok(())
}

// Adds what only a local reader asks for: the private client URLs and storage sizes.
fn snapshot(paths: &Paths, db: &Connection, activity: &Activity) -> Result<Value> {
    let mut result = state(db, (activity.active)(paths)?)?;
    let base = if result["state"] == "Listening" {
        Some(format!(
            "http://127.0.0.1:{}/{}",
            result["config"]["port"],
            route(paths)?
        ))
    } else {
        None
    };
    result["urls"] = json!(ROUTES.map(|client| {
        base.as_ref()
            .map(|base| format!("{base}/{client}"))
            .unwrap_or_default()
    }));
    result["stored"] = json!(stored_bytes(db)?);
    result["indexBytes"] = json!((activity.index_bytes)(paths));
    Ok(result)
}

// Opt-in clients keep a complete series or page. Read the version and rows
// from one WAL snapshot, so a concurrent update cannot mask a stale response.
fn list(paths: &Paths, db: &Connection, mut q: Value, activity: &Activity) -> Result<Value> {
    let key = match q["event"].as_i64().unwrap_or(0) {
        0 => None,
        id => Some((activity.event_key)(paths, id)?.unwrap_or(NO_KEY)),
    };
    let tx = db.unchecked_transaction()?;
    let previous = q.as_object_mut().and_then(|v| v.remove("revision"));
    let records = match q.get("edges") {
        Some(_) => Vec::new(),
        None => read_page(paths, &tx, &q, key, activity)?,
    };
    let Some(previous) = previous else {
        return read_flows(&tx, &q, key, records);
    };
    let start = q["start"].as_i64().unwrap_or(0);
    let end = q["end"].as_i64().unwrap_or(i64::MAX);
    let mut hash = blake3::Hasher::new();
    hash.update(&serde_json::to_vec(&q)?);
    if q.get("edges").is_some() && q["cumulative"] != true {
        // A cached History series with range-relative bars needs fresh calendar weeks.
        hash.update(b"calendar-weeks-v1");
    }
    hash_versions(&tx, &mut hash, start, end)?;
    // The store can give an event another ID while no flow changes.
    let events: Vec<&Value> = records.iter().map(|flow| &flow["event"]).collect();
    hash.update(&serde_json::to_vec(&(key, events))?);
    let revision = hash.finalize().to_hex().to_string();
    if previous == revision {
        return Ok(json!({"revision":revision,"unchanged":true}));
    }
    Ok(json!({"revision":revision,"data":read_flows(&tx, &q, key, records)?}))
}

const APP_MODEL: &str = "(?3='' OR app=?3) AND (?4='' OR model=?4 OR returned=?4)";

fn matching(q: &Value, key: Option<i64>) -> (String, [rusqlite::types::Value; 8]) {
    let sql = format!(" FROM flows WHERE ts>=?1 AND ts<?2 AND {APP_MODEL}
       AND (?5='' OR session=?5) AND (?6='' OR instr(lower(host||' '||ip||' '||endpoint||' '||session||' '||model||' '||returned||' '||project||' '||run||' '||response||' '||status),lower(?6))>0)
       AND (?7 IS NULL OR key=?7) AND (?8='' OR project=?8)");
    let arg = |k: &str| q[k].as_str().unwrap_or("").to_owned().into();
    let args = [
        q["start"].as_i64().unwrap_or(0).into(),
        q["end"].as_i64().unwrap_or(i64::MAX).into(),
        arg("app"),
        arg("model"),
        arg("session"),
        arg("search"),
        key.into(),
        arg("project"),
    ];
    (sql, args)
}

/// Adds up all flows of a query. With `edges` it also returns a series, else the `records`.
pub(crate) fn read_flows(
    tx: &Connection,
    q: &Value,
    key: Option<i64>,
    records: Vec<Value>,
) -> Result<Value> {
    let (sql, args) = &matching(q, key);
    let args = || params_from_iter(args);
    let arg = |k: &str| q[k].as_str().unwrap_or("");
    let mut total=tx.query_row(&format!("SELECT count(*),coalesce(sum(sent),0),coalesce(sum(received),0),count(distinct host),count(distinct nullif(ip,'')),count(nullif(session,'')){sql}"),args(),|r|Ok(json!({"count":r.get::<_,i64>(0)?,"sent":r.get::<_,i64>(1)?,"received":r.get::<_,i64>(2)?,"hosts":r.get::<_,i64>(3)?,"ips":r.get::<_,i64>(4)?,"linked":r.get::<_,i64>(5)?})))?;
    if let Some(bounds) = q.get("edges") {
        let edges: Vec<i64> = serde_json::from_value(bounds.clone())?;
        ensure!(
            crate::infra::valid_time_edges(&edges)
                && q["start"] == edges[0]
                && q["end"] == edges[edges.len() - 1],
            "Invalid local intervals"
        );
        let mut values = vec![0i64; edges.len() - 1];
        let mut counts = vec![0i64; edges.len() - 1];
        let mut apps = vec![BTreeMap::<String, i64>::new(); values.len()];
        let mut models = apps.clone();
        // Assign each exchange to one model, even when the provider resolves an alias.
        const NAME: &str = "coalesce(nullif(returned,''),model,'')";
        let mut series = format!("SELECT ts,sent+received,app,{NAME},1,0,0{sql}");
        // Sums of expired records have no session, address or project to filter on.
        if ["session", "search", "project"]
            .iter()
            .all(|k| arg(k).is_empty())
            && key.is_none()
        {
            series += &format!(
                " UNION ALL SELECT slot*{SLOT},sent+received,app,{NAME},count,sent,received
                 FROM flow_sums WHERE {} AND {APP_MODEL}",
                slots_within()
            );
        }
        let (mut sent, mut received) = (0, 0);
        let mut st = tx.prepare(&series)?;
        let mut rows = st.query(args())?;
        while let Some(r) = rows.next()? {
            let t: i64 = r.get(0)?;
            let n = edges.partition_point(|e| *e <= t) - 1;
            let bytes = r.get::<_, i64>(1)?;
            values[n] += bytes;
            *apps[n].entry(r.get(2)?).or_default() += bytes;
            *models[n].entry(r.get(3)?).or_default() += bytes;
            counts[n] += r.get::<_, i64>(4)?;
            sent += r.get::<_, i64>(5)?;
            received += r.get::<_, i64>(6)?;
        }
        total["count"] = json!(counts.iter().sum::<i64>());
        for (key, expired) in [("sent", sent), ("received", received)] {
            total[key] = json!(total[key].as_i64().unwrap_or_default() + expired);
        }
        if q["cumulative"] == true {
            for i in 1..values.len() {
                values[i] += values[i - 1];
                counts[i] += counts[i - 1];
            }
        }
        total["values"] = json!(values);
        total["counts"] = json!(counts);
        total["apps"] = json!(apps);
        total["models"] = json!(models);
        return Ok(total);
    }
    total["records"] = json!(records);
    Ok(total)
}

fn read_page(
    paths: &Paths,
    tx: &Connection,
    q: &Value,
    key: Option<i64>,
    activity: &Activity,
) -> Result<Vec<Value>> {
    let (sql, args) = matching(q, key);
    let offset = q["offset"].as_u64().unwrap_or(0);
    // The inner query picks the page, so that only its rows are read and sorted whole.
    let mut stmt=tx.prepare(&format!("SELECT id,ts,app,model,returned,session,project,run,host,ip,port,endpoint,response,status,code,sent,received,upload,download,delivered,elapsed,detail,link,key,exists(SELECT 1 FROM bodies WHERE flow=flows.id AND side='Up'),exists(SELECT 1 FROM bodies WHERE flow=flows.id AND side='Down'),(SELECT group_concat(side||' '||answer,', ' ORDER BY rowid) FROM reviews WHERE flow=flows.id),(SELECT total FROM measurements WHERE flow=flows.id) FROM flows WHERE id IN (SELECT id{sql} ORDER BY id DESC LIMIT 60 OFFSET {offset}) ORDER BY id DESC"))?;
    let mut rows = stmt.query(params_from_iter(args))?;
    let mut records = Vec::new();
    while let Some(row) = rows.next()? {
        let mut v = json!({});
        for (i, k) in [
            "id",
            "ts",
            "app",
            "model",
            "returned",
            "session",
            "project",
            "run",
            "host",
            "ip",
            "port",
            "endpoint",
            "response",
            "status",
            "code",
            "sent",
            "received",
            "upload",
            "download",
            "delivered",
            "elapsed",
            "detail",
            "link",
            "event",
            "hasUp",
            "hasDown",
            "decisions",
            "providerTokens",
        ]
        .iter()
        .enumerate()
        {
            v[k] = match row.get_ref(i)? {
                rusqlite::types::ValueRef::Null if *k == "providerTokens" => Value::Null,
                rusqlite::types::ValueRef::Integer(n) => json!(n),
                rusqlite::types::ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                _ => json!(""),
            }
        }
        records.push(v)
    }
    // So far `event` is the key, or empty.
    let links: Vec<Link> = records
        .iter()
        .filter_map(|flow| {
            Some(Link {
                key: flow["event"].as_i64()?,
                start: flow["ts"].as_i64()?,
                elapsed: flow["elapsed"].as_i64()?,
            })
        })
        .collect();
    let mut events = EventIds::new();
    if !links.is_empty() {
        match (activity.event_ids)(paths, &links) {
            Ok(found) => events = found,
            // The list works without links while the activity store cannot be read.
            Err(error) => eprintln!("Cannot look up linked events: {error:#}"),
        }
    }
    for flow in &mut records {
        let event = flow["event"].as_i64().and_then(|key| events.get(&key));
        // 0 for no event, or one that is gone.
        flow["event"] = json!(event.copied().unwrap_or(0));
    }
    Ok(records)
}

pub(crate) fn command(paths: &Paths, op: &str, q: Value, activity: Activity) -> Result<Value> {
    // The rest only reads, also while no app runs. The gateway itself links flows to their events.
    let db = match op {
        "configure" | "clear" | "decide" => open(paths)?,
        _ => reader(paths)?,
    };
    let id = q["id"].as_i64().unwrap_or_default();
    let side = q["side"].as_str().unwrap_or("");
    match op {
        "status" => (),
        "configure" => {
            save(&db, q)?;
        }
        "flows" => {
            return list(paths, &db, q, &activity);
        }
        "clear" => {
            prune(&db, &load(&db)?, true)?;
            db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);VACUUM;")?;
        }
        "decide" => {
            let answer = if q["allow"].as_bool().context("Decision required")? {
                "Allowed"
            } else {
                "Denied"
            };
            ensure!(db.execute("UPDATE reviews SET answer=? WHERE flow=? AND side=? AND deadline>? AND answer=''",params![answer,id,side,now()])?==1,"Already decided or expired");
        }
        "body" => {
            let raw = if side == "Event" {
                let key = (activity.event_key)(paths, id)?.context("The event has moved")?;
                archive::local_body(&db, paths, key)?
            } else {
                let data = db.query_row(
                    "SELECT data FROM bodies WHERE flow=? AND side=?",
                    params![id, side],
                    |r| r.get(0),
                )?;
                unseal(paths, &format!("{id}:{side}"), data)?
            };
            let offset = q["offset"]
                .as_u64()
                .unwrap_or_default()
                .min(raw.len() as u64) as usize;
            let val = String::from_utf8_lossy(&raw);
            let start = val.floor_char_boundary(offset.min(val.len()));
            let end = val.floor_char_boundary((start + 65536).min(val.len()));
            return Ok(json!({"text":&val[start..end],"next":end,"size":val.len()}));
        }
        _ => bail!("Unknown control operation"),
    }
    snapshot(paths, &db, &activity)
}
