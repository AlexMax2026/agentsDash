//! The original records of events. The store keeps the place of a line and a hash of the event's key,
//! so a line is parsed again before anything of it is used.
//!
//! On explicit raw view only, recover metadata between verified boundaries.
//! Unindexed rows never enter the activity totals, body reader or gateway.
use super::trail::Trace;
use crate::{
    activity::adapters::{
        App, Cursor, Event, agy_repeated, codex_identity, later_message,
        reader::{read_line, reader},
        timestamp,
    },
    history::store::{
        CALL, EMPTY, Fact, Ids, Kind, Session, TURN, ids,
        read::{Events, Snapshot},
    },
    infra::paths::Paths,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::BufRead,
    path::PathBuf,
};

/// A log that the app may read, at the place where it is now.
pub(super) struct Log<'a> {
    snapshot: &'a Snapshot,
    session: &'a Session,
    path: PathBuf,
    /// The parser before any line of this session, without the turn.
    start: Cursor,
}
impl<'a> Log<'a> {
    pub(super) fn find(
        paths: &Paths,
        snapshot: &'a Snapshot,
        session: &'a Session,
        file: i64,
    ) -> Result<Self> {
        let path = snapshot.file(file)?.context("Source unavailable")?.path;
        ensure!(paths.readable(session.app, &path), "Source unavailable");
        let relative = paths
            .source(session.app, &path)
            .context("Source unavailable")?;
        let start = Cursor {
            thread: session.thread.clone(),
            ..Cursor::for_path(session.app, relative)
        };
        Ok(Self {
            snapshot,
            session,
            path,
            start,
        })
    }

    /// The lines from a position of the unpacked log on.
    pub(super) fn lines(&self, pos: u64) -> Result<Box<dyn BufRead>> {
        let packed = self.path.extension().is_some_and(|v| v == "zst");
        reader(File::open(&self.path)?, packed, pos)
    }

    /// The line that an event was read from. Fails when the log has something else there now.
    pub(super) fn record(&self, fact: &Fact, ids: &Ids) -> Result<Value> {
        let mut line = Vec::new();
        read_line(&mut *self.lines(u64::try_from(fact.pos)?)?, &mut line)?;
        self.check(fact, ids, &line)?
            .context("The original record changed")
    }

    /// The content of a line, when parsing it gives this event.
    pub(super) fn check(&self, fact: &Fact, ids: &Ids, line: &[u8]) -> Result<Option<Value>> {
        let Ok(row) = serde_json::from_slice::<Value>(line) else {
            return Ok(None);
        };
        let digest = blake3::hash(line).to_hex();
        let turn = ids.get(fact.refs[TURN]);
        if self.gives(fact, ids, turn, &row, &digest)? {
            return Ok(Some(row));
        }
        // A delayed Codex item belongs to the turn that it names, but its key can contain the one that
        // was active. The store does not keep that one, so every turn of the session is tried.
        let named = &row["payload"]["internal_chat_message_metadata_passthrough"]["turn_id"];
        if self.session.app != App::Codex || turn.is_empty() || named != turn {
            return Ok(None);
        }
        let all = self
            .snapshot
            .events(self.session.id, [i64::MIN, i64::MAX])?;
        let turns: HashSet<_> = all.facts.iter().map(|fact| fact.refs[TURN]).collect();
        for active in turns.into_iter().chain([EMPTY]) {
            if self.gives(fact, ids, all.text(active), &row, &digest)? {
                return Ok(Some(row));
            }
        }
        Ok(None)
    }

    /// Whether a line gives this event when it is parsed with this turn active.
    pub(super) fn gives(
        &self,
        fact: &Fact,
        ids: &Ids,
        turn: &str,
        row: &Value,
        digest: &str,
    ) -> Result<bool> {
        let app = self.session.app;
        let mut cursor = Cursor {
            turn: turn.into(),
            ..self.start.clone()
        };
        match fact.kind {
            // Whether a counter is an event depends on the one before it. Any that makes it this kind
            // of event will do, because the key does not contain it.
            Kind::Usage => cursor.cumulative.total = Some(-1),
            Kind::Gap => cursor.cumulative.total = Some(i64::MAX),
            // Only the answer before an agy result tells which call it belongs to.
            Kind::ToolResult if app == App::Agy => {
                let step = row["step_index"].as_u64().unwrap_or_default();
                cursor.results.insert(step, ids.get(fact.refs[CALL]).into());
            }
            _ => {}
        }
        for mut event in cursor.parse(app, row, digest) {
            if app == App::Codex
                && let Some(key) = codex_identity(&event, row)?
            {
                event.key = key;
            }
            if (event.time, event.bytes) != (fact.time, fact.bytes) {
                continue;
            }
            // The key of a Codex message can contain how many its turn had before. The store does not
            // keep that number, only that fewer events of the session came before this one.
            let earlier = match (app, fact.kind) {
                (App::Codex, Kind::Prompt | Kind::Reply) => fact.seq as usize,
                _ => 0,
            };
            // The number of an agy step can be in use again since the prompt of this turn.
            let again = (app == App::Agy)
                .then(|| agy_repeated(&event.key, turn))
                .flatten();
            let mut later = (1..=earlier)
                .map(|n| later_message(&event.key, n))
                .chain(again);
            if ids::key(&event.key) == fact.key || later.any(|key| ids::key(&key) == fact.key) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

pub(super) struct Source {
    pub rows: Vec<i64>,
    pub extra: HashMap<i64, Extra>,
}
pub(super) struct Extra {
    time: i64,
    label: &'static str,
    source_type: &'static str,
    counter: Option<i64>,
}
impl Extra {
    pub(super) fn value(&self, id: i64, f: &Trace, turn: &str) -> Value {
        let mut extra = json!(Event {
            app: f.app.clone(),
            thread: f.thread.clone(),
            turn: turn.into(),
            time: self.time,
            source_type: self.source_type.into(),
            source_line: Some(id.unsigned_abs()),
            kind: "Source".into(),
            label: self.label.into(),
            ..Default::default()
        });
        extra["id"] = json!(id);
        extra["counter"] = json!(self.counter);
        extra
    }
}

fn label(row: &Value) -> &'static str {
    let p = &row["payload"];
    match (row["type"].as_str(), p["type"].as_str()) {
        (Some("event_msg"), Some("task_started")) => "Turn started",
        (Some("event_msg"), Some("token_count")) => "Token counter",
        (Some("event_msg"), Some("item_completed")) => match p["item"]["type"].as_str() {
            Some("AgentMessage") => "Message completed",
            Some("UserMessage") => "Input completed",
            Some("Reasoning") => "Reasoning item",
            _ => "Item completed",
        },
        (Some("response_item"), Some("reasoning")) => "Reasoning",
        (Some("response_item"), Some("message")) => "Message",
        (Some("world_state"), _) => "World state",
        _ => "Source event",
    }
}

/// The rows of a finished turn from its start marker to its end, latest first.
pub(super) fn read(
    paths: &Paths,
    snapshot: &Snapshot,
    f: &Trace,
    all: &Events,
    terminal: &Fact,
) -> Result<Source> {
    let last = u64::try_from(terminal.pos)?;
    let turn = all.text(terminal.refs[TURN]);
    let start = terminal.turn_start.as_ref().context("No start marker")?;
    ensure!(
        start.time >= f.start && start.pos < last,
        "Source unavailable"
    );
    let log = Log::find(paths, snapshot, &all.session, terminal.file)?;
    // The first event of each line. The others come from the same line.
    let mut indexed = HashMap::<u64, &Fact>::new();
    for fact in &all.facts {
        if fact.refs[TURN] != terminal.refs[TURN] {
            continue;
        }
        let pos = u64::try_from(fact.pos)?;
        ensure!(
            fact.file == terminal.file && (start.pos..=last).contains(&pos),
            "Split turn"
        );
        let first = indexed.entry(pos).or_insert(fact);
        if fact.seq < first.seq {
            *first = fact;
        }
    }
    let mut input = log.lines(start.pos)?;
    let mut buf = Vec::new();
    let mut result = Source {
        rows: vec![],
        extra: HashMap::new(),
    };
    let (mut pos, mut line) = (start.pos, start.line);
    while pos <= last {
        let (size, _) = read_line(&mut input, &mut buf)?;
        ensure!(size > 0 && !buf.is_empty(), "Incomplete source");
        if let Some(fact) = indexed.remove(&pos) {
            ensure!(log.check(fact, &all.ids, &buf)?.is_some(), "Source changed");
            result.rows.push(all.id(fact)?);
        } else {
            let row: Value = serde_json::from_slice(&buf)?;
            let p = &row["payload"];
            let id = p["turn_id"]
                .as_str()
                .or_else(|| p["internal_chat_message_metadata_passthrough"]["turn_id"].as_str());
            let time = timestamp(&row["timestamp"]);
            if pos == start.pos {
                ensure!(
                    id == Some(turn) && p["type"] == "task_started" && time == Some(start.time),
                    "Start marker changed"
                );
            }
            ensure!(
                id.is_none_or(|key| key == turn)
                    && p["thread_id"].as_str().is_none_or(|t| t == f.thread),
                "Mixed turns"
            );
            if let Some(time) = time {
                let id = -i64::try_from(line)?;
                let source_type = match row["type"].as_str() {
                    Some("event_msg") => "event_msg",
                    Some("response_item") => "response_item",
                    Some("world_state") => "world_state",
                    _ => "Other",
                };
                let counter = if p["type"] == "token_count" {
                    p["info"]["last_token_usage"]["total_tokens"]
                        .as_i64()
                        .filter(|n| *n >= 0)
                } else {
                    None
                };
                let extra = Extra {
                    time,
                    label: label(&row),
                    source_type,
                    counter,
                };
                result.rows.push(id);
                result.extra.insert(id, extra);
            }
        }
        pos += size;
        line += 1;
    }
    ensure!(
        indexed.is_empty() && terminal.line.map(u64::from) == Some(line - 1),
        "Source changed"
    );
    result.rows.reverse();
    Ok(result)
}
