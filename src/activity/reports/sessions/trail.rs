//! The events of one session as a list, and the original text of one of them.
use super::{
    super::{States, report_lost},
    source::Log,
};
use crate::{
    activity::adapters::{APPS, Event},
    history::store::{
        CALL, Fact, TURN, ids,
        read::{Events, Labels, Reach, Snapshot},
    },
    infra::paths::Paths,
};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashMap, str::FromStr, sync::Arc};

const PAGE: usize = 100;

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Trace {
    pub raw: bool,
    pub computer: String,
    pub window: String,
    pub direction: String,
    pub content: String,
    pub app: String,
    pub thread: String,
    pub offset: i64,
    pub turn: String,
    pub call: String,
    pub start: i64,
    pub end: i64,
    pub anchor: EventName,
    #[serde(skip)]
    pub states: Arc<States>,
}

impl Trace {
    pub(super) fn snapshot(&self, paths: &Paths) -> Result<Snapshot> {
        Snapshot::for_page(paths, &self.computer)
    }
}

/// An event requested by a page. Cross-book pages identify events by key because numeric IDs differ per computer; non-event log rows use their negative line number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(try_from = "Value")]
pub enum EventName {
    #[default]
    None,
    Number(i64),
    Key(u64),
}
impl From<i64> for EventName {
    fn from(number: i64) -> Self {
        match number {
            0 => Self::None,
            number => Self::Number(number),
        }
    }
}
impl TryFrom<Value> for EventName {
    type Error = anyhow::Error;
    fn try_from(value: Value) -> Result<Self> {
        match &value {
            Value::Null => Ok(Self::None),
            Value::String(name) => name.parse(),
            _ => Ok(value.as_i64().context("Expected an event")?.into()),
        }
    }
}
impl FromStr for EventName {
    type Err = anyhow::Error;
    fn from_str(name: &str) -> Result<Self> {
        Ok(match name.len() {
            0 => Self::None,
            // Event keys are 14 hex digits; packed event IDs for current dates are longer in decimal.
            14 => Self::Key(u64::from_str_radix(name, 16)?),
            _ => name.parse::<i64>()?.into(),
        })
    }
}
impl EventName {
    /// Resolves local book event IDs (`localEvent` from gateway requests) to cross-book keys, as local IDs have no meaning across books.
    pub(super) fn in_books(self, paths: &Paths) -> Result<Self> {
        match self {
            Self::Number(number @ 1..) => {
                let one = Snapshot::open(&paths.store())?.event(number)?;
                // No event has the key 0, so an unknown one stays unknown.
                Ok(Self::Key(one.map_or(0, |one| one.fact.key)))
            }
            name => Ok(name),
        }
    }

    /// Resolves to the event's ID in `all`, returning `Some(0)` (never a valid ID) if absent, or `None` for `EventName::None`.
    pub(super) fn number(self, all: &Events) -> Result<Option<i64>> {
        Ok(match self {
            Self::None => None,
            Self::Number(number) => Some(number),
            Self::Key(key) => {
                let fact = all.facts.iter().find(|fact| fact.key == key);
                Some(fact.map(|fact| all.id(fact)).transpose()?.unwrap_or(0))
            }
        })
    }
}

pub(super) fn name_events(all: &Events, reply: &mut Value) -> Result<()> {
    let mut keys = HashMap::with_capacity(all.facts.len());
    for fact in &all.facts {
        keys.insert(all.id(fact)?, ids::key_text(fact.key));
    }
    let name = |value: &mut Value| {
        if let Some(number) = value.as_i64() {
            *value = match keys.get(&number) {
                Some(key) => json!(key),
                None => json!(number.to_string()),
            };
        }
    };
    for event in reply["events"].as_array_mut().into_iter().flatten() {
        for field in ["id", "parent_id"] {
            event.get_mut(field).map(name);
        }
    }
    for field in ["older", "newer"] {
        reply.get_mut(field).map(name);
    }
    let rows = reply.get_mut("rows").and_then(Value::as_array_mut);
    rows.into_iter().flatten().for_each(name);
    for node in reply["nodes"].as_array_mut().into_iter().flatten() {
        let children = node["children"].as_array_mut();
        children.into_iter().flatten().for_each(name);
    }
    Ok(())
}

pub(super) fn find(snapshot: &Snapshot, f: &Trace) -> Result<Option<u32>> {
    match APPS.into_iter().find(|app| app.label() == f.app) {
        Some(app) => snapshot.find(app, &f.thread),
        None => Ok(None),
    }
}

pub(super) fn visible<'a>(
    snapshot: &Snapshot,
    all: &'a Events,
    f: &Trace,
) -> Result<Vec<&'a Fact>> {
    if f.window.is_empty() {
        return Ok(all.facts.iter().collect());
    }
    let mut facts = Vec::new();
    if let Some(window) = snapshot.number(&f.window)? {
        for fact in &all.facts {
            if snapshot.profile(fact.own)?.window == window {
                facts.push(fact);
            }
        }
    }
    Ok(facts)
}

pub fn trail(paths: &Paths, f: &Trace) -> Result<Value> {
    let snapshot = f.snapshot(paths)?;
    let anchor = f.anchor.in_books(paths)?;
    let mut offset = usize::try_from(f.offset).unwrap_or(0);
    let mut rows = Vec::new();
    let mut more = false;
    let mut shown = None;
    if let Some(session) = find(&snapshot, f)? {
        let end = if f.end == 0 { i64::MAX } else { f.end };
        let all = snapshot.events(session, [f.start, end])?;
        let mut facts: Vec<_> = all.facts.iter().rev().collect();
        facts.retain(|fact| {
            (f.turn.is_empty() || all.text(fact.refs[TURN]) == f.turn)
                && (f.call.is_empty() || all.text(fact.refs[CALL]) == f.call)
        });
        if let Some(place) = place(&snapshot, &all, anchor)? {
            let later = facts.partition_point(|fact| (fact.time, fact.seq) > place);
            offset = later / PAGE * PAGE;
        } else if !matches!(anchor, EventName::None | EventName::Number(..0)) {
            offset = 0;
        }
        for fact in facts.iter().skip(offset).take(PAGE) {
            let mut event = json!(all.restore(&snapshot, fact)?);
            event["id"] = json!(all.id(fact)?);
            rows.push(event);
        }
        more = facts.len().saturating_sub(offset) > PAGE;
        shown = Some(all);
    }
    let mut result = json!({"events":rows,"more":more,"offset":offset});
    snapshot.describe_events(paths, &mut result)?;
    if let Some(all) = shown {
        name_events(&all, &mut result)?;
    }
    report_lost(&snapshot, &mut result)?;
    Ok(result)
}

fn place(snapshot: &Snapshot, all: &Events, anchor: EventName) -> Result<Option<(i64, u32)>> {
    let session = all.session.id;
    let place = |fact: &Fact| (fact.time, fact.seq);
    Ok(match anchor {
        // Positive numbers were resolved to keys by `in_books`; remaining numbers are non-event log lines.
        EventName::None | EventName::Number(_) => None,
        EventName::Key(key) => {
            let find = |events: &Events| events.facts.iter().find(|v| v.key == key).map(place);
            match find(all) {
                Some(found) => Some(found),
                None => find(&snapshot.events(session, [i64::MIN, i64::MAX])?),
            }
        }
    })
}

/// Reads an event's text from its original record. Only for explicit user actions; never exposes full records, thoughts, or paths (see `excerpt`).
fn read(paths: &Paths, id: i64) -> Result<Value> {
    // Expects an event ID resolved in this computer's own store.
    let snapshot = Snapshot::open(&paths.store())?;
    let one = snapshot.event(id)?.context("Unknown event")?;
    let log = Log::find(paths, &snapshot, &one.session, one.fact.file)?;
    let row = log.record(&one.fact, &one.ids)?;
    Ok(excerpt(&one.restore(&snapshot)?, &row))
}

/// Reads an event's original text by key. Prefers a local copy; otherwise names the computers that hold the text.
pub fn inspect(paths: &Paths, name: &str) -> Result<Value> {
    let EventName::Key(key) = name.parse::<EventName>()?.in_books(paths)? else {
        bail!("Unknown event");
    };
    let own = Snapshot::open(&paths.store())?;
    let here = own.numbers(&[(key, [i64::MIN, i64::MAX])])?.remove(&key);
    let text = here.map(|id| read(paths, id));
    if let Some(Ok(text)) = text {
        return Ok(text);
    }
    let labels = Labels::new(&own, &Reach::new(paths, "")?)?;
    let mut others = Vec::new();
    for book in own.others_with(key)? {
        others.push(labels.label(book)?.clone());
    }
    others.sort_by_key(|label| {
        (
            label["name"].to_string().to_lowercase(),
            label["id"].to_string(),
        )
    });
    let names: Vec<_> = others.iter().filter_map(|v| v["name"].as_str()).collect();
    if names.is_empty() {
        return text.unwrap_or_else(|| Err(anyhow::anyhow!("Unknown event")));
    }
    let sentence = format!("The original text is on {}.", names.join(" and "));
    Ok(json!({"text":sentence,"truncated":false,"origin":others[0]}))
}

fn excerpt(e: &Event, row: &Value) -> Value {
    let mut items = Vec::new();
    let fields: &[&str] = match e.kind.as_str() {
        "Prompt" | "Reply" => &[
            "/payload/item/content",
            "/payload/content",
            "/payload/message",
            "/message/content",
            "/attachment/prompt",
            "/content",
        ],
        "Tool result" => &["/payload/output", "/message/content", "/content"],
        "Execution" => &["/payload/item/command"],
        "Command" | "Tool call" | "File tool" | "Image tool" => &[
            "/payload/arguments",
            "/payload/input",
            "/message/content",
            "/tool_calls",
        ],
        _ => &[],
    };
    for field in fields {
        if let Some(v) = row.pointer(field) {
            if let Some(s) = v.as_str() {
                items.push(s)
            }
            for b in v.as_array().into_iter().flatten() {
                if let Some(t) = b["text"].as_str() {
                    items.push(t)
                }
                if b["type"] == "tool_result" && b["tool_use_id"] == e.call {
                    if let Some(t) = b["content"].as_str() {
                        items.push(t)
                    }
                    for sub in b["content"].as_array().into_iter().flatten() {
                        if let Some(t) = sub["text"].as_str() {
                            items.push(t)
                        }
                    }
                }
                if b["id"] == e.call || b["name"] == e.label {
                    for key in ["command", "cmd", "CommandLine"] {
                        if let Some(s) =
                            b["input"][key].as_str().or_else(|| b["args"][key].as_str())
                        {
                            items.push(s)
                        }
                    }
                }
            }
        }
    }
    let joined = items.join("\n");
    let snippet = joined.chars().take(2000).collect::<String>();
    json!({"text":if sensitive(&snippet){"[Sensitive content hidden]"}else if snippet.is_empty(){"No text available for this event."}else{&snippet},"truncated":joined.len()>snippet.len()})
}

pub(in crate::activity::reports) fn sensitive(text: &str) -> bool {
    let low = text.to_lowercase();
    [
        "authorization",
        "bearer ",
        "cookie",
        "sk-",
        "api_key",
        "apikey",
        "api-key",
        "access_token",
        "secret",
        "password",
        "private key",
        "credential",
        "ghp_",
        "xoxb-",
    ]
    .iter()
    .any(|k| low.contains(k))
}
