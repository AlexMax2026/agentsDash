//! One set of words for the three agents, since each logs its own. They are for reading only:
//! filters and stored values keep the logged words. README.md lists them for the user.
//!
//! `Notice` is the only table of sentences about computers and what connects them. A state travels as a
//! code, and the computer that shows it makes the sentence, because only it knows how to name itself.
use crate::history::store::DAY;
use chrono::{Local, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Run,
    Read,
    Edit,
    Write,
    Search,
    Start,
    Message,
    Ask,
    Plan,
}

impl Action {
    /// Exact matches only; a connector can use the same names for something else.
    pub(super) fn of(tool: &str) -> Option<Self> {
        Some(match tool {
            "exec" | "exec_command" | "shell" | "shell_command" | "Bash" | "run_command" => {
                Self::Run
            }
            "Read" | "read_file" | "view_file" => Self::Read,
            "apply_patch"
            | "Edit"
            | "MultiEdit"
            | "NotebookEdit"
            | "edit_file"
            | "replace_file_content"
            | "multi_replace_file_content" => Self::Edit,
            "Write" | "write_file" | "write_to_file" => Self::Write,
            "web__run" | "WebSearch" | "search_web" => Self::Search,
            "spawn_agent" | "Agent" | "Task" | "invoke_subagent" => Self::Start,
            "send_message" | "SendMessage" => Self::Message,
            "request_user_input" | "AskUserQuestion" | "ask_question" => Self::Ask,
            "update_plan" | "TodoWrite" | "update_steps" | "update_focus" => Self::Plan,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Run => "Run command",
            Self::Read => "Read file",
            Self::Edit => "Edit file",
            Self::Write => "Write file",
            Self::Search => "Search web",
            Self::Start => "Start subagent",
            Self::Message => "Message agent",
            Self::Ask => "Ask you",
            Self::Plan => "Update plan",
        }
    }

    pub(super) fn noun(self) -> &'static str {
        match self {
            Self::Run => "command",
            Self::Read => "file read",
            Self::Edit => "file edit",
            Self::Write => "file write",
            Self::Search => "web search",
            Self::Start => "subagent",
            Self::Message => "message",
            Self::Ask => "question",
            Self::Plan => "plan update",
        }
    }
}

pub(super) fn action_name(tool: &str) -> &str {
    if let Some(action) = Action::of(tool) {
        return action.name();
    }
    let own = tool
        .strip_prefix("mcp__")
        .and_then(|v| v.split("__").last());
    own.filter(|name| !name.is_empty()).unwrap_or(tool)
}

#[derive(Serialize)]
pub(crate) struct Tool<'a> {
    action: Option<&'static str>,
    name: &'a str,
    noun: Cow<'a, str>,
}
impl<'a> Tool<'a> {
    pub(crate) fn of(tool: &'a str) -> Self {
        let action = Action::of(tool);
        let name = action_name(tool);
        Self {
            action: action.map(Action::name),
            name,
            noun: action.map_or_else(|| format!("{name} call").into(), |v| v.noun().into()),
        }
    }
}

pub(crate) fn status_name(status: &str) -> &str {
    match status {
        "Complete" | "Command · completed" => "Finished",
        "Aborted" => "Stopped",
        "Command · failed" | "Error" => "Failed",
        "Planner response" => "Model response",
        "Output step" => "Tool output",
        "Approved by user" => "You approved",
        "Approved by user · always" => "You approved · always",
        "Rejected by user" => "You rejected",
        "Child thread" => "Subagent",
        "Client request" => "Agent request",
        "Client error" => "Agent error",
        other => other,
    }
}

pub(super) fn count_label(count: usize, singular: &str) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {singular}{s}")
}

pub(crate) const HERE: &str = "the local computer";
pub(crate) const HERE_ALONE: &str = "The local computer";
/// A computer that said nothing for so long can be removed, and no limit waits for it.
pub(crate) const SILENT: i64 = 7 * DAY;

pub(crate) fn clock(at: i64, now: i64) -> String {
    let format = match now.saturating_sub(at) {
        ..=DAY => "%H:%M",
        age if age < SILENT => "%a %H:%M",
        _ => "%-d %b %H:%M",
    };
    written(at, format)
}
pub(crate) fn date(at: i64) -> String {
    written(at, "%-d %b")
}
fn written(at: i64, format: &str) -> String {
    let time = Local.timestamp_millis_opt(at).single();
    time.map(|time| time.format(format).to_string())
        .unwrap_or_default()
}

pub(crate) fn complete(until: i64, behind: Option<&str>, now: i64) -> String {
    let until = format!("Complete until {}", clock(until, now));
    match behind {
        Some(name) => format!("{until} · {name}"),
        None => until,
    }
}

/// Until when an account's usage is known, and who has more of it.
pub(crate) fn waits(until: i64, who: Who, now: i64) -> String {
    let more = if who.here { "read" } else { "sent" };
    let name = who.alone();
    format!("Until {}. {name} has not {more} more.", clock(until, now))
}

/// Why nobody waits for a computer.
pub(crate) fn quiet(who: Who, since: i64) -> String {
    format!("{} has been silent since {}.", who.alone(), date(since))
}
pub(crate) fn gone(who: Who, until: i64) -> String {
    format!(
        "{} was removed. Its history ends {}.",
        who.alone(),
        date(until)
    )
}

/// The computers whose tokens stand beside a limit.
pub(crate) fn unmatched(names: &[&str]) -> String {
    match names {
        [] => "No matching tokens".into(),
        [name] => format!("No matching tokens on {name}"),
        [names @ .., last] => format!("No matching tokens on {} or {last}", names.join(", ")),
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Who<'a> {
    pub name: &'a str,
    pub here: bool,
}
impl<'a> Who<'a> {
    pub fn inside(self) -> &'a str {
        if self.here { HERE } else { self.name }
    }
    pub fn alone(self) -> &'a str {
        if self.here { HERE_ALONE } else { self.name }
    }
}

/// Status notice about a computer; states known only to the resident process arrive as codes.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub(crate) enum Notice {
    Arriving {
        received: i64,
        total: i64,
    },
    Sending {
        received: i64,
        total: i64,
    },
    Importing {
        percent: Option<i64>,
    },
    Returning {
        from: Option<String>,
        percent: Option<i64>,
    },
    Silent {
        since: i64,
        #[serde(default)]
        tried: usize,
    },
    Closed {
        since: i64,
    },
    Stopped {
        since: Option<i64>,
    },
    Denied,
    Blocked,
    Full,
    /// The other version cannot exchange data with this one.
    Update,
    Unknown {
        kinds: i64,
    },
    /// The log reader on that computer is older.
    Older,
    /// Unreadable session days and their known events; `others` are non-session records such as limit readings.
    Damaged {
        events: i64,
        days: i64,
        sessions: i64,
        others: i64,
    },
    Unreadable {
        app: String,
        logs: i64,
        reason: Option<String>,
    },
    Clocks {
        difference: i64,
    },
    Uncounted {
        app: String,
        sessions: i64,
    },
    Removed {
        at: i64,
        until: Option<i64>,
        by: Option<String>,
    },
    Reduced {
        since: i64,
    },
    Idle,
    /// Its history cannot be written due to an unexpected failure.
    Failed,
    Salvaged {
        at: i64,
        kept: i64,
        returned: bool,
    },
    Ahead,
    LeftBehind,
}

fn megabytes(received: i64, total: i64) -> String {
    let digits = if total < 10_000_000 { 1 } else { 0 };
    let size = |bytes: i64| bytes.max(0) as f64 / 1e6;
    format!("{:.digits$} of {:.digits$} MB", size(received), size(total))
}
fn percent(received: i64, total: i64) -> i64 {
    (received.max(0) as f64 / total.max(1) as f64 * 100.).floor() as i64
}
fn progress(percent: Option<i64>) -> String {
    percent
        .map(|percent| format!(", {percent} %"))
        .unwrap_or_default()
}
fn counted(count: i64, singular: &str) -> String {
    count_label(count.max(0) as usize, singular)
}

impl Notice {
    /// Most important first; equal ranks preserve the order of the computers.
    pub fn rank(&self) -> u8 {
        match self {
            Self::Damaged { .. } | Self::LeftBehind => 1,
            Self::Unreadable { .. } => 2,
            Self::Older => 3,
            Self::Unknown { .. } | Self::Update => 4,
            Self::Arriving { .. }
            | Self::Sending { .. }
            | Self::Importing { .. }
            | Self::Returning { .. }
            | Self::Salvaged { .. }
            | Self::Ahead => 5,
            Self::Closed { .. }
            | Self::Stopped { .. }
            | Self::Silent { .. }
            | Self::Idle
            | Self::Denied
            | Self::Blocked
            | Self::Failed
            | Self::Full => 6,
            Self::Clocks { .. } => 7,
            Self::Uncounted { .. } | Self::Removed { .. } | Self::Reduced { .. } => 8,
        }
    }

    /// Where a page shows the short sentence.
    pub fn place(&self) -> &'static str {
        match self {
            Self::Damaged { .. } => "page",
            Self::Older => "total",
            Self::Reduced { .. } => "list",
            _ => "footer",
        }
    }

    pub fn settings(&self) -> Option<&'static str> {
        match self {
            Self::Unreadable { .. } | Self::Uncounted { .. } | Self::Idle => Some("sources"),
            Self::Reduced { .. } => None,
            _ => Some("computers"),
        }
    }

    /// The button beside the long sentence.
    pub fn action(&self, who: Who, now: i64) -> Option<(&'static str, String)> {
        Some(match self {
            Self::Silent { since, .. } if now.saturating_sub(*since) >= SILENT => {
                ("remove", format!("Remove {}...", who.name))
            }
            Self::Denied if who.here => ("network", "Open System Settings".into()),
            Self::Removed { by: Some(_), .. } => ("enter", "Enter a code".into()),
            Self::Blocked => ("firewall", "Let other computers connect".into()),
            Self::Ahead => ("add", "Add a computer".into()),
            Self::Salvaged { .. } => ("seen", "OK".into()),
            _ => return None,
        })
    }

    /// For the footer, its tip and the marks beside numbers. None for what only the settings say.
    pub fn short(&self, who: Who, now: i64) -> Option<String> {
        let name = who.inside();
        let since = |at: i64| clock(at, now);
        Some(match self {
            Self::Arriving { received, total } => {
                format!("{name} is being added: {}", megabytes(*received, *total))
            }
            Self::Importing { percent } if who.here => {
                format!("Reading your logs for the first time{}", progress(*percent))
            }
            Self::Importing { .. } => format!("{name} is still reading its logs"),
            Self::Returning { from, percent } if who.here => {
                let from = from.as_ref().map(|from| format!(" from {from}"));
                format!(
                    "Getting the history of {name} back{}{}",
                    from.unwrap_or_default(),
                    progress(*percent)
                )
            }
            Self::Returning { .. } => format!("{name} is getting its history back"),
            Self::Silent { since: at, .. } => {
                format!("{name} has not answered since {}", since(*at))
            }
            Self::Closed { since: at } => {
                format!("agentsDash is closed on {name} since {}", since(*at))
            }
            Self::Stopped { .. } if who.here => "Collecting is stopped".into(),
            Self::Stopped { since: at } => {
                let since = at.map(|at| format!(" since {}", since(at)));
                format!(
                    "Collecting is stopped on {name}{}",
                    since.unwrap_or_default()
                )
            }
            Self::Blocked => "Neither computer lets the other in".into(),
            Self::Full if who.here => format!("The disk of {name} is full"),
            Self::Full => format!("{name} cannot store: its disk is full"),
            Self::Update => format!("Update agentsDash on {name}"),
            Self::Unknown { .. } if who.here => return None,
            Self::Unknown { .. } => {
                format!("{name} sends records that this version does not know")
            }
            Self::Older if who.here => format!("Update agentsDash on {name}"),
            Self::Older => {
                format!("agentsDash on {name} is older. Some of its details may be missing.")
            }
            Self::Damaged {
                events: 0,
                days: 0,
                others,
                ..
            } => format!(
                "{} of {name} could not be read. Some details may be missing.",
                counted(*others, "record")
            ),
            Self::Damaged {
                events,
                days,
                sessions,
                ..
            } => {
                let what = match events {
                    0 => days_of(*days, *sessions),
                    _ => counted(*events, "event"),
                };
                format!("{what} of {name} could not be read. The totals are too low.")
            }
            Self::Unreadable { app, logs, .. } => {
                format!(
                    "{} of {app} on {name} could not be read",
                    counted(*logs, "log")
                )
            }
            Self::Clocks { difference } => {
                let minutes = (difference.unsigned_abs() as f64 / 60_000.).round() as i64;
                let much = match minutes {
                    0 => counted((difference.unsigned_abs() / 1000) as i64, "second"),
                    _ => counted(minutes, "minute"),
                };
                format!("The clocks of {HERE} and {name} differ by {much}")
            }
            Self::Reduced { since } => format!(
                "Before {} only totals, turns and requests to the model are kept. Single tool calls are gone.",
                written(*since, "%B %Y")
            ),
            Self::Idle => "agentsDash is not collecting".into(),
            Self::Failed => format!("agentsDash on {name} had an unexpected problem"),
            Self::Salvaged { at, .. } => {
                format!("The history file of {name} was damaged on {}", date(*at))
            }
            Self::LeftBehind => {
                "Your prices, marks and evaluations are still in the previous version".into()
            }
            Self::Ahead => {
                format!("{HERE_ALONE} holds records of {name} that {name} may have lost")
            }
            Self::Sending { .. } | Self::Denied | Self::Uncounted { .. } | Self::Removed { .. } => {
                return None;
            }
        })
    }

    /// For Settings.
    pub fn long(&self, who: Who, now: i64) -> String {
        let name = who.inside();
        let said = || self.short(who, now).unwrap_or_default();
        match self {
            Self::Arriving { received, total } => format!(
                "Receiving from {name}, {} %, {}. Its numbers join when it is complete.",
                percent(*received, *total),
                megabytes(*received, *total)
            ),
            Self::Sending { received, total } => {
                format!("Sending to {name}, {} %", percent(*received, *total))
            }
            Self::Importing { percent } if !who.here => format!(
                "{name} reads its logs for the first time{}.",
                progress(*percent)
            ),
            Self::Silent { tried, .. } if *tried > 0 => {
                format!("{}. Tried {}.", said(), addresses(*tried))
            }
            Self::Denied if who.here => {
                "macOS does not let agentsDash use the local network.".into()
            }
            Self::Denied => format!("{name} cannot connect. It can still be reached."),
            Self::Blocked => format!(
                "{}. On Windows choose Let other computers connect. On a Mac allow agentsDash in System Settings.",
                said()
            ),
            Self::Unknown { kinds } => format!(
                "{HERE_ALONE} does not count {} of the data of {name} yet. Update agentsDash on {HERE}.",
                counted(*kinds, "kind")
            ),
            Self::Damaged {
                days,
                sessions,
                others,
                ..
            } if days + others > 0 => {
                let (number, what) = match days {
                    0 => (others, counted(*others, "record")),
                    _ => (days, days_of(*days, *sessions)),
                };
                let (are, them) = match number {
                    1 => ("is", "it"),
                    _ => ("are", "them"),
                };
                format!(
                    "{what} on {name} {are} damaged. It repairs {them} when it finds a good copy."
                )
            }
            Self::Unreadable {
                reason: Some(reason),
                ..
            } => format!("{}: {reason}", said()),
            Self::Uncounted { app, sessions } => format!(
                "{app} on {name} counted {} that {} not here.",
                counted(*sessions, "session"),
                if *sessions == 1 { "is" } else { "are" }
            ),
            Self::Removed {
                at, by: Some(by), ..
            } => format!("Removed on {by}, {}", date(*at)),
            Self::Removed { at, until, .. } => {
                let until = until.map(|until| format!(" History until {}.", date(until)));
                format!(
                    "{name}, removed {}.{}",
                    date(*at),
                    until.unwrap_or_default()
                )
            }
            Self::LeftBehind => crate::history::personal::LEFT_BEHIND.into(),
            Self::Ahead => format!("{}. Connect the two directly once.", said()),
            Self::Salvaged { kept, returned, .. } => {
                let kept = counted(*kept, "record");
                let rest = if *returned {
                    "The rest came back from a copy."
                } else {
                    "The rest comes back from a copy or from the logs."
                };
                format!(
                    "{}. {kept} could be read. {rest} The damaged file is still in the data folder.",
                    said()
                )
            }
            _ => said(),
        }
    }

    pub fn describe(&self, who: Who, now: i64) -> Option<Value> {
        let mut note = json!({"text":self.short(who, now)?,"place":self.place()});
        if let Some(page) = self.settings() {
            note["settings"] = json!(page);
        }
        Some(note)
    }
}
fn days_of(days: i64, sessions: i64) -> String {
    let sessions = match sessions {
        1 => "one session".into(),
        _ => counted(sessions, "session"),
    };
    format!("{} of {sessions}", counted(days, "day"))
}
fn addresses(count: usize) -> String {
    match count {
        1 => "1 address".into(),
        _ => format!("{count} addresses"),
    }
}
