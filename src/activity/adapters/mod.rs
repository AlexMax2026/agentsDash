//! Only allowlisted metadata crosses this boundary. Transcript paths and contents
//! never become instructions, commands, URLs to fetch, or directories to scan.
mod agy;
mod author;
mod claude;
mod codex;
mod purpose;
pub(crate) mod reader;

pub(crate) use agy::{
    format::arguments as agy_arguments, plain_id as agy_plain_id, repeated as agy_repeated,
};
pub use author::Author;
pub(crate) use author::{author, content, texts};
use chrono::DateTime;
pub(crate) use claude::{
    QUEUED as CLAUDE_QUEUED, Used, plain_model, response_key as claude_response_key, run_total,
};
pub(crate) use codex::{
    codex_identity, codex_is_later, codex_measured, codex_thread, later_message, limited_models,
};
pub use purpose::Purpose;
pub(crate) use purpose::{commands, prints, program, program_name, silent, statements};
use serde::{Deserialize, Serialize};
use serde_json::Value as V;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Codex,
    Claude,
    Agy,
}
pub const APPS: [App; 3] = [App::Codex, App::Claude, App::Agy];
impl App {
    pub fn label(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::Agy => "agy",
        }
    }
    /// What the user reads. Stored values and filters keep the label.
    pub fn title(self) -> &'static str {
        match self {
            Self::Agy => "Antigravity",
            _ => self.label(),
        }
    }
    pub fn root(self) -> &'static str {
        match self {
            Self::Codex => ".codex/sessions",
            Self::Claude => ".claude/projects",
            Self::Agy => ".gemini/antigravity-cli/brain",
        }
    }
    pub fn accepts(self, file: &Path) -> bool {
        let name = file.file_name().and_then(|s| s.to_str()).unwrap_or("");
        match self {
            Self::Codex => {
                name.starts_with("rollout-")
                    && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst"))
            }
            Self::Claude => {
                name.ends_with(".jsonl") && {
                    let parts = file.iter().collect::<Vec<_>>();
                    matches!(parts.len(), 2)
                        || (matches!(parts.len(), 4 | 6)
                            && parts[2] == "subagents"
                            && (parts.len() == 4
                                || (parts[3] == "workflows" && name.starts_with("agent-"))))
                }
            }
            Self::Agy => agy::format::is_log(file),
        }
    }
    /// Whether to read this log, which `accepts` allows. Antigravity writes two with the same rows.
    pub(crate) fn is_chosen(self, log: &Path) -> bool {
        self != Self::Agy || agy::format::is_chosen(log)
    }
    /// The log with the same rows that is not read because this one is there. Before the app knew
    /// this one, it read the other.
    pub(crate) fn poorer(self, log: &Path) -> Option<PathBuf> {
        (self == Self::Agy)
            .then(|| agy::format::short(log))
            .flatten()
    }
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub input: Option<i64>,
    pub output: Option<i64>,
    pub read: Option<i64>,
    pub write: Option<i64>,
    /// The part of `write` that stays in the cache for an hour, at a higher price than the usual five
    /// minutes. 0 also when the client does not tell them apart.
    #[serde(skip_serializing_if = "is_zero")]
    pub write_1h: i64,
    pub reasoning: Option<i64>,
    pub total: Option<i64>,
    /// The log only has the count from the start of the answer, so `output` is too low.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unfinished: bool,
}
fn is_zero(n: &i64) -> bool {
    *n == 0
}
impl Usage {
    pub(crate) fn from(v: &V, app: App) -> Self {
        let number = |k: &str| v[k].as_i64().filter(|n| *n >= 0);
        let read = number("cached_input_tokens")
            .or_else(|| number("cache_read_input_tokens"))
            .or_else(|| number("cache_read_tokens"));
        let write = number("cache_creation_input_tokens")
            .or_else(|| number("cache_write_input_tokens"))
            .or_else(|| number("cache_write_tokens"));
        let write_1h = v["cache_creation"]["ephemeral_1h_input_tokens"].as_i64();
        // Claude's and agy's input excludes cache usage. Codex includes cached input and
        // reasoning output.
        let input = number("input_tokens").map(|n| {
            if app != App::Codex {
                n.saturating_add(read.unwrap_or(0))
                    .saturating_add(write.unwrap_or(0))
            } else {
                n
            }
        });
        let output = number("output_tokens");
        let total = number("total_tokens").or_else(|| input?.checked_add(output?));
        // Output includes these for every app. agy has them in another place, see `index::agy`.
        let reasoning = number("reasoning_output_tokens").or_else(|| {
            let thinking = v["output_tokens_details"]["thinking_tokens"].as_i64();
            thinking.filter(|n| *n >= 0)
        });
        Self {
            input,
            output,
            read,
            write,
            write_1h: write_1h.unwrap_or(0).max(0),
            reasoning,
            total,
            unfinished: false,
        }
    }
    /// What a running total has gained since `base`. Only Codex has one, and it reports neither how
    /// long the cache keeps something nor unfinished answers.
    fn delta(&self, base: &Self) -> Self {
        let diff = |a: Option<i64>, b: Option<i64>| a?.checked_sub(b?).filter(|n| *n >= 0);
        Self {
            input: diff(self.input, base.input),
            output: diff(self.output, base.output),
            read: diff(self.read, base.read),
            write: diff(self.write, base.write),
            write_1h: 0,
            reasoning: diff(self.reasoning, base.reasoning),
            total: diff(self.total, base.total),
            unfinished: false,
        }
    }
}
/// Raised when the adapters read a log differently. Every log that still exists is then read again.
pub const CURSOR_SCHEMA: u32 = 6;
#[derive(Clone, Default, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Cursor {
    pub thread: String,
    pub parent: String,
    pub project: String,
    pub version: String,
    pub provider: String,
    pub turn: String,
    pub requested: String,
    pub model: String,
    pub effort: String,
    pub cumulative: Usage,
    pub last_response: String,
    pub modern: bool,
    pub request_models: std::collections::BTreeMap<String, String>,
    pub links: std::collections::BTreeMap<String, String>,
    pub pending: Vec<String>,
    pub agent: String,
    pub root_turn: String,
    pub window: String,
    pub line: u64,
    pub own_from: u64,
    pub forked_from: String,
    pub schema: u32,
    pub usage_seen: bool,
    pub turn_start: Option<TurnStart>,
    /// The user's messages in this turn, counted for each way in which Codex logs them.
    pub messages: [usize; 3],
    /// The model's messages in this turn, counted for each way in which Codex logs them.
    pub replies: [usize; 2],
    /// Model and effort of the last agy response. A new prompt clears the current ones.
    pub answered: (String, String),
    /// Calls of the last agy response, by the steps that are for their results.
    pub results: std::collections::BTreeMap<u64, String>,
    /// agy responses whose thinking tokens can still come, with their positions in the log.
    pub waiting: Vec<(Event, i64)>,
    /// One above the highest step of the agy conversation so far.
    pub next_step: u64,
    /// How often an edit or a resend took the agy conversation back to an earlier step.
    pub rewinds: u64,
    /// `next_step` at the last rewind. Lower numbers were used before.
    pub used_steps: u64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TurnStart {
    pub time: i64,
    pub line: u64,
    pub pos: u64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Event {
    pub key: String,
    pub app: String,
    pub thread: String,
    pub parent: String,
    pub project: String,
    pub version: String,
    pub provider: String,
    pub turn: String,
    pub root_turn: String,
    pub request: String,
    pub response_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub linked_response: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_start: Option<TurnStart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_line: Option<u64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reported_total: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<usize>,
    pub source_session: String,
    pub call: String,
    pub kind: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<Purpose>,
    pub requested: String,
    pub returned: String,
    pub observed: String,
    pub model: String,
    pub evidence: String,
    pub effort: String,
    pub fingerprint: String,
    pub time: i64,
    pub bytes: Option<i64>,
    pub duration: Option<i64>,
    pub first_token_ms: Option<i64>,
    pub window: String,
    pub exit: Option<i64>,
    pub usage: Usage,
}
/// `scope` is the thread, or empty when `id` is globally unique across threads.
fn key(app: App, scope: &str, kind: &str, id: &str) -> String {
    format!("{}|{scope}|{kind}|{id}", app.label())
}
fn text(v: &V) -> &str {
    v.as_str().unwrap_or_default()
}
fn string(v: &V) -> String {
    text(v)
        .chars()
        .filter(|c| !c.is_control())
        .take(256)
        .collect()
}
fn set(field: &mut String, v: &V) {
    if !text(v).is_empty() {
        *field = string(v)
    }
}
pub(crate) fn project(v: &V) -> String {
    Path::new(text(v))
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .chars()
        .take(120)
        .collect()
}
pub(crate) fn timestamp(v: &V) -> Option<i64> {
    DateTime::parse_from_rfc3339(text(v))
        .ok()
        .map(|t| t.timestamp_millis())
        .or_else(|| v.as_i64())
}
fn content_bytes(v: &V) -> Option<i64> {
    if let Some(s) = v.as_str() {
        return Some(s.len() as i64);
    }
    let mut size = None;
    for b in v.as_array()? {
        if let Some(s) = b["text"].as_str() {
            *size.get_or_insert(0) += s.len() as i64;
        }
    }
    size
}
pub(crate) fn call_kind(name: &str) -> &'static str {
    match name.to_ascii_lowercase().as_str() {
        "exec_command" | "bash" | "run_command" | "shell" | "shell_command" | "powershell" => {
            "Command"
        }
        "read" | "edit" | "write" | "read_file" | "edit_file" | "write_file" | "write_to_file"
        | "apply_patch" => "File tool",
        "view_image" | "image_view" => "Image tool",
        _ => "Tool call",
    }
}
impl Cursor {
    pub fn for_path(app: App, path: &Path) -> Self {
        let mut c = Self::default();
        if app == App::Agy {
            c.thread = path
                .components()
                .next()
                .map(|v| v.as_os_str().to_string_lossy().into_owned())
                .unwrap_or_default()
        }
        if app == App::Claude && path.components().count() >= 4 {
            c.agent = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .trim_start_matches("agent-")
                .into();
        }
        c
    }
    pub fn parse(&mut self, app: App, row: &V, line: &str) -> Vec<Event> {
        if app == App::Claude && row["type"] == "api-request-route" {
            self.provider = string(&row["provider"]);
            return vec![];
        }
        let Some(time) = timestamp(&row["timestamp"]).or_else(|| timestamp(&row["created_at"]))
        else {
            return vec![];
        };
        let mut events = match app {
            App::Codex if codex::copied(self, row) => return vec![],
            App::Codex => codex::parse(self, row),
            App::Claude => claude::parse(self, row),
            App::Agy => agy::parse(self, row),
        };
        if self.thread.is_empty() {
            return vec![];
        }
        for v in [
            &row["window_id"],
            &row["windowId"],
            &row["payload"]["window_id"],
        ] {
            if let Some(id) = v.as_u64() {
                self.window = id.to_string();
            } else {
                set(&mut self.window, v);
            }
        }
        for (i, e) in events.iter_mut().enumerate() {
            e.window = self.window.clone();
            e.app = app.label().into();
            e.thread = self.thread.clone();
            e.parent = self.parent.clone();
            e.project = self.project.clone();
            e.version = self.version.clone();
            e.provider = self.provider.clone();
            e.time = time;
            e.source_line = Some(self.line + 1);
            e.source_type = string(&row["type"]);
            if e.turn.is_empty() {
                e.turn = self.turn.clone();
            }
            if e.turn == self.turn {
                e.root_turn = self.root_turn.clone();
            }
            if e.requested.is_empty() {
                e.requested = self.requested.clone()
            }
            e.effort = self.effort.clone();
            if e.fingerprint.is_empty() {
                e.fingerprint = string(&row["system_fingerprint"])
            }
            if e.model.is_empty() {
                e.model = [&e.returned, &e.observed, &self.model, &e.requested]
                    .into_iter()
                    .find(|s| !s.is_empty())
                    .cloned()
                    .unwrap_or_default();
            }
            if e.key.is_empty() {
                e.key = format!("line:{line}:{i}")
            }
            // Stable server response IDs survive copied histories and different file locations.
            let stable_claude = app == App::Claude
                && (!e.call.is_empty()
                    || (matches!(e.kind.as_str(), "Reply" | "Prompt" | "Attachment" | "Error")
                        && !text(&row["uuid"]).is_empty()));
            let scope = if (e.kind == "Usage" && e.key.starts_with("response:")) || stable_claude {
                ""
            } else {
                &self.thread
            };
            e.key = key(app, scope, &e.kind, &e.key);
        }
        if app == App::Codex && events.iter().any(|e| e.kind == "Turn") {
            self.turn.clear();
            self.turn_start = None;
            self.root_turn.clear();
            self.pending.clear();
            self.last_response.clear();
            self.effort.clear();
        }
        events
    }
}
impl Event {
    fn new(kind: &str, label: &str, key: &str) -> Self {
        Self {
            kind: kind.into(),
            label: label.chars().take(160).collect(),
            key: key.into(),
            ..Self::default()
        }
    }
    fn call(kind: &str, label: &str, id: &str) -> Self {
        let mut e = Self::new(kind, label, id);
        e.call = id.into();
        e
    }
    fn tool(name: &str, id: &str, input: &V) -> Self {
        let mut e = Self::call(call_kind(name), name, id);
        e.purpose = Purpose::of(name, input);
        // The model wrote these arguments. Codex logs them as text, the other apps as JSON.
        e.bytes = match input {
            V::Null => None,
            V::String(text) => Some(text.len() as i64),
            json => Some(json.to_string().len() as i64),
        };
        e
    }
    /// An image inside a tool result. The result's own size covers its text only.
    fn tool_image(call: &str, index: usize, bytes: usize) -> Self {
        let mut e = Self::new("Attachment", "Image block", &format!("{call}:{index}"));
        e.call = call.into();
        e.bytes = Some(bytes as i64);
        e.evidence = "Encoded transcript block".into();
        e
    }
}
