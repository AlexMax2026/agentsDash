use super::{records::Want, *};
use crate::infra::signal::Signal;
use std::process::Command;

fn label(id: i64, c: &Config) -> Result<String> {
    Ok(format!(
        "evaluation:{id}:{}",
        blake3::hash(encode(c)?.as_bytes()).to_hex()
    ))
}
pub(super) fn submit(library: &mut Library, q: &Value, check_dev: CheckDev) -> Result<Value> {
    let paths = library.paths;
    let cfg = config(&q["config"], Some(paths))?;
    ensure!(
        !cfg.details || check_dev(paths)?,
        "Enable Dev capture first or disable sample details."
    );
    let preview = cfg.preview();
    ensure!(
        preview["fits"] == true,
        "The deck exceeds a budget. Increase the limits or choose a smaller tier."
    );
    let key = q["key"].as_str().unwrap_or("");
    ensure!(
        key.len() <= 4096 && key.bytes().all(|b| b.is_ascii_graphic()),
        "Invalid key."
    );
    ensure!(
        cfg.origin.starts_with("https://") || key.is_empty(),
        "Only HTTPS can carry an API key."
    );
    ensure!(
        cfg.signed_in().is_some() || cfg.origin.starts_with("http://127.0.0.1") || !key.is_empty(),
        "Enter a key for this HTTPS origin."
    );
    ensure!(
        q["confirm"] == true && (cfg.input_price.is_some() || q["unknownPrice"] == true),
        "Confirm the run and any unknown pricing."
    );
    // A retest needs the run before it.
    library.change(Want::All, |db| {
        let tx = write(db)?;
        ensure!(
            tx.execute(
                "DELETE FROM previews WHERE ticket=? AND digest=? AND expiry>=?",
                params![
                    q["ticket"].as_str(),
                    preview["confirmation"].as_str(),
                    now()
                ]
            )? == 1,
            "Preview expired, changed or already used. Review the budget again."
        );
        let parent = q["parent"].as_i64().unwrap_or(0);
        if parent > 0 {
            ensure!(tx.query_row("SELECT EXISTS(SELECT 1 FROM runs WHERE id=? AND scope=? AND model=? AND finished IS NOT NULL)",params![parent,cfg.group(),cfg.model],|r|r.get::<_,bool>(0))?,"Retest settings changed. Preview a new run instead.");
        }
        tx.execute(
            "INSERT INTO jobs(cfg,state,due,left_count,parent,scorer) VALUES(?,'Active',?,?,?,?)",
            params![encode(&cfg)?, now(), cfg.rounds, parent, cfg.scorer()],
        )?;
        let id = tx.last_insert_rowid();
        let secret = secrets::seal(paths, &label(id, &cfg)?, key.as_bytes())?;
        tx.execute("UPDATE jobs SET key=? WHERE id=?", params![secret, id])?;
        tx.commit()?;
        Ok(json!({"id":id}))
    })
}
pub(super) fn change(db: &Connection, op: &str, id: i64) -> Result<Value> {
    let sql = match op {
        "pause" => "UPDATE jobs SET state='Paused' WHERE id=? AND state='Active'",
        "resume" => "UPDATE jobs SET state='Active' WHERE id=? AND state='Paused'",
        "cancel" => {
            "UPDATE jobs SET state='Cancelling',key=NULL WHERE id=? AND state IN ('Paused','Active')"
        }
        _ => bail!("Unknown evaluation action."),
    };
    ensure!(
        db.execute(sql, [id])? == 1,
        "Job state changed. Refresh the library."
    );
    Ok(json!({"ok":true}))
}

pub(crate) struct Worker<'a> {
    pub paths: &'a Paths,
    pub history: &'a Queue,
    pub check_dev: CheckDev,
    pub signal: &'a Signal,
    pub working: &'a dyn Fn(bool),
}

// The detector is large. Load it in a process that returns the memory when it exits.
fn score(worker: &Worker, run: i64) -> Result<Option<dubias::Ranking>> {
    let mut cmd = Command::new(&worker.paths.helper);
    cmd.args(["eval-score", &run.to_string()])
        .env_clear()
        .env("AGENTSDASH_HOME", &worker.paths.home)
        .env("AGENTSDASH_STATE", &worker.paths.state);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        // Without TMP the isolated scorer tries to unpack public assets in the Windows directory.
        cmd.env("TMP", std::env::temp_dir())
            .creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output()?;
    ensure!(out.status.success(), "The public scorer stopped.");
    Ok(serde_json::from_slice(&out.stdout)?)
}
fn finish(
    worker: &Worker,
    library: &mut Library,
    job: i64,
    run: i64,
    c: &Config,
    state: &str,
) -> Result<()> {
    // Only this worker changes the round. Keep detector loading outside the writer lock.
    let records = if run > 0 {
        library.change(Want::Open, |db| samples(db, run))?
    } else {
        Vec::new()
    };
    let public = if state == "Complete" && dubias::scorable(c, &records) {
        // A local scorer failure must still finalize the paid round.
        score(worker, run).ok().flatten()
    } else {
        None
    };
    // The round and its job end together, or a restart would run the round again.
    library.change(Want::All, |db| {
        let tx = write(db)?;
        let (left, phase): (i64, String) =
            tx.query_row("SELECT left_count,state FROM jobs WHERE id=?", [job], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        let mut state = if phase == "Cancelling" {
            "Cancelled"
        } else {
            state
        };
        if run > 0 {
            let mut profile = score::profile(c, &records);
            if c.is_public() {
                tx.execute(
                    "UPDATE samples SET data=json_remove(data,'$.pending') WHERE run=?",
                    [run],
                )?;
                profile.usable =
                    state == "Complete" && public.as_ref().is_some_and(|r| r.reason.is_none());
                if state == "Complete" && !profile.usable && profile.valid > 0 {
                    state = if profile.valid == 3 && public.is_none() {
                        "Public scorer unavailable"
                    } else {
                        "Insufficient evidence"
                    };
                }
            }
            if state == "Complete" && profile.valid == 0 {
                state = "No valid samples";
            }
            tx.execute(
                "UPDATE runs SET state=?,finished=?,profile=? WHERE id=?",
                params![state, now(), encode(&profile)?, run],
            )?;
            library::report(&tx, run, c, &profile, public)?;
        }
        if state == "Complete" && left > 1 {
            tx.execute(
                "UPDATE jobs SET left_count=left_count-1,due=?,parent=? WHERE id=?",
                params![now() + i64::from(c.interval) * 60000, run, job],
            )?;
        } else {
            tx.execute(
                "UPDATE jobs SET key=NULL,state=?,reason=?,left_count=0 WHERE id=?",
                params![
                    if matches!(state, "Complete" | "Cancelled" | "Interrupted") {
                        state
                    } else {
                        "Stopped"
                    },
                    state,
                    job
                ],
            )?;
        }
        Ok(tx.commit()?)
    })?;
    library.tell(false);
    Ok(())
}

struct Job {
    id: i64,
    c: Config,
    label: String,
    phase: String,
    run: i64,
    key: Option<Vec<u8>>,
    parent: i64,
    scorer: Option<String>,
}
fn next(db: &Connection) -> Result<Option<Job>> {
    let mut stmt = db.prepare_cached(
        "SELECT j.id,j.cfg,j.state,coalesce(r.id,0),j.key,j.parent,j.scorer,r.cfg FROM jobs j
      LEFT JOIN runs r ON r.job=j.id AND r.finished IS NULL
      WHERE j.state='Cancelling' OR (j.state='Active' AND j.due<=?)
      ORDER BY j.state='Cancelling' DESC,j.due,j.id LIMIT 1",
    )?;
    let mut rows = stmt.query([now()])?;
    let Some(r) = rows.next()? else {
        return Ok(None);
    };
    let id = r.get(0)?;
    let submitted: Config = serde_json::from_str(&r.get::<_, String>(1)?)?;
    let label = label(id, &submitted)?;
    // An open round keeps the client version it started with.
    let c = match r.get::<_, Option<String>>(7)? {
        Some(raw) => serde_json::from_str(&raw)?,
        None => submitted,
    };
    Ok(Some(Job {
        id,
        c,
        label,
        phase: r.get(2)?,
        run: r.get(3)?,
        key: r.get(4)?,
        parent: r.get(5)?,
        scorer: r.get(6)?,
    }))
}
fn request_failed(s: &Sample) -> bool {
    !(200..300).contains(&s.code)
        || matches!(s.state.as_str(), "Timeout" | "Invalid response" | "Empty")
}
fn stop_reason<'a>(
    c: &Config,
    s: &'a Sample,
    failures: usize,
    tokens: u64,
    cost: f64,
) -> Option<&'a str> {
    // A client already failed for a reason that the next call would meet again.
    let blocked = c.signed_in().is_some() && (request_failed(s) || s.state == "Isolation failed");
    if matches!(s.code, 401 | 402 | 403 | 404 | 429) || s.state == "Invalid usage" || blocked {
        Some(&s.state)
    } else if failures >= 3 {
        Some("Repeated failures")
    } else if tokens > c.tokens || c.usd.is_some_and(|cap| cost > cap) {
        Some("Budget reached")
    } else {
        None
    }
}
fn execute(worker: &Worker, library: &mut Library, job: Job) -> Result<()> {
    let paths = worker.paths;
    let Job {
        id,
        mut c,
        label,
        phase,
        mut run,
        key,
        parent,
        scorer,
    } = job;
    if phase == "Cancelling" {
        return finish(worker, library, id, run, &c, "Cancelled");
    }
    if scorer.as_deref() != Some(c.scorer()) || c.validate(false).is_err() {
        return finish(worker, library, id, run, &c, "Configuration changed");
    }
    let secret = secrets::unseal(paths, &label, key.unwrap_or_default());
    let Ok(key) = secret.and_then(|s| Ok(String::from_utf8(s)?)) else {
        return finish(worker, library, id, run, &c, "Credential unavailable");
    };
    let installed = match c.signed_in() {
        Some(client) => {
            let Ok(found) = client::Installed::find(client, paths) else {
                return finish(worker, library, id, run, &c, "Client not found");
            };
            if run == 0 {
                c.client.clone_from(&found.version);
            } else if c.client != found.version {
                return finish(worker, library, id, run, &c, "Configuration changed");
            }
            Some(found)
        }
        None => None,
    };
    if run == 0 {
        // The run before it can be of any job.
        run = library.change(Want::All, |db| {
            db.execute("INSERT INTO runs(job,started,cfg,scope,model,parent,state) VALUES(?,?,?,?,?,?,'Running')",
                params![id,now(),encode(&c)?,c.group(),c.model,parent])?;
            Ok(db.last_insert_rowid())
        })?;
        library.tell(false);
    }
    let network = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let deck = c.deck();
    let (previous, whole) = library.change(Want::Open, |db| {
        Ok((samples(db, run)?, contiguous(db, run)?))
    })?;
    if !whole
        || previous.len() > deck.len()
        || previous
            .iter()
            .zip(&deck)
            .any(|(s, p)| s.probe != p.id || s.state.is_empty())
    {
        return finish(worker, library, id, run, &c, "Interrupted");
    }
    let (mut tokens, mut cost) = (0, 0.);
    for (p, s) in deck.iter().zip(&previous) {
        // A process exit between reservation and commit cannot safely replay a paid call.
        if s.state == "Interrupted" {
            return finish(worker, library, id, run, &c, "Interrupted");
        }
        let (t, usd) = s.charge(&c, p);
        tokens += t;
        cost += usd.unwrap_or(0.);
    }
    let mut failures = previous
        .iter()
        .rev()
        .take_while(|s| request_failed(s))
        .count();
    if let Some(reason) = previous
        .last()
        .and_then(|s| stop_reason(&c, s, failures, tokens, cost))
    {
        return finish(worker, library, id, run, &c, reason);
    }
    for (n, p) in deck.iter().enumerate().skip(previous.len()) {
        // Stop between paid requests. The job stays active and resumes from here.
        if worker.signal.stopped() {
            return Ok(());
        }
        let (input, output) = c.reserve(p);
        let affordable = n < c.requests as usize
            && tokens + input + output <= c.tokens
            && !c
                .usd
                .is_some_and(|cap| cost + c.cost(input, output).unwrap_or_default() > cap);
        // On disk before the request is sent, so that no restart sends it again.
        let active = library.change(Want::Open, |db| {
            let tx = write(db)?;
            let active: bool = tx
                .prepare_cached("SELECT state='Active' FROM jobs WHERE id=?")?
                .query_row([id], |r| r.get(0))?;
            if active && affordable {
                let reservation = Sample {
                    at: now(),
                    probe: p.id.clone(),
                    state: "Interrupted".into(),
                    ..Default::default()
                };
                put(&tx, run, n, &c, &reservation)?;
            }
            tx.commit()?;
            Ok(active)
        })?;
        if !active {
            return Ok(());
        }
        if !affordable {
            return finish(worker, library, id, run, &c, "Budget reached");
        }
        let mut s = match &installed {
            Some(client) => client.ask(&c, p),
            None => network.block_on(transport::ask(&c, p, &key)),
        };
        if c.details && !matches!((worker.check_dev)(paths), Ok(true)) {
            s.detail = None;
        }
        if c.is_public() {
            dubias::protect(paths, run, &mut s);
        }
        library.change(Want::Open, |db| put(db, run, n, &c, &s))?;
        library.tell(true);
        let (t, usd) = s.charge(&c, p);
        tokens += t;
        cost += usd.unwrap_or_default();
        failures = if request_failed(&s) { failures + 1 } else { 0 };
        if let Some(reason) = stop_reason(&c, &s, failures, tokens, cost) {
            return finish(worker, library, id, run, &c, reason);
        }
    }
    finish(worker, library, id, run, &c, "Complete")
}

// Condition variables ignore time spent asleep. Recheck the clock often enough to
// start a due round soon after the Mac wakes.
const RECHECK: Duration = Duration::from_secs(30);
const IDLE: Duration = Duration::from_secs(3600);

fn pause(db: &Connection) -> Result<Duration> {
    let due: Option<i64> =
        db.query_row("SELECT min(due) FROM jobs WHERE state='Active'", [], |r| {
            r.get(0)
        })?;
    Ok(due.map_or(IDLE, |due| {
        RECHECK.min(Duration::from_millis(
            due.saturating_sub(now()).max(0) as u64
        ))
    }))
}

fn step(worker: &Worker, library: &mut Library) -> Result<()> {
    maintain(library)?;
    library.tell(false);
    let (job, rest) = library.change(Want::Open, |db| Ok((next(db)?, pause(db)?)))?;
    let Some(job) = job else {
        worker.signal.wait(rest);
        return Ok(());
    };
    (worker.working)(true);
    let done = execute(worker, library, job);
    (worker.working)(false);
    done
}

/// Ends the rounds whose job is gone, for example with here.sqlite3. Nothing can go on with them.
fn abandon(db: &Connection) -> Result<()> {
    db.execute(
        "UPDATE runs SET finished=?,state='Interrupted' WHERE finished IS NULL AND job NOT IN
         (SELECT id FROM jobs WHERE state IN ('Active','Paused','Cancelling'))",
        [now()],
    )?;
    Ok(())
}

/// Follow the schedule until told to stop. A request in flight is settled first.
pub(crate) fn run(worker: &Worker) {
    let new = || Library::new(worker.paths, worker.history);
    let mut library = new();
    let mut started = false;
    while !worker.signal.stopped() {
        let done = match personal::left_behind(worker.paths) {
            // The jobs are those of the previous version.
            Ok(true) => {
                worker.signal.wait(IDLE);
                continue;
            }
            Ok(false) if started => step(worker, &mut library),
            Ok(false) => library.change(Want::Open, abandon).map(|()| started = true),
            Err(error) => Err(error),
        };
        if let Err(err) = done {
            // A reservation is never sent twice, so another pass is safe.
            eprintln!("Evaluation schedule deferred: {err}");
            library = new();
            worker.signal.wait(Duration::from_secs(5));
        }
    }
}
