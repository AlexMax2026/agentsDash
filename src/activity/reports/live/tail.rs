//! Facts the store leaves out, read from the end of a transcript on every request and never stored:
//! the name and branch of a session, how its last turn ended, and what its calls are for.
use super::{super::sessions::trail::sensitive, Doing, command::changes};
use crate::activity::adapters::{
    App, Author, agy_arguments, agy_plain_id, author, limited_models,
    reader::{read_line, reader},
    timestamp,
};
use anyhow::Result;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
};

// 64 KB holds everything needed in nine transcripts out of ten. A large result can push it further back.
const WINDOWS: [u64; 3] = [64 << 10, 256 << 10, 2 << 20];

pub(super) struct End {
    pub time: i64,
    pub text: String,
    pub doing: Doing,
}

pub(super) struct Note {
    pub text: String,
    name: String,
    /// It can change something, so the transcript also records when it starts.
    changes: bool,
}

pub(super) struct Retry {
    pub time: i64,
    pub attempt: i64,
    pub limit: i64,
}

/// How much of a subscription is used, as the provider reported it with the last reply.
#[derive(serde::Serialize)]
pub(in crate::activity::reports) struct Limit {
    pub time: i64,
    pub used: f64,
    pub minutes: i64,
    pub resets: Option<i64>,
}

#[derive(Default)]
pub(super) struct Tail {
    pub title: String,
    pub branch: String,
    pub version: String,
    pub end: Option<End>,
    pub calls: HashMap<String, Note>,
    pub started: HashSet<String>,
    pub background: HashSet<String>,
    pub retry: Option<Retry>,
    /// By the models that they are for. The name is empty when they cover every model.
    pub limits: BTreeMap<String, Vec<Limit>>,
    /// Last Antigravity step and start time, unless a final answer ended the turn.
    pub agy_last: Option<(u64, i64)>,
    error: Option<(String, String)>,
    /// At least one row says what the session is doing.
    settled: bool,
}

// Only terminal API errors can stop a turn for a limit. A normal reply may discuss
// limits, and a usage sample can be full while a different model still works.
fn failure(code: &str, message: &str) -> Doing {
    let message = message.to_ascii_lowercase();
    if matches!(
        code,
        "rate_limit" | "usage_limit_reached" | "usage_limit_exceeded" | "usageLimitExceeded"
    ) || message.contains("usage limit")
        || message.contains("you've hit your limit")
        || message.contains("quota exceeded")
    {
        Doing::Limit
    } else {
        Doing::Error
    }
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

/// The first line that says something, without its markup. Empty when it may hold a secret.
pub(super) fn line(text: &str) -> String {
    let Some(line) = text
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches(['#', '*', '>', '-', '•', '`', ' '])
        })
        .find(|l| l.chars().any(char::is_alphanumeric))
    else {
        return String::new();
    };
    if sensitive(line) {
        return String::new();
    }
    line.replace("**", "")
        .chars()
        .filter(|c| !c.is_control() && *c != '`')
        .take(160)
        .collect()
}

fn file_name(path: &str) -> String {
    line(path.rsplit(['/', '\\']).next().unwrap_or_default())
}

/// What a call is for, in the words of the agent where it gave any.
pub(super) fn words(tool: &str, input: &Value) -> String {
    match (tool, input) {
        ("AskUserQuestion" | "ask_question", _) => line(text(&input["questions"][0]["question"])),
        ("ExitPlanMode" | "exit_plan_mode", _) => "The plan is ready to review".into(),
        // Codex passes JSON text, or a script.
        (_, Value::String(code)) => {
            serde_json::from_str(code).map_or_else(|_| script(code), |v| purpose(&v))
        }
        _ => purpose(input),
    }
}

fn purpose(input: &Value) -> String {
    let find = |keys: &[&str]| {
        keys.iter()
            .map(|k| text(&input[*k]))
            .find(|s| !s.is_empty())
            .unwrap_or_default()
    };
    let words = find(&[
        "description",
        "title",
        "summary",
        "action_summary",
        "toolSummary",
        "Role",
        "focus",
    ]);
    if !words.is_empty() {
        return line(words);
    }
    let path = find(&["file_path", "notebook_path", "path", "Path", "TargetFile"]);
    if !path.is_empty() {
        return file_name(path);
    }
    let name = find(&["task_name", "skill"]);
    if !name.is_empty() {
        return line(&name.replace('_', " "));
    }
    if let Ok(url) = url::Url::parse(find(&["url"])) {
        return url.host_str().unwrap_or_default().into();
    }
    let words = find(&["pattern", "query"]);
    if !words.is_empty() {
        return line(words);
    }
    line(gist(find(&["command", "cmd", "CommandLine", "action"])))
}

/// A command often starts with a folder, variables or shell options. What it runs comes after them.
fn gist(command: &str) -> &str {
    let mut rest = command.trim_start();
    while let Some(end) = rest.find([';', '&', '\n']) {
        let (first, next) = rest.split_at(end);
        let next = next.trim_start_matches([';', '&', '\n', ' ']);
        let program = first.split_whitespace().next().unwrap_or_default();
        let sets = matches!(program, "cd" | "export" | "set" | "setopt" | "source" | ".")
            || first.split_whitespace().all(|word| word.contains('='))
            || program.contains("=$(") && first.trim_end().ends_with(')');
        if !sets || next.is_empty() {
            break;
        }
        rest = next;
    }
    rest
}

/// Codex runs commands from a short script. Show the command, not the code around it.
fn script(code: &str) -> String {
    for mark in ["*** Update File: ", "*** Add File: ", "*** Delete File: "] {
        if let Some((_, rest)) = code.split_once(mark) {
            return file_name(rest.split(['\n', '\\']).next().unwrap_or_default());
        }
    }
    if code.contains("write_stdin") {
        return "Wait for a running command".into();
    }
    let start = code
        .split_once("cmd:")
        .or_else(|| code.split_once(")("))
        .map_or("", |(_, rest)| rest.trim_start());
    let Some(quote) = start.chars().next().filter(|c| "\"'`".contains(*c)) else {
        return String::new();
    };
    let mut escaped = false;
    let command: String = start[1..]
        .chars()
        .take_while(|&c| {
            let closes = c == quote && !escaped;
            escaped = c == '\\' && !escaped;
            !closes
        })
        .collect();
    line(gist(&command.replace("\\n", "\n").replace('\\', "")))
}

/// Read the last rows before `size`, the part of the file that is already indexed.
pub(super) fn read(path: &Path, app: App, size: u64, titled: bool) -> Result<Tail> {
    let mut file = File::open(path)?;
    let mut tail = Tail::default();
    for window in WINDOWS {
        let start = size.saturating_sub(window);
        let mut data = Vec::new();
        file.seek(SeekFrom::Start(start))?;
        (&mut file).take(size - start).read_to_end(&mut data)?;
        let mut lines = data.split(|b| *b == b'\n');
        if start > 0 {
            lines.next();
        }
        tail = Tail::default();
        for line in lines {
            if let Ok(row) = serde_json::from_slice(line) {
                tail.add(app, &row);
            }
        }
        // Older transcripts have no title at all, so stop looking for one early.
        let named = !titled || !tail.title.is_empty() || window >= WINDOWS[1];
        if start == 0 || tail.settled && named {
            break;
        }
    }
    Ok(tail)
}

/// The first row of a Codex transcript names the branch and, for a subagent, its task.
pub(super) fn head(path: &Path) -> Result<(String, String)> {
    let mut row = Vec::new();
    let packed = path.extension().is_some_and(|v| v == "zst");
    read_line(&mut reader(File::open(path)?, packed, 0)?, &mut row)?;
    let row: Value = serde_json::from_slice(&row)?;
    let meta = &row["payload"];
    let task = text(&meta["agent_path"]).rsplit('/').next().unwrap_or("");
    Ok((
        line(text(&meta["git"]["branch"])),
        line(&task.replace('_', " ")),
    ))
}

/// Claude Code describes each subagent in a small file next to its transcript: its task, and
/// whether it is finished.
pub(super) fn subagent(path: &Path) -> Result<(String, bool)> {
    let file = File::open(path.with_extension("meta.json"))?;
    let mut data = Vec::new();
    file.take(1 << 20).read_to_end(&mut data)?;
    let meta: Value = serde_json::from_slice(&data)?;
    Ok((line(text(&meta["description"])), meta["finished"] == true))
}

/// Codex keeps the names of its sessions in one list. The last row of a session is its current name.
pub(crate) fn codex_names(path: &Path) -> Result<HashMap<String, String>> {
    let mut names = HashMap::new();
    for row in BufReader::new(File::open(path)?.take(16 << 20)).lines() {
        if let Ok(row) = serde_json::from_str::<Value>(&row?) {
            names.insert(text(&row["id"]).into(), title(&row["thread_name"]));
        }
    }
    Ok(names)
}

// The user can see and change this name, so it stays readable even if it mentions a password.
fn title(name: &Value) -> String {
    let chars = text(name).chars().filter(|c| !c.is_control());
    chars.take(120).collect()
}

impl Tail {
    /// What is known about a call. Of two calls of agy with the same number, the last one is meant.
    pub(super) fn call(&self, id: &str) -> Option<&Note> {
        match agy_plain_id(id) {
            Some(plain) => self.calls.get(&plain),
            None => self.calls.get(id),
        }
    }

    /// The transcript would show that this call started, and it does not. `logged` says that this
    /// version of Claude Code records starts at all.
    pub(super) fn held(&self, id: &str, logged: bool) -> bool {
        let Some(note) = self.calls.get(id) else {
            return false;
        };
        // Tools of a connector differ, so an earlier start of the same tool has to vouch for it.
        let seen = || {
            let mut same = self.calls.iter().filter(|(_, n)| n.name == note.name);
            note.name.starts_with("mcp__") && same.any(|(id, _)| self.started.contains(id))
        };
        logged && !self.started.contains(id) && (note.changes || seen())
    }

    fn add(&mut self, app: App, row: &Value) {
        let time = timestamp(&row["timestamp"])
            .or_else(|| timestamp(&row["created_at"]))
            .unwrap_or_default();
        match app {
            App::Claude => self.claude(row, time),
            App::Codex => self.codex(row, time),
            App::Agy => self.agy(row, time),
        }
    }

    fn finish(&mut self, time: i64, said: &str, doing: Doing) {
        // A reply takes several rows, and only one of them has the text.
        let text = match line(said) {
            text if text.is_empty() => self.end.take().map(|e| e.text).unwrap_or_default(),
            text => text,
        };
        self.end = Some(End { time, text, doing });
        self.settled = true;
    }

    fn note(&mut self, id: &str, name: &str, text: String) {
        let note = Note {
            text,
            name: name.into(),
            changes: false,
        };
        self.calls.insert(id.into(), note);
    }

    fn resume(&mut self) {
        self.end = None;
        self.settled = true;
    }

    fn claude(&mut self, row: &Value, time: i64) {
        for (field, value) in [
            (&mut self.branch, &row["gitBranch"]),
            (&mut self.version, &row["version"]),
        ] {
            if !text(value).is_empty() {
                *field = line(text(value));
            }
        }
        let message = &row["message"];
        let blocks = || message["content"].as_array().into_iter().flatten();
        match text(&row["type"]) {
            "custom-title" => self.title = title(&row["customTitle"]),
            "call-started" => {
                self.started.insert(text(&row["toolUseId"]).into());
            }
            "api-request" => self.resume(),
            "system" if row["subtype"] == "api_error" => {
                self.retry = Some(Retry {
                    time,
                    attempt: row["retryAttempt"].as_i64().unwrap_or_default(),
                    limit: row["maxRetries"].as_i64().unwrap_or_default(),
                });
            }
            "assistant" => {
                let mut said = String::new();
                for block in blocks() {
                    match text(&block["type"]) {
                        "text" => said.push_str(text(&block["text"])),
                        "tool_use" => {
                            let input = &block["input"];
                            let name = text(&block["name"]);
                            if name == "TaskStop" {
                                self.background.remove(text(&input["task_id"]));
                            }
                            let note = Note {
                                text: words(name, input),
                                name: name.into(),
                                changes: match name {
                                    "Edit" | "Write" | "NotebookEdit" => true,
                                    "Bash" => changes(text(&input["command"])),
                                    _ => false,
                                },
                            };
                            self.calls.insert(text(&block["id"]).into(), note);
                        }
                        _ => {}
                    }
                }
                let stop = text(&message["stop_reason"]);
                if row["isApiErrorMessage"] == true {
                    self.finish(time, &said, failure(text(&row["error"]), &said));
                } else if !matches!(stop, "" | "tool_use" | "pause_turn") {
                    self.finish(time, &said, Doing::Done);
                } else {
                    self.resume();
                }
            }
            "user" => {
                if row["isCompactSummary"] == true || row["isVisibleInTranscriptOnly"] == true {
                    return;
                }
                if blocks().any(|b| b["type"] == "tool_result") {
                    let task = text(&row["toolUseResult"]["backgroundTaskId"]);
                    if !task.is_empty() {
                        self.background.insert(task.into());
                    }
                    return self.resume();
                }
                match author(App::Claude, row) {
                    Author::Stop => {
                        self.end = None;
                        self.finish(time, "You stopped this turn.", Doing::Done);
                    }
                    Author::Local => {}
                    // The model answers every other row. Rows it only gets later are marked meta.
                    Author::Person | Author::Agent => {
                        let said = message["content"].as_str().unwrap_or_default();
                        if let Some((id, _)) = said
                            .split_once("<task-id>")
                            .and_then(|(_, rest)| rest.split_once("</task-id>"))
                            && said.contains("<status>")
                        {
                            self.background.remove(id);
                        }
                        if row["isMeta"] != true {
                            self.resume();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn codex(&mut self, row: &Value, time: i64) {
        let p = &row["payload"];
        match (text(&row["type"]), text(&p["type"])) {
            ("response_item", "function_call" | "custom_tool_call") => {
                let input = ["input", "arguments"].map(|key| &p[key]);
                let input = input.into_iter().find(|v| v.is_string());
                let words = words("", input.unwrap_or(&Value::Null));
                self.note(text(&p["call_id"]), text(&p["name"]), words);
                self.settled = true;
            }
            ("event_msg", "task_started") => {
                self.error = None;
                self.resume();
            }
            ("event_msg", "error") => {
                self.error = Some((
                    text(&p["codex_error_info"]).into(),
                    text(&p["message"]).into(),
                ));
            }
            ("event_msg", "task_complete") => {
                self.end = None;
                let error = &p["error"];
                let before = self.error.take();
                if error.is_null() && before.is_none() {
                    self.finish(time, text(&p["last_agent_message"]), Doing::Done);
                } else {
                    let (code, message) = before.unwrap_or_default();
                    let code = error["codex_error_info"].as_str().unwrap_or(&code);
                    let said = match text(&error["message"]) {
                        "" => &message,
                        value => value,
                    };
                    self.finish(time, said, failure(code, said));
                }
            }
            ("event_msg", "turn_aborted") => {
                self.end = None;
                self.finish(time, "You stopped this turn.", Doing::Done);
            }
            ("event_msg", "token_count") => {
                let all = &p["rate_limits"];
                let limits = ["primary", "secondary"].map(|name| {
                    let limit = &all[name];
                    Some(Limit {
                        time,
                        used: limit["used_percent"].as_f64()?,
                        minutes: limit["window_minutes"].as_i64().unwrap_or_default(),
                        resets: limit["resets_at"].as_i64().map(|s| s * 1000),
                    })
                });
                // Some replies report nothing. The last known limits stay.
                if limits.iter().any(Option::is_some) {
                    let limits = limits.into_iter().flatten().collect();
                    self.limits.insert(limited_models(all).into(), limits);
                }
            }
            _ => {}
        }
    }

    fn agy(&mut self, row: &Value, time: i64) {
        self.agy_last = row["step_index"]
            .as_u64()
            .filter(|_| time > 0)
            .map(|step| (step, time));
        match text(&row["type"]) {
            "USER_INPUT" => self.resume(),
            // Only the answer before it says what the open calls are for.
            "GENERIC" => self.end = None,
            "PLANNER_RESPONSE" => {
                let calls = row["tool_calls"].as_array().filter(|c| !c.is_empty());
                if calls.is_none() {
                    self.agy_last = None;
                    self.finish(time, text(&row["content"]), Doing::Done);
                    return;
                }
                let step = row["step_index"].as_u64().unwrap_or_default();
                for (i, call) in calls.into_iter().flatten().enumerate() {
                    let id = match text(&call["id"]) {
                        "" => format!("step-{step}/tool-{i}"),
                        id => id.into(),
                    };
                    let name = text(&call["name"]);
                    self.note(&id, name, words(name, &agy_arguments(&call["args"])));
                }
                self.resume();
            }
            _ => {}
        }
    }
}
