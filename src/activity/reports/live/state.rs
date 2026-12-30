//! What each session needs from the user, whether its step takes too long, and the words for it.
//! Judged once, at the moment of the report, so that the pages, the menu bar and the island agree.
use super::{
    super::words::{Action, action_name, count_label},
    Doing, Step,
    record::Step as Told,
    together::Now,
    usage::Levels,
    waits::{WAITS, Wait},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// A log can record the start of a call a little late. After that, the call waits for approval.
const HELD: i64 = 60_000;
/// A session that finished turns quiet after this.
pub(super) const QUIET: i64 = 45 * 60_000;
/// Commands that a turn left running count as work for this long. A server can run for days, but a
/// build is worth waiting for.
const LEFT: i64 = 5 * 60_000;

#[derive(Default)]
pub struct Known {
    /// None until the past week was measured. Then nothing says what is late.
    pub usual: Option<Usual>,
    /// The step of each session that the user marked as done, by `app/thread`.
    pub marks: BTreeMap<String, i64>,
    /// The sessions of every computer, from the resident process. None when nobody answers.
    pub now: Option<Now>,
}

/// What `live` compares with, as `live-usual` measured it, by `app|name` of a tool or model.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Usual {
    /// 50, 95 and 99 % of the steps took less than this.
    steps: HashMap<String, [i64; 3]>,
    /// Nothing shows for this long in half of the answers.
    thinking: HashMap<String, i64>,
    compactions: HashMap<String, i64>,
    /// The share of each kind of waiting. None without a history.
    pub(super) waits: Option<[f64; WAITS]>,
    /// By the minutes of the time axis.
    usage: HashMap<i64, Levels>,
}
impl Usual {
    fn step(&self, app: &str, name: &str) -> Option<[i64; 3]> {
        self.steps.get(&format!("{app}|{name}")).copied()
    }
    pub(super) fn thinking(&self, app: &str, model: &str) -> Option<i64> {
        self.thinking.get(&format!("{app}|{model}")).copied()
    }
    pub(super) fn levels(&self, minutes: i64) -> Option<&Levels> {
        self.usage.get(&minutes)
    }
    /// They come from other prices than those of the report.
    pub fn forget_dollars(&mut self) {
        for levels in self.usage.values_mut() {
            levels.usd = None;
        }
    }
    /// The context at which conversations of this model were compacted.
    pub(super) fn compaction(&self, app: &str, model: &str) -> Option<i64> {
        self.compactions.get(&format!("{app}|{model}")).copied()
    }
}

/// The moment of a report. Nothing is known about the time between `seen` and `now`.
#[derive(Clone, Copy)]
pub(super) struct Clock {
    pub now: i64,
    pub seen: i64,
}
impl Clock {
    pub(super) fn stale(self) -> bool {
        self.now - self.seen > 15_000
    }
}

/// In the order of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Group {
    #[default]
    Needs,
    Yours,
    Working,
    Quiet,
}
impl Group {
    /// What the page calls it, and what is said of a session of which nothing else is known.
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Needs => "Attention",
            Self::Yours => "Ready for input",
            Self::Working => "Working",
            Self::Quiet => "Quiet",
        }
    }
    /// The phase that stands for the whole group. The apps know a closed set of them.
    pub(super) fn phase(self) -> Phase {
        match self {
            Self::Needs => Phase::Question,
            Self::Working => Phase::Model,
            Self::Yours | Self::Quiet => Phase::Done,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Phase {
    Model,
    Tool,
    Agents,
    Background,
    Done,
    Stalled,
    #[default]
    Error,
    Limit,
    Question,
    Approval,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct State {
    pub group: Group,
    phase: Phase,
    pub since: i64,
    pub label: String,
    pub summary: String,
    tool: String,
    /// The subagent this is about. Empty for the session itself.
    pub subagent: String,
    /// Subagents or commands that still run.
    count: usize,
    /// Attempt and limit of a request that the API refused.
    retry: Option<[i64; 2]>,
    /// The log says so itself. Otherwise a missing start row suggests it.
    logged: bool,
    /// It would be somewhere else without the mark of the user, which can be about a subagent.
    marked: bool,
    pub slow: bool,
    usual: Option<[i64; 3]>,
    /// The step is slow after the first time and stalled after the second. None when it cannot be late.
    late: Option<[i64; 2]>,
    #[serde(skip)]
    detail: String,
    /// What the model works on when no call came before.
    #[serde(skip)]
    input: &'static str,
}

pub(super) struct Facts<'a> {
    pub app: &'a str,
    pub model: &'a str,
    pub step: &'a Step,
}

pub(super) struct Session<'a> {
    pub facts: Facts<'a>,
    /// A person started the last turn.
    pub prompted: bool,
    pub background: usize,
    pub retry: Option<[i64; 2]>,
    pub running: Vec<(&'a str, State)>,
}

/// The label of a session whose computer has been silent for a minute.
pub(super) const EXPIRED: &str = "Last reported";

/// What the end of the last turn says about a session.
pub(crate) fn ended(outcome: u8) -> &'static str {
    match outcome {
        1 => "Finished",
        2 => "Stopped",
        3 => "Ended in error",
        _ => "Last active",
    }
}

impl Step {
    /// It waits for approval, though nothing says so but a start that is missing.
    pub(super) fn is_held(&self, seen: i64) -> bool {
        self.held && seen - self.since >= HELD
    }
}

impl State {
    pub(super) fn subagent(facts: &Facts, clock: Clock, usual: Option<&Usual>) -> Self {
        Self::judge(facts, "its task", clock, usual).worded()
    }

    /// The session itself, whatever its subagents run into.
    fn own(s: &Session, clock: Clock, usual: Option<&Usual>) -> Self {
        let step = s.facts.step;
        let input = if s.prompted {
            "your prompt"
        } else {
            "an update"
        };
        let mut state = Self::judge(&s.facts, input, clock, usual);
        if state.phase == Phase::Model {
            state.retry = s.retry;
        }
        if !s.running.is_empty() && matches!(step.doing, Doing::Done | Doing::Agents) {
            let names = s.running.iter().map(|(name, _)| *name);
            let names: Vec<_> = names.filter(|name| !name.is_empty()).collect();
            state = Self {
                group: Group::Working,
                phase: Phase::Agents,
                since: step.since,
                count: s.running.len(),
                detail: names.join(", "),
                ..Self::default()
            };
        } else if step.doing == Doing::Done && s.background > 0 && clock.now - step.since < LEFT {
            state.group = Group::Working;
            state.phase = Phase::Background;
            state.count = s.background;
        }
        state.worded()
    }

    /// The session with its subagents, and the session itself where one of them speaks for it.
    pub(super) fn session(
        s: Session,
        clock: Clock,
        usual: Option<&Usual>,
        mark: Option<i64>,
    ) -> (Self, Option<Self>) {
        let own = Self::own(&s, clock, usual);
        let mut state = own.clone();
        let mut hidden = false;
        // One stuck subagent holds up its session.
        for (name, other) in s.running {
            if other.urgency() <= state.urgency() {
                continue;
            }
            if mark == Some(other.since) {
                hidden = true;
                continue;
            }
            let subagent = if name.is_empty() { "Subagent" } else { name };
            state = Self {
                summary: format!("{subagent}: {}", other.summary),
                subagent: subagent.into(),
                ..other
            };
        }
        let idle = state.phase == Phase::Done && clock.now - state.since >= QUIET;
        let done = !idle && mark == Some(state.since);
        if idle || done {
            state.group = Group::Quiet;
        }
        state.marked = done || hidden;
        let own = (!state.subagent.is_empty()).then_some(own);
        (state, own)
    }

    /// Without the words, which stay on this computer.
    pub(super) fn step(&self) -> Told {
        Told {
            group: Some(self.group),
            phase: Some(self.phase),
            since: self.since,
            label: self.label.clone(),
            tool: self.tool.clone(),
            subagent: self.subagent.clone(),
            count: self.count,
            retry: self.retry,
            logged: self.logged,
            marked: self.marked,
            slow: self.slow,
            usual: self.usual,
            late: self.late,
            unknown: false,
        }
    }
    pub(super) fn told(step: &Told) -> Self {
        let group = step.group.unwrap_or(Group::Working);
        Self {
            group,
            phase: step.phase.unwrap_or(group.phase()),
            since: step.since,
            label: step.label.clone(),
            tool: step.tool.clone(),
            subagent: step.subagent.clone(),
            count: step.count,
            retry: step.retry,
            logged: step.logged,
            marked: step.marked,
            slow: step.slow,
            usual: step.usual,
            late: step.late,
            ..Self::default()
        }
    }

    /// A session of which nobody says what it does now, from its last event. `outcome` is that of the
    /// store.
    pub(super) fn ended(outcome: u8, since: i64) -> Self {
        Self {
            group: Group::Quiet,
            phase: if outcome == 3 {
                Phase::Error
            } else {
                Phase::Done
            },
            since,
            label: ended(outcome).into(),
            ..Self::default()
        }
    }
    /// What it does as one step, for the time axis. A subagent that speaks for the session says
    /// nothing about the session itself.
    pub(super) fn doing(&self) -> Option<Step> {
        if !self.subagent.is_empty() {
            return None;
        }
        Some(Step {
            doing: match self.phase {
                Phase::Stalled if !self.tool.is_empty() => Doing::Tool,
                Phase::Model | Phase::Stalled => Doing::Model,
                Phase::Tool => Doing::Tool,
                Phase::Agents => Doing::Agents,
                Phase::Background | Phase::Done => Doing::Done,
                Phase::Error => Doing::Error,
                Phase::Limit => Doing::Limit,
                Phase::Question => Doing::Question,
                Phase::Approval => Doing::Approval,
            },
            since: self.since,
            tool: self.tool.clone(),
            detail: String::new(),
            held: false,
        })
    }

    fn waits_for_answer(&self) -> bool {
        matches!(self.phase, Phase::Approval | Phase::Question)
    }
    pub(super) fn is_stalled(&self) -> bool {
        self.phase == Phase::Stalled
    }
    pub(super) fn is_failed(&self) -> bool {
        matches!(self.phase, Phase::Error | Phase::Limit)
    }
    pub(super) fn is_over(&self) -> bool {
        self.phase == Phase::Done || self.is_failed()
    }
    pub(super) fn is_background(&self) -> bool {
        self.phase == Phase::Background
    }
    pub(super) fn is_stuck(&self) -> bool {
        self.waits_for_answer() || self.is_stalled()
    }
    pub(super) fn waits_for_user(&self) -> bool {
        self.group == Group::Yours || self.group == Group::Needs && !self.is_stalled()
    }
    /// The side on which it goes on now. None when that is not a step.
    pub(super) fn wait(&self) -> Option<Wait> {
        let runs = match self.phase {
            Phase::Model | Phase::Tool | Phase::Stalled => true,
            Phase::Agents => self.count == 0,
            _ => self.waits_for_answer(),
        };
        runs.then_some(match self.tool.is_empty() {
            true => Wait::Think,
            false => Wait::Run,
        })
    }

    pub(super) fn is_expired(&self) -> bool {
        self.label == EXPIRED
    }
    /// Its place in a list that starts with what needs the user most.
    pub(super) fn rank(&self) -> usize {
        match self.group {
            Group::Needs => 3 - usize::from(self.urgency()),
            Group::Working if self.slow => 3,
            Group::Working => 4,
            Group::Yours => 5,
            Group::Quiet => 6,
        }
    }

    fn urgency(&self) -> u8 {
        match (self.group, self.phase) {
            (Group::Needs, Phase::Approval | Phase::Question) => 3,
            (Group::Needs, Phase::Error) => 2,
            (Group::Needs, _) => 1,
            _ => 0,
        }
    }

    fn judge(facts: &Facts, input: &'static str, clock: Clock, usual: Option<&Usual>) -> Self {
        let step = facts.step;
        let mut state = Self {
            since: step.since,
            tool: step.tool.clone(),
            detail: step.detail.clone(),
            input,
            ..Self::default()
        };
        let mut set = |group, phase| (state.group, state.phase) = (group, phase);
        match step.doing {
            Doing::Error => set(Group::Needs, Phase::Error),
            Doing::Limit => set(Group::Working, Phase::Limit),
            Doing::Done => set(Group::Yours, Phase::Done),
            Doing::Question => set(Group::Needs, Phase::Question),
            Doing::Approval => set(Group::Needs, Phase::Approval),
            _ if step.is_held(clock.seen) => set(Group::Needs, Phase::Approval),
            Doing::Model => set(Group::Working, Phase::Model),
            Doing::Tool => set(Group::Working, Phase::Tool),
            Doing::Agents => set(Group::Working, Phase::Agents),
        }
        state.logged = matches!(step.doing, Doing::Question | Doing::Approval);
        let Some(usual) = usual.filter(|_| state.group == Group::Working && !state.is_over())
        else {
            return state;
        };
        let name = match step.doing {
            Doing::Model => facts.model,
            _ => &step.tool,
        };
        state.usual = usual.step(facts.app, name);
        let slowest = state.usual.map(|[.., p99]| p99);
        let slow = slowest.unwrap_or(60_000).max(45_000);
        let stalled = (3 * slowest.unwrap_or(0)).max(300_000);
        let elapsed = clock.seen - step.since;
        state.late = Some([slow, stalled]);
        state.slow = elapsed >= slow;
        if elapsed >= stalled {
            (state.group, state.phase) = (Group::Needs, Phase::Stalled);
        }
        state
    }

    fn worded(mut self) -> Self {
        (self.label, self.summary) = (self.label(), self.summary());
        self
    }

    /// Short enough for a narrow column.
    pub(super) fn label(&self) -> String {
        match self.phase {
            Phase::Model if self.retry.is_some() => "Retrying".into(),
            Phase::Model => "Awaiting model".into(),
            Phase::Agents if self.count > 0 => count_label(self.count, "subagent"),
            Phase::Tool | Phase::Agents => action_name(&self.tool).into(),
            Phase::Background => count_label(self.count, "command"),
            Phase::Done => "Ready for input".into(),
            Phase::Stalled => "Stalled".into(),
            Phase::Error => "Ended in error".into(),
            Phase::Limit => "Usage limit".into(),
            Phase::Question => "Reply needed".into(),
            Phase::Approval => "Needs approval".into(),
        }
    }

    fn summary(&self) -> String {
        let unless = |words: &str| match self.detail.as_str() {
            "" => words.to_owned(),
            detail => detail.to_owned(),
        };
        match self.phase {
            Phase::Model => match self.retry {
                Some([attempt, limit]) => format!("Attempt {attempt} of {limit}"),
                None => self.cause(),
            },
            Phase::Background | Phase::Done => unless("Finished this turn"),
            Phase::Error => unless("The last request failed"),
            Phase::Limit => "Request stopped".into(),
            Phase::Question => unless("Question pending"),
            Phase::Stalled if self.tool.is_empty() => format!("No reply {}", self.cause()),
            Phase::Tool | Phase::Agents | Phase::Approval | Phase::Stalled => {
                unless(action_name(&self.tool))
            }
        }
    }

    /// The last thing the model got before it started to think.
    fn cause(&self) -> String {
        match (self.detail.as_str(), Action::of(&self.detail)) {
            ("", _) => format!("after {}", self.input),
            (_, Some(Action::Ask)) => "after your answer".into(),
            (_, Some(action)) => format!("after a {}", action.noun()),
            (tool, None) => format!("after {}", action_name(tool)),
        }
    }

    /// The place of a session that began at `first` on the page. An approval blocks its session until
    /// it is answered. After that, the longest wait comes first. Working ones keep the order in which
    /// they began, with requests stopped by usage limits last.
    pub(super) fn place(&self, first: i64) -> (Group, bool, i64) {
        match self.group {
            Group::Needs => (self.group, !self.waits_for_answer(), self.since),
            Group::Yours => (self.group, false, self.since),
            Group::Working => (self.group, self.phase == Phase::Limit, first),
            Group::Quiet => (self.group, false, -self.since),
        }
    }
}
