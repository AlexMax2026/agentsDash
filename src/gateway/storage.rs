use super::config::Config;
use crate::infra::{SLOT, has_table, now, paths::Paths};
use anyhow::{Result, ensure};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use std::time::Duration;

/// The `flow_versions` row that stands for the database as a whole, not for a day. Its
/// stamp tells files apart and is renewed when captures are cleared.
pub(crate) const WHOLE_FILE: i64 = i64::MIN;

const APPLICATION: i64 = 0x61674733;
const FORMAT: i64 = 1;

/// For the resident process and the relay. It makes the file and brings an earlier one up to date.
pub fn open(paths: &Paths) -> Result<Connection> {
    let db = crate::history::Folder::new(&paths.state)?.gateway_writer()?;
    db.busy_timeout(Duration::from_secs(5))?;
    if version(&db)? == FORMAT {
        db.execute_batch("PRAGMA secure_delete=ON")?;
        capture_indexes(&db)?;
    } else {
        build(&db)?;
    }
    Ok(db)
}

/// For a command that only reads. Without the file it shows a gateway that was never used.
pub(super) fn reader(paths: &Paths) -> Result<Connection> {
    let folder = crate::history::Folder::new(&paths.state)?;
    let Some(db) = folder.gateway_reader()? else {
        let db = crate::history::memory()?;
        build(&db)?;
        return Ok(db);
    };
    ensure!(
        version(&db)? == FORMAT,
        "Open agentsDash once. It has to bring the network data up to date."
    );
    Ok(db)
}

fn version(db: &Connection) -> Result<i64> {
    let (app, v): (i64, i64) = db.query_row(
        "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    ensure!(
        app == APPLICATION || app == 0 && v == 0,
        "Unrecognized gateway file"
    );
    ensure!((0..=FORMAT).contains(&v), "Unsupported gateway version");
    Ok(v)
}

fn build(db: &Connection) -> Result<()> {
    ensure!(
        has_table(db, "flows")?
            || (has_table(db, "bodies")? && has_table(db, "local_bodies")?)
            || !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table')",
                [],
                |r| r.get::<_, bool>(0)
            )?,
        "Unrecognized gateway tables"
    );
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA secure_delete=ON;
    CREATE TABLE IF NOT EXISTS settings(id INTEGER PRIMARY KEY,data TEXT);
    CREATE TABLE IF NOT EXISTS relay(id INTEGER PRIMARY KEY, state TEXT, port INTEGER, updated INTEGER);
    CREATE TABLE IF NOT EXISTS flows(id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER, app TEXT, model TEXT DEFAULT '', returned TEXT DEFAULT '',session TEXT DEFAULT '',project TEXT DEFAULT '',run TEXT DEFAULT '',host TEXT,ip TEXT DEFAULT '',port INTEGER,endpoint TEXT, response TEXT DEFAULT '',status TEXT,code INTEGER DEFAULT 0, sent INTEGER DEFAULT 0,received INTEGER DEFAULT 0, upload INTEGER DEFAULT 0,download INTEGER DEFAULT 0,delivered INTEGER DEFAULT 0,elapsed INTEGER DEFAULT 0,dev INTEGER,detail TEXT DEFAULT '',link TEXT DEFAULT '',key INTEGER);
    CREATE INDEX IF NOT EXISTS flow_time ON flows(ts);
    CREATE INDEX IF NOT EXISTS flow_link ON flows(app,response);
    CREATE TABLE IF NOT EXISTS flow_sums(slot INTEGER NOT NULL, app TEXT NOT NULL, model TEXT NOT NULL, returned TEXT NOT NULL, count INTEGER NOT NULL, sent INTEGER NOT NULL, received INTEGER NOT NULL, PRIMARY KEY(slot, app, model, returned)) STRICT, WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS launches(run TEXT PRIMARY KEY,project TEXT,ts INTEGER);
    CREATE TABLE IF NOT EXISTS measurements(flow INTEGER PRIMARY KEY,input INTEGER,output INTEGER,total INTEGER,signature TEXT,due INTEGER);
    CREATE INDEX IF NOT EXISTS due_match ON measurements(due);
    CREATE TABLE IF NOT EXISTS hints(uid TEXT PRIMARY KEY,ts INTEGER,signature TEXT);
    CREATE TABLE IF NOT EXISTS bodies(flow INTEGER,side TEXT,data BLOB,PRIMARY KEY(flow,side));
    CREATE TABLE IF NOT EXISTS reviews(flow INTEGER,side TEXT,deadline INTEGER,rule INTEGER,answer TEXT DEFAULT '',PRIMARY KEY(flow,side));
    CREATE TABLE IF NOT EXISTS local_bodies(uid TEXT PRIMARY KEY,ts INTEGER,data BLOB);
    CREATE TABLE IF NOT EXISTS epochs(id INTEGER PRIMARY KEY,dev_since INTEGER);")?;
    capture_indexes(db)?;
    install_flow_versions(db)?;
    drop_row_numbers(db)?;
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    if tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 0 {
        tx.execute_batch(&format!("INSERT OR IGNORE INTO flow_versions VALUES({WHOLE_FILE},randomblob(16));
            CREATE TABLE IF NOT EXISTS traffic_floor(singleton INTEGER PRIMARY KEY CHECK(singleton=1),flow INTEGER NOT NULL) STRICT;
            INSERT OR IGNORE INTO traffic_floor VALUES(1,0);
            CREATE TABLE IF NOT EXISTS traffic_archive(epoch BLOB,slot INTEGER,app TEXT,model TEXT,returned TEXT,count INTEGER,sent INTEGER,received INTEGER,
                PRIMARY KEY(epoch,slot,app,model,returned)) STRICT, WITHOUT ROWID;
            INSERT OR IGNORE INTO traffic_archive SELECT stamp,slot,app,model,returned,count,sent,received
                FROM flow_versions CROSS JOIN flow_sums WHERE day={WHOLE_FILE};"))?;
        tx.pragma_update(None, "application_id", APPLICATION)?;
        tx.pragma_update(None, "user_version", FORMAT)?;
    }
    tx.commit()?;
    Ok(())
}

fn capture_indexes(db: &Connection) -> Result<()> {
    // Index damage is independent of the schema version. A status read of
    // a healthy gateway must never take a write lock.
    if db.query_row("SELECT count(*)=2 FROM sqlite_schema WHERE type='index' AND
        ((name='body_bytes' AND tbl_name='bodies') OR (name='local_body_bytes' AND tbl_name='local_bodies'))",[],|r|r.get::<_,bool>(0))?{
        return Ok(())
    }
    // Sum sealed lengths without scanning capture pages. The timestamp prefix
    // also lets periodic expiry skip local captures still inside retention.
    db.execute_batch(
        "BEGIN;
         CREATE INDEX IF NOT EXISTS body_bytes ON bodies(length(data));
         CREATE INDEX IF NOT EXISTS local_body_bytes ON local_bodies(ts,length(data));
         COMMIT;",
    )?;
    Ok(())
}

/// `flows.key` is the key of the linked event in the event store, NULL without a link. Files of
/// version 0.5 have `event` instead, a row number of an index that is gone, so its links go too.
/// Like `install_flow_versions`, this takes a write lock only the first time.
fn drop_row_numbers(db: &Connection) -> Result<()> {
    let has = |db: &Connection, column| db.column_exists(None, c"flows", column);
    if !has(db, c"event")? {
        return Ok(());
    }
    // Another process may do it while this one waits for the lock.
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    if has(&tx, c"event")? {
        tx.execute_batch(
            "DROP TRIGGER IF EXISTS remove_relink;
             DROP TRIGGER IF EXISTS finish_relink;
             DROP TABLE IF EXISTS relinks;
             ALTER TABLE flows DROP COLUMN event;",
        )?;
        if !has(&tx, c"key")? {
            tx.execute_batch("ALTER TABLE flows ADD COLUMN key INTEGER")?;
        }
    }
    tx.commit()?;
    Ok(())
}

// Install atomically on first use. Opening an initialized gateway for a status
// check must not acquire a write lock while another connection streams a reply.
fn install_flow_versions(db: &Connection) -> Result<()> {
    if has_table(db, "flow_versions")? {
        return Ok(());
    }
    let tx = db.unchecked_transaction()?;
    // Day keys are UTC. The reserved row identifies the database, including
    // existing captures made before this table was installed.
    tx.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS flow_versions(day INTEGER PRIMARY KEY, stamp BLOB NOT NULL);
         INSERT OR IGNORE INTO flow_versions VALUES({WHOLE_FILE},randomblob(16));
         CREATE TRIGGER IF NOT EXISTS flow_insert AFTER INSERT ON flows BEGIN
             INSERT OR REPLACE INTO flow_versions VALUES(NEW.ts/86400000,randomblob(16));
         END;
         CREATE TRIGGER IF NOT EXISTS flow_delete AFTER DELETE ON flows BEGIN
             INSERT OR REPLACE INTO flow_versions VALUES(OLD.ts/86400000,randomblob(16));
         END;
         CREATE TRIGGER IF NOT EXISTS flow_update AFTER UPDATE ON flows BEGIN
             INSERT OR REPLACE INTO flow_versions VALUES(NEW.ts/86400000,randomblob(16));
             INSERT OR REPLACE INTO flow_versions SELECT OLD.ts/86400000,randomblob(16)
                WHERE OLD.ts/86400000 != NEW.ts/86400000;
         END;"
    ))?;
    // The day table displays decisions, body availability and measured tokens.
    // A link retry changing only the next due time has no visible effect.
    for (table, fields) in [
        ("reviews", "answer,side"),
        ("bodies", "side"),
        ("measurements", "total"),
    ] {
        for (name, operation, row) in [
            ("insert", "INSERT".to_owned(), "NEW"),
            ("delete", "DELETE".to_owned(), "OLD"),
            ("update", format!("UPDATE OF {fields}"), "NEW"),
        ] {
            tx.execute_batch(&format!(
                "CREATE TRIGGER IF NOT EXISTS flow_{table}_{name} AFTER {operation} ON {table} BEGIN
                     INSERT OR REPLACE INTO flow_versions
                        SELECT ts/86400000,randomblob(16) FROM flows WHERE id={row}.flow;
                 END;"
            ))?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub(super) fn signal(db: &Connection, state: &str, port: u16) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO relay VALUES(1,?,?,?)",
        params![state, port, now()],
    )?;
    Ok(())
}

pub(crate) fn new_launch(paths: &Paths) -> Result<String> {
    let run = crate::infra::secrets::id()?;
    let dir = std::env::current_dir()?;
    let project = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
    open(paths)?.execute(
        "INSERT INTO launches VALUES(?,?,?)",
        params![run, project, now()],
    )?;
    Ok(run)
}

/// Adds requests of this epoch to the daily totals, which outlive them.
fn archive(db: &Connection, which: &str, cutoff: i64) -> Result<()> {
    db.execute(&format!("INSERT INTO traffic_archive
        SELECT (SELECT stamp FROM flow_versions WHERE day={WHOLE_FILE}),ts/{SLOT},coalesce(app,''),coalesce(model,''),coalesce(returned,''),
          count(*),coalesce(sum(sent),0),coalesce(sum(received),0)
        FROM flows WHERE id>(SELECT flow FROM traffic_floor) AND ({which}) GROUP BY 1,2,3,4,5
        ON CONFLICT DO UPDATE SET count=count+excluded.count,sent=sent+excluded.sent,received=received+excluded.received"),
        [cutoff])?;
    Ok(())
}

/// Closes the days of this epoch with every request so far, also with one that a review keeps open.
/// The next epoch only counts later ones, so no request counts in both.
fn begin_epoch(db: &Connection) -> Result<()> {
    archive(db, "ts<=?1", i64::MAX)?;
    db.execute(
        "UPDATE traffic_floor SET flow=max(flow,coalesce((SELECT max(id) FROM flows),0))",
        [],
    )?;
    // A day that only has sums fires no trigger, but the new stamp of the database tells of it too.
    db.execute(
        "UPDATE flow_versions SET stamp=randomblob(16) WHERE day=?",
        [WHOLE_FILE],
    )?;
    Ok(())
}

/// This file came from another machine, where the original may still count the same days. What it has
/// counted so far keeps its identity, so it is in both computers but counts once.
pub(crate) fn depart(paths: &Paths) -> Result<()> {
    if !crate::history::Folder::new(&paths.state)?
        .gateway()
        .is_file()
    {
        return Ok(());
    }
    let db = open(paths)?;
    let tx = Transaction::new_unchecked(&db, TransactionBehavior::Immediate)?;
    begin_epoch(&tx)?;
    Ok(tx.commit()?)
}

pub fn prune(db: &Connection, config: &Config, clear: bool) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    let cutoff = if clear {
        now() + 1
    } else {
        now() - i64::from(config.days) * 86_400_000
    };
    const EXPIRED: &str =
        "ts<?1 AND elapsed>0 AND id NOT IN (SELECT flow FROM reviews WHERE answer='')";
    if clear {
        begin_epoch(&tx)?;
        tx.execute("DELETE FROM flow_sums", [])?;
    } else {
        archive(&tx, EXPIRED, cutoff)?;
        tx.execute(
            &format!(
                "INSERT INTO flow_sums
                 SELECT ts/{SLOT},coalesce(app,''),coalesce(model,''),coalesce(returned,''),
                    count(*),coalesce(sum(sent),0),coalesce(sum(received),0)
                 FROM flows WHERE {EXPIRED} GROUP BY 1,2,3,4
                 ON CONFLICT DO UPDATE SET count=count+excluded.count,
                    sent=sent+excluded.sent,received=received+excluded.received"
            ),
            [cutoff],
        )?;
    }
    tx.execute(&format!("DELETE FROM flows WHERE {EXPIRED}"), [cutoff])?;
    tx.execute("DELETE FROM local_bodies WHERE ts<?", [cutoff])?;
    tx.execute("DELETE FROM launches WHERE ts<?", [cutoff])?;
    tx.execute(
        "DELETE FROM hints WHERE ts<?",
        [cutoff.max(now() - 86400000)],
    )?;
    tx.execute(
        "DELETE FROM measurements WHERE flow NOT IN (SELECT id FROM flows)",
        [],
    )?;
    tx.execute_batch(
        "DELETE FROM reviews WHERE flow NOT IN (SELECT id FROM flows);
      DELETE FROM bodies WHERE flow NOT IN (SELECT id FROM flows);",
    )?;
    let limit = i64::from(config.limit_mb) * 1024 * 1024;
    let used = stored_bytes(&tx)?;
    if used > limit {
        let mut remove = Vec::new();
        let mut left = used;
        {
            // Preserve the old scan order on timestamp ties. The expiry index
            // would otherwise evict smaller local captures first.
            let mut st = tx.prepare(
                "SELECT 'flow',CAST(id AS TEXT),ts,sum(length(data)),0 AS priority,id AS seq
                 FROM flows JOIN bodies ON id=flow WHERE elapsed>0 GROUP BY id
                 UNION ALL
                 SELECT 'event',uid,ts,length(data),1,rowid FROM local_bodies
                 ORDER BY ts,priority,seq",
            )?;
            let mut rows = st.query([])?;
            while left > limit
                && let Some(r) = rows.next()?
            {
                left -= r.get::<_, i64>(3)?;
                remove.push((r.get::<_, String>(0)?, r.get::<_, String>(1)?));
            }
        }
        for (kind, id) in remove {
            if kind == "flow" {
                tx.execute("DELETE FROM bodies WHERE flow=?", [id])?;
            } else {
                tx.execute("DELETE FROM local_bodies WHERE uid=?", [id])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}
pub fn stored_bytes(db: &Connection) -> Result<i64> {
    Ok(db.query_row("SELECT coalesce((SELECT sum(length(data)) FROM bodies),0)+coalesce((SELECT sum(length(data)) FROM local_bodies),0)",[],|r|r.get(0))?)
}
pub(super) fn recover(db: &Connection) -> Result<()> {
    db.execute_batch(
        "UPDATE reviews SET answer='Interrupted' WHERE answer='';
      UPDATE flows SET status='Interrupted',elapsed=1 WHERE elapsed=0;
      DELETE FROM bodies WHERE flow IN (SELECT id FROM flows WHERE dev=0);",
    )?;
    Ok(())
}
