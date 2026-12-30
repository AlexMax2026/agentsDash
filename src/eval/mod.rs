//! Opt-in fixed probes. The evaluation ledger never inserts session or gateway events.
//!
//! The library is SQL over one ledger. It is made in memory from records, see `records`, and only the
//! resident process changes it.
mod client;
mod deck;
mod dubias;
mod equality;
pub(crate) mod history;
mod library;
pub(crate) mod records;
mod score;
mod transport;
mod worker;
use crate::{
    history::{Folder, personal, write::queue::Queue},
    infra::{SLOT, now, paths::Paths, secrets, slots_within},
};
use anyhow::{Context, Result, bail, ensure};
use deck::{Config, Probe, SCORER, VERSION};
use rusqlite::{Connection, OptionalExtension, params};
use score::{Baseline, Profile, Sample};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
pub(crate) use worker::{Worker, run};

type CheckDev = fn(&Paths) -> Result<bool>;

const DAY: i64 = 86_400_000;
// Quarter-hour usage of expired runs.
const USAGE_SUMS: &str = "CREATE TABLE usage_sums(
    slot INTEGER NOT NULL, model TEXT NOT NULL,
    requests INTEGER NOT NULL, tokens INTEGER NOT NULL, sent INTEGER NOT NULL,
    received INTEGER NOT NULL, usd REAL NOT NULL,
    missing INTEGER NOT NULL, unpriced INTEGER NOT NULL, wire_missing INTEGER NOT NULL,
    PRIMARY KEY(slot, model)) STRICT, WITHOUT ROWID";
// The sums of a set of samples, in the column order of usage_sums after its keys.
const TOTALS: &str = "count(*),coalesce(sum(tokens),0),coalesce(sum(sent),0),
    coalesce(sum(received),0),coalesce(sum(usd),0.0),count(*)-count(tokens),count(*)-count(usd),
    count(*) FILTER (WHERE sent IS NULL OR received IS NULL)";

fn write(db: &Connection) -> rusqlite::Result<rusqlite::Transaction<'_>> {
    rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)
}

fn create(db: &Connection) -> Result<()> {
    Ok(db.execute_batch(
        "CREATE TABLE previews(ticket TEXT PRIMARY KEY,digest TEXT,expiry INTEGER);
        CREATE TABLE jobs(id INTEGER PRIMARY KEY AUTOINCREMENT,cfg TEXT,key BLOB,state TEXT,
            due INTEGER DEFAULT 0,left_count INTEGER DEFAULT 0,parent INTEGER DEFAULT 0,
            reason TEXT,scorer TEXT);
        CREATE TABLE runs(id INTEGER PRIMARY KEY AUTOINCREMENT,job INTEGER DEFAULT 0,
            started INTEGER,finished INTEGER,cfg TEXT,scope TEXT,model TEXT,
            parent INTEGER DEFAULT 0,state TEXT,profile TEXT,pruned INTEGER DEFAULT 0);
        CREATE TABLE samples(run INTEGER REFERENCES runs(id) ON DELETE CASCADE,seq INTEGER,
            data TEXT DEFAULT '{}',ts INTEGER,tokens INTEGER,usd REAL,sent INTEGER,received INTEGER,
            PRIMARY KEY(run,seq));
        CREATE TABLE reports(id INTEGER PRIMARY KEY AUTOINCREMENT,
            run INTEGER REFERENCES runs(id) ON DELETE CASCADE,ts INTEGER,report TEXT);
        CREATE TABLE baselines(id INTEGER PRIMARY KEY AUTOINCREMENT,scope TEXT,model TEXT,
            source INTEGER,holdout INTEGER,created INTEGER,trusted INTEGER DEFAULT 0,
            threshold REAL,calibration REAL,profile TEXT);
        CREATE TABLE controls(run INTEGER PRIMARY KEY REFERENCES runs ON DELETE CASCADE,
            report INTEGER,expected TEXT);
        CREATE TABLE preferences(id INTEGER PRIMARY KEY,days INTEGER DEFAULT 365,
            last INTEGER DEFAULT 0);
        CREATE INDEX history ON runs(scope,model,started);
        CREATE INDEX by_job ON runs(job,finished);
        CREATE INDEX report_summary ON reports(run,id,
            json_extract(report,'$.status'),json_extract(report,'$.route'),
            json_extract(report,'$.distance'),json_extract(report,'$.baseline'),
            json_extract(report,'$.referenceVersion'));
        CREATE INDEX baseline_group ON baselines(scope,model,id);
        INSERT INTO preferences(id) VALUES(1);",
    )?)
}

/// The library for changes. Only the resident process has a writer that runs.
pub(crate) struct Library<'a> {
    paths: &'a Paths,
    writer: &'a Queue,
    /// When unsaved records first accumulated since the last history settle.
    behind: Option<Instant>,
}
impl<'a> Library<'a> {
    pub fn new(paths: &'a Paths, writer: &'a Queue) -> Self {
        Self {
            paths,
            writer,
            behind: None,
        }
    }

    /// What `edit` changed is on disk when this returns. An error of `edit` changes nothing.
    fn change<T>(
        &mut self,
        want: records::Want,
        edit: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        let _choices = personal::hold();
        let ledger = records::load(self.paths, want)?;
        let value = edit(&ledger)?;
        if records::save(&ledger, &mut personal::change(self.paths)?)? {
            self.behind.get_or_insert_with(Instant::now);
        }
        Ok(value)
    }

    /// Gives the history the records that it does not have yet. An open round changes with every
    /// question, so it gets that one at most every `UPDATE`.
    fn tell(&mut self, open: bool) {
        const UPDATE: Duration = Duration::from_secs(30);
        let Some(since) = self.behind else {
            return;
        };
        if open && since.elapsed() < UPDATE {
            return;
        }
        let paths = self.paths.clone();
        let told = self.writer.wait(move |index| {
            let folder = Folder::new(&paths.state)?;
            records::settle(&folder, &index.writer.db)
        });
        match told {
            Ok(()) => {
                self.behind = None;
                self.writer.changed.notify_one();
            }
            // They are saved here and win over the history. The writer also looks for them itself.
            Err(error) => eprintln!("The history gets the evaluation later: {error}"),
        }
    }
}
fn encode(v: &impl Serialize) -> Result<String> {
    Ok(serde_json::to_string(v)?)
}
fn config(v: &Value, live: Option<&Paths>) -> Result<Config> {
    let mut c: Config =
        serde_json::from_value(v.clone()).context("Check the evaluation fields.")?;
    if let Some((client, paths)) = c.signed_in().zip(live) {
        let version = client::Installed::find(client, paths)?.version;
        client.fill(&mut c, version);
    }
    if c.tier != "Deep" {
        c.repeats = 25
    }
    if c.tier == "Quick" || c.is_public() {
        c.image = false
    }
    c.validate(live.is_none())?;
    Ok(c)
}
fn get_id(v: &Value) -> Result<i64> {
    v["id"].as_i64().context("Select a record.")
}
fn samples(db: &Connection, id: i64) -> Result<Vec<Sample>> {
    let mut stmt = db.prepare("SELECT data FROM samples WHERE run=? ORDER BY seq")?;
    stmt.query_map([id], |r| r.get::<_, String>(0))?
        .map(|s| Ok(serde_json::from_str(&s?)?))
        .collect()
}
fn contiguous(db: &Connection, id: i64) -> Result<bool> {
    Ok(db.query_row(
        "SELECT count(*)=0 OR (min(seq)=0 AND max(seq)=count(*)-1 AND count(DISTINCT seq)=count(*))
        FROM samples WHERE run=?",
        [id],
        |r| r.get(0),
    )?)
}
fn put(db: &Connection, id: i64, n: usize, c: &Config, s: &Sample) -> Result<()> {
    let split = s.input.zip(s.output);
    // Only a direct connection counts its own wire bytes.
    let wire = s.state != "Interrupted" && c.signed_in().is_none();
    db.prepare_cached("INSERT OR REPLACE INTO samples(run,seq,data,ts,tokens,usd,sent,received) VALUES(?,?,?,?,?,?,?,?)")?
        .execute(params![
            id,
            i64::try_from(n)?,
            encode(s)?,
            s.at,
            s.total.or_else(|| split.map(|(i, o)| i + o)).map(i64::try_from).transpose()?,
            split.and_then(|(i, o)| c.cost(i, o)),
            wire.then_some(i64::try_from(s.sent)?),
            wire.then_some(i64::try_from(s.received)?)
        ])?;
    Ok(())
}
fn prune(db: &Connection, cut: i64) -> Result<()> {
    const EXPIRED: &str = "finished IS NOT NULL AND finished<?1";
    // History keeps the usage of runs that expire. Imported samples (job 0) never
    // count, and a sample without a time belongs to no day.
    records::retire(db, EXPIRED, cut)?;
    db.execute(&format!("DELETE FROM runs WHERE {EXPIRED}"), [cut])?;
    db.execute("DELETE FROM jobs WHERE state IN ('Complete','Cancelled','Stopped','Interrupted') AND NOT EXISTS(SELECT 1 FROM runs WHERE job=jobs.id) AND due<?",[cut])?;
    db.execute("DELETE FROM baselines WHERE created<?", [cut])?;
    Ok(())
}
fn cutoff(db: &Connection) -> Result<i64> {
    let days: i64 = db.query_row("SELECT days FROM preferences WHERE id=1", [], |r| r.get(0))?;
    ensure!((1..=3650).contains(&days), "Invalid retention period.");
    Ok(now() - days * DAY)
}

fn maintain(library: &mut Library) -> Result<()> {
    let due = |db: &Connection| -> Result<bool> {
        let last = "SELECT last FROM preferences WHERE id=1";
        let last: i64 = db.query_row(last, [], |r| r.get(0))?;
        Ok(now().saturating_sub(last) >= DAY)
    };
    if !library.change(records::Want::Open, due)? {
        return Ok(());
    }
    library.change(records::Want::All, |db| {
        let tx = write(db)?;
        prune(&tx, cutoff(&tx)?)?;
        tx.execute("DELETE FROM previews WHERE expiry<?", [now()])?;
        tx.execute("UPDATE preferences SET last=? WHERE id=1", [now()])?;
        Ok(tx.commit()?)
    })
}

pub(crate) fn changes(op: &str) -> bool {
    matches!(
        op,
        "preview" | "baseline" | "label" | "import" | "rescore" | "clean"
    )
}

/// The part of a change that needs no library. A command does it, because the detector is large and
/// the resident process would keep its memory.
pub(crate) fn prepare(op: &str, q: Value) -> Result<Value> {
    if op == "import" {
        return Ok(serde_json::to_value(library::prepare(&q)?)?);
    }
    Ok(q)
}

/// A change after `prepare`. The resident process passes its writer.
pub(crate) fn edit(paths: &Paths, writer: &Queue, op: &str, q: &Value) -> Result<Value> {
    let elsewhere = |field: &str| q[field].as_i64().is_some_and(|id| id < 0);
    ensure!(
        q["sharedId"].is_null() && !elsewhere("id") && !elsewhere("holdout"),
        "Another computer ran this evaluation. Change it there."
    );
    // This looks for a client on the disk, so it comes before the library is held.
    let preview = (op == "preview")
        .then(|| config(&q["config"], Some(paths)))
        .transpose()?;
    let mut library = Library::new(paths, writer);
    let answer = library.change(records::Want::All, |db| {
        let tx = write(db)?;
        let answer = match op {
            "preview" => self::preview(&tx, preview.context("Check the evaluation fields.")?)?,
            "baseline" => library::baseline(&tx, q)?,
            "label" => library::label(&tx, q)?,
            "import" => library::import(&tx, serde_json::from_value(q.clone())?)?,
            "rescore" => rescore(&tx, get_id(q)?)?,
            "clean" => clean(&tx, q)?,
            _ => bail!("Unknown evaluation action."),
        };
        tx.commit()?;
        Ok(answer)
    })?;
    library.tell(false);
    Ok(answer)
}

fn preview(db: &Connection, c: Config) -> Result<Value> {
    let mut result = c.preview();
    if c.is_public() {
        result["dubiasIncludesModel"] = json!(dubias::public_id(&c.model).is_some());
    }
    let ticket = secrets::id()?;
    db.execute(
        "INSERT INTO previews(ticket,digest,expiry) VALUES(?,?,?)",
        params![ticket, result["confirmation"].as_str(), now() + 600000],
    )?;
    result["ticket"] = json!(ticket);
    result["probes"] = json!(c.deck().iter().map(|p| &p.id).collect::<Vec<_>>());
    Ok(result)
}

fn rescore(db: &Connection, id: i64) -> Result<Value> {
    let (raw, pruned): (String, bool) = db.query_row(
        "SELECT cfg,pruned FROM runs WHERE id=? AND finished IS NOT NULL",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    ensure!(!pruned, "Samples were cleared. This report is read-only.");
    let cfg: Config = serde_json::from_str(&raw)?;
    ensure!(
        !cfg.is_public(),
        "The public ranking is frozen. Review a new test instead."
    );
    let profile = score::profile(&cfg, &samples(db, id)?);
    let report = library::report(db, id, &cfg, &profile, None)?;
    Ok(json!({"report":report}))
}

fn clean(db: &Connection, q: &Value) -> Result<Value> {
    ensure!(q["confirm"] == true, "Confirm the cleanup.");
    match q["mode"].as_str() {
        Some("samples") => {
            let id = get_id(q)?;
            ensure!(
                db.execute(
                    "UPDATE runs SET pruned=1 WHERE id=? AND finished IS NOT NULL",
                    [id]
                )? == 1,
                "Select a finished run."
            );
            db.execute("UPDATE samples SET data='{}' WHERE run=?", [id])?;
        }
        Some("retention") => {
            let days = q["days"]
                .as_i64()
                .filter(|d| (1..=3650).contains(d))
                .context("Choose 1–3650 days.")?;
            db.execute("UPDATE preferences SET days=?,last=?", params![days, now()])?;
            prune(db, now() - days * DAY)?;
        }
        Some("all") => {
            let busy: bool = db.query_row(records::BUSY, [], |r| r.get(0))?;
            ensure!(!busy, "Cancel active schedules first.");
            db.execute_batch("DELETE FROM previews;DELETE FROM baselines;DELETE FROM controls;DELETE FROM samples;DELETE FROM reports;DELETE FROM runs;DELETE FROM jobs;DELETE FROM spent;")?;
        }
        _ => bail!("Unknown cleanup action."),
    }
    Ok(json!({"ok":true}))
}

/// A question that only reads. The worker of the resident process removes what has expired.
pub(crate) fn answer(paths: &Paths, op: &str, q: &Value) -> Result<Value> {
    match op {
        "deck" => {
            let c = config(&q["config"], None)?;
            let probes = c.deck();
            let template = probes
                .iter()
                .map(|p| json!({"probe":p.id,"answer":"","input":null,"output":null}))
                .collect::<Vec<_>>();
            Ok(
                json!({"deck":c.version(),"config":c,"probes":probes,"started":null,"samples":template,
                "imagePngBase64":c.image.then_some(transport::TILE)}),
            )
        }
        "clients" => Ok(client::list(paths, q)),
        "jobs" => {
            let db = records::load(paths, records::Want::Jobs)?;
            Ok(json!({"jobs":library::jobs(&db)?}))
        }
        "list" => history::list(paths, q),
        "report" | "export" if q["sharedId"].is_string() => {
            history::shared(paths, q, op == "export")
        }
        "report" | "export" => {
            let db = records::load(paths, records::Want::All)?;
            library::detail(&db, q, op == "export")
        }
        _ => bail!("Unknown evaluation action."),
    }
}
/// Change the schedule. Only the process that runs it may do this.
pub(crate) fn schedule(
    paths: &Paths,
    writer: &Queue,
    op: &str,
    q: &Value,
    check_dev: CheckDev,
) -> Result<Value> {
    let mut library = Library::new(paths, writer);
    match op {
        "start" => worker::submit(&mut library, q, check_dev),
        _ => {
            let id = get_id(q)?;
            library.change(records::Want::Open, |db| worker::change(db, op, id))
        }
    }
}

/// This folder came from another machine, which may still run the same jobs. They go on when the user
/// says so, or both would pay for them.
pub(crate) fn halt(paths: &Paths, writer: &Queue) -> Result<()> {
    if personal::left_behind(paths)? {
        return Ok(());
    }
    Library::new(paths, writer).change(records::Want::Open, |db| {
        db.execute("UPDATE jobs SET state='Paused' WHERE state='Active'", [])?;
        Ok(())
    })
}

/// Rank one finished public round. See worker::score.
pub(crate) fn score(paths: &Paths, run: i64) -> Result<Value> {
    let db = records::load(paths, records::Want::Open)?;
    let raw: String = db.query_row("SELECT cfg FROM runs WHERE id=?", [run], |r| r.get(0))?;
    let c: Config = serde_json::from_str(&raw)?;
    let records = samples(&db, run)?;
    Ok(json!(dubias::evaluate(&c, &records, Some((paths, run)))))
}
