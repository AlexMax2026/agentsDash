//! What one session did, step by step, from its stored events in time order.
use super::{super::metrics::is_tool, work::Work};
use crate::{
    activity::adapters::{App, Author},
    history::facts::events::Extra,
};
use std::{collections::HashMap, sync::Arc};

// A queued message reaches the model together with the last tool result, not after a pause.
const JOINS: i64 = 60_000;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mark {
    /// Something to work on. True when a person wrote it.
    Prompt(bool),
    /// A person wrote it for the running turn, which gets it with its next result.
    Queued,
    Request,
    /// The first row of an answer. Codex has no such row.
    Answer,
    Reply,
    Call(usize),
    Result(bool),
    /// A command or tool failed inside a call that still runs.
    Failure,
    Approval,
    Decision,
    Settings,
    End,
}

impl Mark {
    pub(super) fn of(
        app: App,
        kind: &str,
        label: &str,
        tool: impl FnOnce() -> usize,
    ) -> Option<Self> {
        Some(match kind {
            "Prompt" => Self::Prompt(true),
            "Request" => Self::Request,
            // Codex reports usage on its own, often while the tool already runs.
            "Usage" if app == App::Codex => return None,
            "Usage" => Self::Answer,
            "Reply" => Self::Reply,
            "Tool result" => Self::Result(label == "Error"),
            "Execution" if matches!(label, "Command · failed" | "Error") => Self::Failure,
            "Approval" => Self::Approval,
            "Decision" => Self::Decision,
            "Context" => Self::Settings,
            "Turn" => Self::End,
            // Codex ends the turn in a row of its own after an error.
            "Error" if app != App::Codex => Self::End,
            kind if is_tool(kind) => Self::Call(tool()),
            _ => return None,
        })
    }

    /// The mark of a prompt. Clients call every text in the user's place a prompt.
    pub(super) fn prompt(author: Author) -> Option<Self> {
        match author {
            Author::Person => Some(Self::Prompt(true)),
            Author::Agent => Some(Self::Prompt(false)),
            Author::Local => None,
            Author::Stop => Some(Self::End),
        }
    }
}

/// The transcript of an event and the position of its row there. Of another computer only the order of
/// the rows is known, and the path is empty.
#[derive(Clone)]
pub(super) struct Row {
    pub path: Arc<str>,
    pub pos: i64,
    pub hint: Hint,
}
impl PartialEq for Row {
    fn eq(&self, other: &Self) -> bool {
        (&self.path, self.pos) == (&other.path, other.pos)
    }
}
/// What the reader of the logs kept of the row about this one event.
#[derive(Clone, Copy, Default)]
pub(super) struct Hint {
    pub kept: Extra,
    /// The time that `kept` divides for agy, which logs one moment for a whole answer. 0 when unknown.
    pub span: i64,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum What {
    Thinking,
    Text,
    Call(usize),
}
pub(super) struct Part {
    pub what: What,
    pub end: i64,
    /// When the model began to write it. None if it only follows the part before.
    pub from: Option<i64>,
    pub row: Row,
}
/// From the moment the model had its input to the end of its reply.
pub(super) struct Reply {
    pub start: i64,
    pub end: i64,
    pub model: usize,
    pub parts: Vec<Part>,
    /// Nothing tells how it divides.
    pub whole: bool,
}
pub(super) struct Call {
    pub id: String,
    pub tool: usize,
    pub start: i64,
    pub end: Option<i64>,
    /// Whether it failed. None while nothing says so.
    pub failed: Option<bool>,
    pub asked: Option<i64>,
    pub row: Row,
    pub work: Work,
    /// The model wrote a change to a file, not only a command.
    pub edits: bool,
    /// The program that a command runs, as the number of its name.
    pub program: Option<usize>,
    /// What it is for. Only the calls that someone may point at have words.
    pub words: String,
}
#[derive(Clone, Copy)]
pub(super) struct Turn {
    pub start: i64,
    pub end: Option<i64>,
}

#[derive(Default)]
pub(super) struct Track {
    pub replies: Vec<Reply>,
    pub calls: Vec<Call>,
    pub turns: Vec<Turn>,
    /// What a person wrote, as far as it is known.
    pub prompts: Vec<(i64, String)>,
    pub last: i64,
    codex: bool,
    since: Option<i64>,
    /// The request for the input since then is on its way.
    requested: bool,
    replying: bool,
    steered: Option<i64>,
    open: HashMap<String, usize>,
}

impl Track {
    pub(super) fn new(app: App) -> Self {
        Self {
            codex: app == App::Codex,
            ..Self::default()
        }
    }

    pub(super) fn turn(&self) -> Option<&Turn> {
        self.turns.last().filter(|t| t.end.is_none())
    }

    /// The first turn that a time axis from `start` on has to show: the one that ran then, or had
    /// ended before.
    pub(super) fn first(&self, start: i64) -> usize {
        let later = self.turns.partition_point(|t| t.start <= start);
        later.saturating_sub(1)
    }

    /// The call to report while a turn runs. An approval comes first. Otherwise the oldest open
    /// call holds up the rest, since later ones may only be queued behind it.
    pub(super) fn open(&self) -> Option<&Call> {
        // Calls of one reply can start in the same millisecond. Then the first one counts.
        let first = self.open.values().copied().min_by_key(|&i| {
            let call = &self.calls[i];
            (call.asked.is_none(), call.start, i)
        });
        first.map(|i| &self.calls[i])
    }

    /// When the model got the input it is working on now.
    pub(super) fn waiting(&self) -> i64 {
        self.since
            .or_else(|| Some(self.replies.last().filter(|_| self.replying)?.start))
            .unwrap_or(self.last)
    }

    fn begin(&mut self, ts: i64) {
        self.close(self.last);
        self.turns.push(Turn {
            start: ts,
            end: None,
        });
        self.wait(ts);
    }

    /// The model has to answer what arrived at this moment.
    fn wait(&mut self, ts: i64) {
        self.since = Some(ts);
        self.requested = false;
        self.replying = false;
    }

    /// End the running turn. A call without a result ends with it.
    pub(super) fn close(&mut self, ts: i64) {
        if let Some(turn) = self.turns.last_mut().filter(|t| t.end.is_none()) {
            turn.end = Some(ts.max(turn.start));
        }
        self.drop_calls(i64::MAX, ts);
        self.since = None;
        self.replying = false;
        self.steered = None;
    }

    fn drop_calls(&mut self, before: i64, ts: i64) {
        let calls = &mut self.calls;
        self.open.retain(|_, &mut i| {
            let call = &mut calls[i];
            let keep = call.start >= before;
            if !keep {
                call.end = Some(ts.max(call.start));
            }
            keep
        });
    }

    pub(super) fn add(&mut self, ts: i64, row: &Row, mark: Mark, id: &str, model: usize) {
        let running = self.turn().is_some();
        let soon = ts - self.last < JOINS;
        match mark {
            Mark::Prompt(person) => {
                if person {
                    self.prompts.push((ts, String::new()));
                }
                let input = self.since.is_some() && self.open.is_empty();
                if running && (self.codex || input && soon) {
                    self.steered = Some(ts);
                    self.since.get_or_insert(ts);
                } else {
                    self.begin(ts);
                }
            }
            Mark::Queued => self.prompts.push((ts, String::new())),
            // Codex writes its settings at the start of each turn.
            Mark::Settings if !running => self.begin(ts),
            Mark::Settings => {}
            Mark::Request => {
                // A hook or another agent can start a turn without a prompt.
                if !running || !soon && self.since.is_none() && self.open.is_empty() {
                    self.begin(ts);
                }
                self.drop_calls(ts, self.last);
                // The first request sends the input. More of them only try again.
                if self.since.is_none() || !self.requested {
                    self.wait(ts);
                    self.requested = true;
                }
            }
            Mark::Answer | Mark::Reply | Mark::Call(_) => {
                if !running {
                    // Codex can log an item late, after its turn ended.
                    if self.codex && !self.turns.is_empty() {
                        return;
                    }
                    self.begin(ts);
                    self.since = None;
                }
                // The model only answers once every earlier call has a result.
                if let Some(steered) = self.steered.take() {
                    self.drop_calls(steered, steered);
                }
                let since = self.since.take();
                let start = match mark {
                    Mark::Answer => Some(since.unwrap_or(ts)),
                    _ if self.codex => since,
                    // A quick call can have its result while the model still writes the next one.
                    _ => None,
                };
                if let Some(start) = start {
                    self.replies.push(Reply {
                        start,
                        end: ts.max(start),
                        model,
                        parts: Vec::new(),
                        whole: false,
                    });
                    self.replying = true;
                } else if !self.codex {
                    let turn = self.turns.last().map_or(ts, |t| t.start);
                    self.replying = self.replies.last().is_some_and(|r| r.start >= turn);
                }
                let mut what = match mark {
                    Mark::Answer => What::Thinking,
                    _ => What::Text,
                };
                if let Mark::Call(tool) = mark
                    && !id.is_empty()
                    && !self.open.contains_key(id)
                {
                    what = What::Call(self.calls.len());
                    self.open.insert(id.into(), self.calls.len());
                    self.calls.push(Call {
                        id: id.into(),
                        tool,
                        start: ts,
                        end: None,
                        failed: None,
                        asked: None,
                        row: row.clone(),
                        work: Work::Run,
                        edits: false,
                        program: None,
                        words: String::new(),
                    });
                }
                if self.replying
                    && let Some(reply) = self.replies.last_mut()
                {
                    reply.end = reply.end.max(ts);
                    // The first row of an answer only stands for thinking if it holds nothing else.
                    let alone = |p: &Part| p.what != What::Thinking || p.row != *row;
                    reply.parts.retain(alone);
                    reply.parts.push(Part {
                        what,
                        end: ts,
                        from: None,
                        row: row.clone(),
                    });
                }
            }
            Mark::Result(failed) => {
                if let Some(i) = self.open.remove(id) {
                    let call = &mut self.calls[i];
                    call.end = Some(ts.max(call.start));
                    call.failed = Some(failed || call.failed == Some(true));
                }
                // The window of loaded events can open in the middle of a turn.
                if self.turns.is_empty() {
                    self.begin(ts);
                }
                if self.open.is_empty() && self.turn().is_some() {
                    self.wait(ts);
                }
            }
            // What a script runs has an ID of its own. With several open calls it could be in any of
            // them.
            Mark::Failure => {
                let mut open = self.open.values();
                let only = open.next().filter(|_| open.next().is_none());
                if let Some(&i) = self.open.get(id).or(only) {
                    self.calls[i].failed = Some(true);
                }
            }
            Mark::Approval | Mark::Decision => {
                if let Some(&i) = self.open.get(id) {
                    self.calls[i].asked = (mark == Mark::Approval).then_some(ts);
                }
            }
            Mark::End => self.close(ts),
        }
        self.last = self.last.max(ts);
    }
}
