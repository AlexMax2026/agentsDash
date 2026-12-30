//! Additional state follows a single transcript cursor and commits with its offset.
use super::observations::{Observations, Quota, Reading};
use crate::{
    activity::{
        adapters::{App, Event, limited_models, project, run_total, timestamp},
        reports::history_hints,
    },
    history::{
        facts::{Fields, events::Extra},
        store::files::File,
    },
    infra::paths::Paths,
};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::Path, time::UNIX_EPOCH};

#[derive(Default, Serialize, Deserialize)]
struct Context {
    own: i64,
    previous: i64,
    thought: Option<i64>,
    last: Option<i64>,
    project: String,
    title: String,
    branch: String,
    folder: String,
}
pub(crate) fn folder(home: &Path, value: &str) -> String {
    let value = value.trim_end_matches(['/', '\\']);
    let path = Path::new(value);
    if let Ok(suffix) = path.strip_prefix(home)
        && suffix
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        if suffix.as_os_str().is_empty() {
            return "~".into();
        }
        return format!("~/{}", suffix.to_string_lossy().replace('\\', "/"));
    }
    value.rsplit(['/', '\\']).next().unwrap_or_default().into()
}
pub(crate) fn born(path: &Path) -> Option<i64> {
    std::fs::metadata(path)
        .ok()?
        .created()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_micros()
        .try_into()
        .ok()
}
pub(crate) struct Source {
    context: Context,
    birth: Option<i64>,
    file: i64,
    log: String,
    observations: Observations,
}
impl Source {
    pub fn start(db: &Connection, f: &File, again: bool) -> Result<Self> {
        let data: Option<Vec<u8>> = if again {
            None
        } else {
            db.prepare_cached("SELECT data FROM log_context WHERE id=?")?
                .query_row([f.id], |r| r.get(0))
                .optional()?
        };
        let mut context = data
            .map(|data| serde_json::from_slice::<Context>(&data))
            .transpose()?
            .unwrap_or_default();
        if f.app == App::Claude
            && context.title.is_empty()
            && let Some(task) = claude_task(&f.path)
        {
            context.title = task.chars().take(120).collect();
        }
        let birth = born(&f.path);
        let log = f
            .path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if context.own == 0 && f.offset > 0 && !again && f.app == App::Codex {
            use std::io::BufRead;
            let mut input = std::io::BufReader::new(std::fs::File::open(&f.path)?);
            let mut line = vec![];
            std::io::Read::take(&mut input, 1 << 20).read_until(b'\n', &mut line)?;
            if let Ok(first) = serde_json::from_slice::<Value>(&line) {
                context.own = timestamp(&first["timestamp"])
                    .unwrap_or_default()
                    .saturating_add(2000);
            }
        }
        db.execute(
            "UPDATE file SET born=coalesce(born,?),reader=? WHERE id=?",
            params![birth, crate::history::READER, f.id],
        )?;
        Ok(Self {
            context,
            birth,
            file: f.id,
            log,
            observations: Observations::default(),
        })
    }
    pub fn line(
        &mut self,
        paths: &Paths,
        app: App,
        at: i64,
        row: &Value,
        events: &[Event],
    ) -> Result<Vec<Extra>> {
        let c = &mut self.context;
        let extra = history_hints(app, row, events, c.previous, c.thought);
        if let Some(event) = events.last() {
            c.previous = event.time;
        }
        let time = timestamp(&row["timestamp"]);
        let meta = &row["payload"];
        let cwd = match app {
            App::Codex => &meta["cwd"],
            App::Claude => &row["cwd"],
            App::Agy => &row["workspace"],
        };
        if let Some(path) = cwd.as_str().filter(|s| !s.is_empty()) {
            c.folder = folder(&paths.home, path);
            c.project = project(cwd);
        }
        if let Some(title) = row["customTitle"]
            .as_str()
            .or_else(|| row["title"].as_str())
        {
            c.title = title.chars().take(120).collect();
        }
        if let Some(branch) = row["gitBranch"]
            .as_str()
            .or_else(|| meta["git"]["branch"].as_str())
        {
            c.branch = branch.chars().take(120).collect();
        }
        let readings = &mut self.observations;
        match app {
            App::Codex => {
                match (meta["type"].as_str(), meta["item"]["type"].as_str()) {
                    (Some("reasoning"), _) => c.thought = time,
                    (Some("item_completed"), Some("CommandExecution" | "SubAgentActivity")) => {}
                    _ => c.thought = None,
                }
                if at == 0
                    && let Some(task) = codex_task(row)
                {
                    c.title = task.chars().take(120).collect();
                }
                if at == 0
                    && let Some(time) = time
                {
                    c.own = time.saturating_add(2000);
                    if let Some(account) = meta["creator_account_id"].as_str() {
                        readings.sign(app, time, account, self.birth.map(|t| t / 1000), true);
                    }
                }
                let limits = &meta["rate_limits"];
                if !limits.is_null()
                    && let Some(time) = time.filter(|v| *v >= c.own)
                {
                    let models = limited_models(limits);
                    let plan = crate::app::limits::plan_id(&[&limits["plan_type"]]);
                    for limit in [&limits["primary"], &limits["secondary"]] {
                        if let (Some(used), Some(minutes), Some(reset)) = (
                            limit["used_percent"].as_f64(),
                            limit["window_minutes"].as_i64(),
                            limit["resets_at"].as_i64(),
                        ) && used > 0.
                        {
                            readings.observe(
                                Quota {
                                    app,
                                    account: "",
                                    models,
                                    minutes: minutes.saturating_add(2) / 5 * 5,
                                },
                                Reading {
                                    time,
                                    tenths: (used * 10.).round() as i64,
                                    reset_minute: Some(reset.saturating_add(30) / 60),
                                    plan: plan.clone(),
                                    until: time,
                                },
                            );
                        }
                    }
                }
            }
            App::Claude => {
                if let (Some(run), Some(time)) = (run_total(row), c.last) {
                    let mut fields = Fields::default();
                    fields.set(1, run.session);
                    fields.set(2, c.project.clone());
                    fields.number(3, run.begun as u64);
                    fields.number(4, run.lasted as u64);
                    fields.number(5, time as u64);
                    fields.set(6, serde_json::to_vec(&run.models)?);
                    readings.run(&self.log, at, time, fields)?;
                }
                c.last = c.last.max(time);
                let quota = &row["quotaLimits"];
                if quota["status"] == "rejected"
                    && let (Some(time), Some(reset), Some(minutes)) = (
                        time,
                        quota["resetsAt"].as_i64(),
                        match quota["rateLimitType"].as_str() {
                            Some("five_hour") => Some(300),
                            Some("seven_day") => Some(10080),
                            _ => None,
                        },
                    )
                {
                    readings.observe(
                        Quota {
                            app,
                            account: "",
                            models: "",
                            minutes,
                        },
                        Reading {
                            time,
                            tenths: 1000,
                            reset_minute: Some(reset.saturating_add(30) / 60),
                            plan: String::new(),
                            until: time,
                        },
                    );
                }
            }
            App::Agy => {}
        }
        Ok(extra)
    }
    pub fn save(&mut self, db: &Connection) -> Result<()> {
        self.observations.save(db)?;
        let c = &self.context;
        db.prepare_cached("INSERT OR REPLACE INTO log_context VALUES(?,?)")?
            .execute(params![self.file, serde_json::to_vec(c)?])?;
        if !c.folder.is_empty() || !c.title.is_empty() || !c.branch.is_empty() {
            db.prepare_cached("INSERT OR REPLACE INTO file_meta VALUES(?,?,?,?)")?
                .execute(params![self.file, c.title, c.branch, c.folder])?;
        }
        Ok(())
    }
}

fn claude_task(log: &Path) -> Option<String> {
    let stem = log.file_stem()?.to_str()?;
    if !stem.starts_with("agent-") {
        return None;
    }
    let meta = log.with_file_name(format!("{stem}.meta.json"));
    if !std::fs::symlink_metadata(&meta).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut text = Vec::new();
    let file = std::fs::File::open(meta).ok()?;
    std::io::Read::read_to_end(&mut std::io::Read::take(file, 1 << 20), &mut text).ok()?;
    let meta: Value = serde_json::from_slice(&text).ok()?;
    let task = meta["description"].as_str()?.trim();
    (!task.is_empty()).then(|| task.to_owned())
}

fn codex_task(first: &Value) -> Option<String> {
    let spawn = &first["payload"]["source"]["subagent"]["thread_spawn"];
    let text = |name: &str| {
        spawn[name]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    let nickname = text("agent_nickname")?;
    Some(match text("agent_role") {
        Some(role) => format!("{nickname} · {role}"),
        None => nickname.to_owned(),
    })
}

// Input can be a path from a different OS. Only a relative workspace or
// its last component is shared, and metadata never carries transcript text.
pub(crate) fn label(text: &str) -> String {
    let text = text.trim();
    if text.starts_with('/')
        || text.contains("/Users/")
        || text.contains("/home/")
        || text.contains(":\\")
        || text.contains(":/")
        || text.contains(".jsonl")
        || text.starts_with("\\\\")
    {
        return String::new();
    }
    text.chars().take(120).collect()
}

pub(crate) fn session(db: &Connection, view: &crate::history::store::view::View) -> Result<()> {
    use crate::history::facts::{self, Kind, events};
    let s = &view.session;
    let mut fields = Fields::default();
    if s.parent != 0 {
        let parent: String =
            db.query_row("SELECT text FROM name WHERE id=?", [s.parent], |r| r.get(0))?;
        fields.set(1, parent);
    }
    if let Some(f) = view.facts().last() {
        // A history that came back from another computer can name a log that is not here. The session
        // then keeps what it already says.
        let (title,branch,dir,size):(String,String,String,i64)=db.prepare_cached(
            "SELECT coalesce(nullif(m.title,''),s.title,''),
                    coalesce(iif(f.id IS NULL,s.branch,m.branch),''),
                    coalesce(iif(f.id IS NULL,s.folder,m.folder),''),
                    coalesce(f.size,s.size,0)
             FROM session s LEFT JOIN file f ON f.id=? LEFT JOIN file_meta m ON m.id=f.id WHERE s.id=?")?.query_row(params![f.file,s.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
        let title = label(&title);
        let branch = label(&branch);
        for (tag, value) in [(2, &title), (3, &branch), (4, &dir)] {
            if !value.is_empty() {
                fields.set(tag, value.as_bytes());
            }
        }
        fields.number(5, size as u64);
        db.prepare_cached("UPDATE session SET title=?,branch=?,folder=?,size=? WHERE id=?")?
            .execute(params![title, branch, dir, size, s.id])?;
    }
    facts::put_record(
        db,
        &facts::Change::new(Kind::Session, events::key(s), 0, fields.encode()),
    )?;
    Ok(())
}
pub(crate) fn titles(paths: &Paths, db: &Connection) -> Result<()> {
    let tx = if db.is_autocommit() {
        Some(db.unchecked_transaction()?)
    } else {
        None
    };
    codex_titles(paths, db)?;
    subagent_titles(paths, db)?;
    if let Some(tx) = tx {
        tx.commit()?;
    }
    Ok(())
}

fn codex_titles(paths: &Paths, db: &Connection) -> Result<()> {
    let index = paths.home.join(".codex/session_index.jsonl");
    if !paths.plain(&index) {
        return Ok(());
    }
    let Ok(names) = crate::activity::reports::codex_names(&index) else {
        return Ok(());
    };
    for (thread, text) in names
        .into_iter()
        .collect::<std::collections::BTreeMap<_, _>>()
    {
        retitle(db, App::Codex, &thread, &label(&text))?;
    }
    Ok(())
}

fn retitle(db: &Connection, app: App, thread: &str, title: &str) -> Result<()> {
    let Some(id) = db
        .prepare_cached(
            "UPDATE session SET title=? WHERE app=? AND thread=? AND title IS NOT ? RETURNING id",
        )?
        .query_row(params![title, app.number(), thread, title], |r| r.get(0))
        .optional()?
    else {
        return Ok(());
    };
    let session = crate::history::derive::session::header(db, id)?;
    session_field(db, &session, 2, title)
}

pub(crate) fn session_field(
    db: &Connection,
    session: &crate::history::store::Session,
    tag: u32,
    value: &str,
) -> Result<()> {
    use crate::history::facts::{self, events};
    let key = events::key(session);
    if let Some(body) = facts::own_body(db, facts::Kind::Session, &key)? {
        let mut fields = Fields::decode(&body)?;
        fields.set(tag, value);
        facts::put_record(
            db,
            &facts::Change::new(facts::Kind::Session, key, 0, fields.encode()),
        )?;
    }
    Ok(())
}

const SUBAGENT_TITLES: &str = "subagent_titles";

/// One-time backfill of task titles for subagents ingested before ingest populated them via `claude_task` and `codex_task`.
fn subagent_titles(paths: &Paths, db: &Connection) -> Result<()> {
    use crate::history::store::meta;
    if meta::int(db, SUBAGENT_TITLES)?.is_some() {
        return Ok(());
    }
    let untitled: std::collections::HashSet<(u32, String)> = db
        .prepare(
            "SELECT app,thread FROM session WHERE parent>0 AND coalesce(title,'')='' AND app IN (?,?)",
        )?
        .query_map(params![App::Claude.number(), App::Codex.number()], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut found = Vec::new();
    if !untitled.is_empty() {
        let mut statement = db.prepare(
            "SELECT f.app,n.text,f.name FROM file f JOIN name n ON n.id=f.dir WHERE f.app IN (?,?)",
        )?;
        let mut rows = statement.query(params![App::Claude.number(), App::Codex.number()])?;
        while let Some(row) = rows.next()? {
            let (app, dir, name): (u32, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
            let log = Path::new(&dir).join(&name);
            let Some((app, thread)) = log_thread(app, &log) else {
                continue;
            };
            if !untitled.contains(&(app.number(), thread.clone())) || !paths.plain(&log) {
                continue;
            }
            let task = match app {
                App::Claude => claude_task(&log),
                _ => first_line(&log).as_ref().and_then(codex_task),
            };
            if let Some(task) = task {
                found.push((app, thread, label(&task)));
            }
        }
    }
    for (app, thread, title) in found {
        retitle(db, app, &thread, &title)?;
    }
    meta::set_int(db, SUBAGENT_TITLES, 1)
}

fn log_thread(app: u32, log: &Path) -> Option<(App, String)> {
    let name = log.file_name()?.to_str()?;
    if app == App::Claude.number() {
        let agent = name.strip_prefix("agent-")?.strip_suffix(".jsonl")?;
        // The session folder holds `subagents`, which can hold workflows with their own folders.
        let parts: Vec<&str> = log.iter().filter_map(|part| part.to_str()).collect();
        let at = parts.iter().rposition(|part| *part == "subagents")?;
        let session = parts.get(at.checked_sub(1)?)?;
        return Some((App::Claude, format!("{session}/{agent}")));
    }
    let stem = name
        .strip_suffix(".jsonl.zst")
        .or_else(|| name.strip_suffix(".jsonl"))?;
    // A Codex log ends with the UUID of its thread.
    let thread = stem.get(stem.len().checked_sub(36)?..)?;
    (app == App::Codex.number()).then(|| (App::Codex, thread.to_owned()))
}

fn first_line(log: &Path) -> Option<Value> {
    use std::io::BufRead;
    let packed = log.extension().is_some_and(|x| x == "zst");
    let file = std::fs::File::open(log).ok()?;
    let mut input = crate::activity::adapters::reader::reader(file, packed, 0).ok()?;
    let mut line = Vec::new();
    std::io::Read::take(&mut input, 1 << 20)
        .read_until(b'\n', &mut line)
        .ok()?;
    serde_json::from_slice(&line).ok()
}
