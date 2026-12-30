//! What each session does now, for the pages that list sessions beside other numbers.
//! They do not judge it themselves. A session that no record tells of shows how it ended.
use super::{
    record::{Record, Step},
    state::{Group, State, ended},
    together::Now,
};
use std::{borrow::Cow, collections::HashMap};

#[derive(Default)]
pub struct States(HashMap<String, Status>);

/// The words of one session on Sessions and Overview.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub text: Cow<'static, str>,
    /// The word of its filter.
    pub state: &'static str,
    /// Zero needs the user most.
    pub urgency: usize,
    /// Subagents that run.
    pub running: usize,
}

impl States {
    pub(crate) fn new(now: Option<&Now>) -> Self {
        let mut all = HashMap::new();
        let computers = now.into_iter().flat_map(|now| &now.computers);
        for record in computers.flat_map(|computer| &computer.sessions) {
            for agent in &record.agents {
                let id = format!("{}/{}", record.client, agent.id);
                all.insert(id, Status::told(&agent.step, 0));
            }
            all.insert(record.id(), Status::of(record));
        }
        Self(all)
    }
    /// `outcome` is how the last turn in the store ended.
    pub(crate) fn status(&self, app: &str, thread: &str, outcome: u8) -> Status {
        let known = self.0.get(&format!("{app}/{thread}")).cloned();
        known.unwrap_or_else(|| Status::ended(outcome))
    }
}

impl Status {
    fn of(record: &Record) -> Self {
        Self::told(&record.step, record.running())
    }
    fn told(step: &Step, running: usize) -> Self {
        let state = State::told(step);
        let quiet = state.group == Group::Quiet && !state.is_expired();
        Self {
            text: match quiet {
                true => Group::Quiet.label().into(),
                false => state.label.clone().into(),
            },
            state: state.group.label(),
            urgency: state.rank(),
            running,
        }
    }
    fn ended(outcome: u8) -> Self {
        let text = ended(outcome);
        let quiet = State::ended(outcome, 0);
        Self {
            text: text.into(),
            state: if quiet.is_failed() {
                text
            } else {
                quiet.group.label()
            },
            urgency: quiet.rank(),
            running: 0,
        }
    }
    /// Whether the filter of a page keeps the session. One that ended in error a moment ago needs
    /// attention, and it is also found by its error.
    pub(crate) fn fits(&self, filter: &str) -> bool {
        filter.is_empty() || [self.state, &*self.text].contains(&filter)
    }
}
