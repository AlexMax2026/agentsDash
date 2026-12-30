//! What a session does now, in the form that leaves its computer.
//!
//! ```text
//! State --step--> Record --JSON--> another computer --accept--> Record --told--> State
//! ```
//!
//! A record has names and states: titles, tools, subagents. Prompts, replies, questions, commands and
//! what a call is for stay where they are, so there is no field for them, and `accept` lets nothing
//! through that is not a name. A later version can add fields, groups and phases. Then the session
//! works, and only what it does is unknown here.
use super::state::{EXPIRED, Group, Phase, State};
use crate::history::write::source::label;
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::Value;

/// Raise this when an older reader would misread a record, not when a field is new.
const FORMAT: u32 = 1;
/// More subagents than these are only counted.
const AGENTS: usize = 32;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub format: u32,
    pub client: String,
    pub session: String,
    pub first: i64,
    /// The last event of the session or one of its subagents.
    pub last: i64,
    pub project: String,
    pub model: String,
    pub context: i64,
    pub compaction: Option<i64>,
    pub title: String,
    pub branch: String,
    /// Start and end of the last turn.
    pub turn: Option<(i64, Option<i64>)>,
    /// Only the group is told, because the user does not let other computers see steps.
    pub general: bool,
    #[serde(flatten)]
    pub(super) step: Step,
    /// The subagents that run, the latest step first.
    pub(super) agents: Vec<Agent>,
    /// How many more of them run.
    pub(super) more: usize,
}
impl Default for Record {
    fn default() -> Self {
        Self {
            format: FORMAT,
            client: String::new(),
            session: String::new(),
            first: 0,
            last: 0,
            project: String::new(),
            model: String::new(),
            context: 0,
            compaction: None,
            title: String::new(),
            branch: String::new(),
            turn: None,
            general: false,
            step: Step::default(),
            agents: Vec::new(),
            more: 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Step {
    /// None for one that this version does not know, until `accept`.
    #[serde(deserialize_with = "lenient")]
    pub group: Option<Group>,
    #[serde(deserialize_with = "lenient")]
    pub phase: Option<Phase>,
    pub since: i64,
    /// `accept` makes it from the other fields. What another computer sends does not count.
    pub label: String,
    pub tool: String,
    pub subagent: String,
    pub count: usize,
    pub retry: Option<[i64; 2]>,
    pub logged: bool,
    pub marked: bool,
    pub slow: bool,
    pub usual: Option<[i64; 3]>,
    pub late: Option<[i64; 2]>,
    /// This version cannot tell what the session does. `accept` decides that too.
    pub unknown: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Agent {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub step: Step,
}

fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned>(from: D) -> Result<Option<T>, D::Error> {
    Ok(T::deserialize(Value::deserialize(from)?).ok())
}

/// One line without a path. No client gives anything a longer name.
fn name(text: &mut String) {
    text.retain(|c| !c.is_control());
    *text = label(text);
}
/// Programs name the tools. What has a space, a bracket or a slash is an argument, not a name.
fn tool(text: &mut String) {
    let named = |c: char| c.is_ascii_alphanumeric() || "_-.:".contains(c);
    if text.len() > 128 || !text.chars().all(named) {
        text.clear();
    }
}
/// Such a text is only compared, never shown as something that was said.
fn id(text: &str) -> bool {
    (1..=256).contains(&text.len()) && !text.chars().any(char::is_control)
}

impl Record {
    /// Leaves what one computer may tell another: before it is sent, when it arrives, and again when
    /// the user takes the consent back. `steps` is that consent, for steps, tools and subagents.
    /// False for a record that names no session.
    pub fn accept(&mut self, steps: bool) -> bool {
        for text in [
            &mut self.client,
            &mut self.project,
            &mut self.model,
            &mut self.title,
            &mut self.branch,
        ] {
            name(text);
        }
        // What was left out before cannot come back.
        self.general |= !steps;
        let steps = !self.general;
        self.step.accept(steps);
        self.step.unknown |= steps && self.format > FORMAT;
        self.agents.retain(|agent| id(&agent.id));
        let shown = if steps { AGENTS } else { 0 };
        self.more = (self.more).saturating_add(self.agents.len().saturating_sub(shown));
        self.agents.truncate(shown);
        for agent in &mut self.agents {
            name(&mut agent.name);
            agent.step.accept(true);
        }
        !self.client.is_empty() && id(&self.session)
    }

    pub fn id(&self) -> String {
        format!("{}/{}", self.client, self.session)
    }

    pub fn mark(&mut self, mark: Option<&i64>) {
        if mark == Some(&self.step.since) {
            self.step.group = Some(Group::Quiet);
            self.step.marked = true;
        }
    }

    pub fn needs(&self) -> bool {
        self.step.group == Some(Group::Needs)
    }
    /// What another computer has to hear at once when it changes.
    pub fn urgency(&self) -> String {
        let phase = self.step.phase.filter(|phase| {
            matches!(
                phase,
                Phase::Question
                    | Phase::Approval
                    | Phase::Error
                    | Phase::Limit
                    | Phase::Stalled
                    | Phase::Done
            )
        });
        let turn = self.turn.map(|(start, end)| (start, end.is_none()));
        serde_json::json!([self.client, self.session, self.step.group, phase, turn]).to_string()
    }
    pub fn asks(&self) -> Option<i64> {
        self.needs().then_some(self.step.since)
    }
    pub fn works(&self) -> bool {
        self.step.group == Some(Group::Working) && self.step.phase != Some(Phase::Limit)
    }
    /// Nothing says any more what the session does, so it neither works nor needs anybody.
    pub(super) fn expire(&mut self) {
        self.step = Step {
            group: Some(Group::Quiet),
            phase: self.step.phase,
            since: self.step.since,
            label: EXPIRED.into(),
            ..Step::default()
        };
        self.agents.clear();
        self.more = 0;
    }
    pub(super) fn state(&self) -> State {
        State::told(&self.step)
    }
    pub(super) fn running(&self) -> usize {
        self.agents.len().saturating_add(self.more)
    }
    pub(super) fn with_agents(mut self, mut agents: Vec<Agent>) -> Self {
        agents.sort_by_key(|agent| std::cmp::Reverse(agent.step.since));
        self.more = agents.len().saturating_sub(AGENTS);
        agents.truncate(AGENTS);
        self.agents = agents;
        self
    }
}

impl Step {
    fn accept(&mut self, steps: bool) {
        tool(&mut self.tool);
        name(&mut self.subagent);
        self.unknown = self.group.is_none() || self.phase.is_none();
        let group = self.group.unwrap_or(Group::Working);
        self.group = Some(group);
        if steps && !self.unknown {
            self.label = State::told(self).label();
            if self.label.is_empty() {
                // The name of the tool did not pass.
                self.label = "Using a tool".into();
            }
            return;
        }
        *self = Self {
            group: self.group,
            phase: Some(group.phase()),
            since: self.since,
            label: group.label().into(),
            marked: self.marked,
            slow: self.slow,
            usual: self.usual,
            late: self.late,
            unknown: self.unknown && steps,
            ..Self::default()
        };
    }
}
