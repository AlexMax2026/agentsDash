//! Which response an event belongs to, which models it counts toward, its content class and the
//! speed of a turn. A change of a rule raises the one in `derive::books`.
//!
//! ```text
//! facts -> classify: calls by ID        -> class
//!       -> group by turn -> forward     -> responses by ID, profiles of the turn, speed
//!                        -> backward    -> anchor, linked
//! ```
//!
//! This runs on every commit, over everything in the session, and mostly finds nothing to change.
//! So tables are indexed by ID number, each fact is loaded twice at most, and a value is only
//! written when it differs.
use super::{
    ABORTED, Anchor, CALL, EMPTY, ERROR, EXEC, Fact, IMAGE_BLOCK, Kind, LINKED, Linked, Profile,
    Profiles, REQUEST, RESPONSE, TURN, ids,
};
use crate::activity::adapters::{App, Purpose};
use anyhow::{Result, ensure};
use std::collections::HashMap;

// `Fact::class`, the positions in `CLASSES`.
pub const PROMPT: u8 = 0;
pub const IMAGES: u8 = 1;
pub const FILES: u8 = 2;
pub const SEARCH: u8 = 3;
pub const GIT: u8 = 4;
pub const COMMANDS: u8 = 5;
pub const TOOLS: u8 = 6;
pub const OTHER: u8 = 7;
pub const CLASSES: [&str; 8] = [
    "Prompt", "Images", "Files", "Search", "Git", "Commands", "Tools", "Other",
];

/// Sets `anchor`, `linked`, `class` and `speed` of a whole session, sorted by (time, seq), and
/// returns the positions that changed, ascending. The result depends only on the events and, where
/// times are equal, on their arrival numbers. So adding events one by one ends the same as all at
/// once with the same numbers. `ids_len` is `Ids::len` of the session, for tables that are indexed
/// by ID number. `profiles` gets the combinations that no event has by itself.
/// After an error the facts may be partly updated and the caller must drop them.
pub fn attribute(
    app: App,
    facts: &mut [Fact],
    ids_len: usize,
    profiles: &mut dyn Profiles,
) -> Result<Vec<usize>> {
    let mut changed = Vec::new();
    let turns = classify(app, facts, ids_len, &mut changed)?;
    let mut linker = Linker {
        app,
        by_id: vec![0; ids_len],
        responses: Vec::new(),
        lists: Vec::new(),
        merged: Merged {
            profiles,
            last: None,
            known: HashMap::new(),
            answers: HashMap::new(),
            alike: HashMap::new(),
        },
    };
    let (order, ends) = group(&turns, ids_len);
    let mut start = 0;
    for (turn, end) in ends.into_iter().enumerate() {
        if start < end {
            linker.turn(facts, turn as u32, &order[start..end], &mut changed)?;
        }
        start = end;
    }
    // Both passes may report the same event.
    changed.sort_unstable();
    changed.dedup();
    Ok(changed)
}

/// `session.outcome` from the last event of a session: 0 open, 1 complete, 2 aborted, 3 failed.
pub fn outcome(last: &Fact) -> u8 {
    if last.kind == Kind::Error || last.label == ERROR || last.exit.is_some_and(|code| code != 0) {
        3
    } else if last.kind != Kind::Turn {
        0
    } else if last.label == ABORTED {
        2
    } else {
        1
    }
}

fn set<T: PartialEq>(field: &mut T, value: T) -> bool {
    let changed = *field != value;
    if changed {
        *field = value;
    }
    changed
}

/// Sets the class of every event and returns the turn of each. Also checks every ID number, so
/// the tables can be indexed without further checks.
fn classify(
    app: App,
    facts: &mut [Fact],
    ids_len: usize,
    changed: &mut Vec<usize>,
) -> Result<Vec<u32>> {
    // Classes of the first and the latest call by call ID. A result names its call, not the tool.
    let mut first = vec![None; ids_len];
    let mut latest = vec![None; ids_len];
    let mut early = Vec::new();
    let mut turns = Vec::with_capacity(facts.len());
    for (i, fact) in facts.iter_mut().enumerate() {
        ensure!(
            fact.refs.iter().all(|&id| (id as usize) < ids_len),
            "An event refers to an unknown ID"
        );
        turns.push(fact.refs[TURN]);
        let call = fact.refs[CALL] as usize;
        let class = match fact.kind {
            Kind::Prompt | Kind::Reply => PROMPT,
            Kind::Attachment | Kind::ResponseAttachment if fact.label == IMAGE_BLOCK => IMAGES,
            Kind::Attachment | Kind::ResponseAttachment => FILES,
            Kind::ToolResult if call == 0 => OTHER,
            Kind::ToolResult => match latest[call] {
                Some(class) => class,
                None => {
                    early.push(i);
                    continue;
                }
            },
            kind if kind.is_tool() => {
                let class = tool_class(app, fact);
                if call != 0 {
                    first[call].get_or_insert(class);
                    latest[call] = Some(class);
                }
                class
            }
            _ => OTHER,
        };
        if set(&mut fact.class, class) {
            changed.push(i);
        }
    }
    // No call came before these, so the first one comes after them.
    for i in early {
        let class = first[facts[i].refs[CALL] as usize].unwrap_or(OTHER);
        if set(&mut facts[i].class, class) {
            changed.push(i);
        }
    }
    Ok(turns)
}

/// What a call returns. Reading a file with a shell command or a file tool sends the same content.
fn tool_class(app: App, call: &Fact) -> u8 {
    match (call.kind, call.purpose) {
        (_, Some(Purpose::Read)) | (Kind::FileTool, _) => FILES,
        (_, Some(Purpose::Search)) => SEARCH,
        (_, Some(Purpose::Git)) => GIT,
        _ if runs_command(app, call) => COMMANDS,
        (Kind::ImageTool, _) => IMAGES,
        _ => TOOLS,
    }
}

/// Codex runs shell commands through its generic exec tool.
pub fn runs_command(app: App, call: &Fact) -> bool {
    call.kind == Kind::Command
        || app == App::Codex && call.kind == Kind::ToolCall && call.label == EXEC
}

/// Positions sorted by turn, in their old order within a turn, and where each turn ends.
fn group(turns: &[u32], ids_len: usize) -> (Vec<usize>, Vec<usize>) {
    let mut slots = vec![0; ids_len];
    for &turn in turns {
        slots[turn as usize] += 1;
    }
    let mut total = 0;
    for slot in &mut slots {
        total += std::mem::replace(slot, total);
    }
    let mut order = vec![0; turns.len()];
    for (i, &turn) in turns.iter().enumerate() {
        let slot = &mut slots[turn as usize];
        order[*slot] = i;
        *slot += 1;
    }
    (order, slots)
}

/// The ID that an event and its response share. `Event::correlation_key` for numbers.
fn key(app: App, refs: &[u32; 7]) -> usize {
    let id = if app == App::Codex && refs[RESPONSE] != 0 {
        refs[RESPONSE]
    } else if refs[LINKED] != 0 {
        refs[LINKED]
    } else {
        refs[REQUEST]
    };
    id as usize
}

/// Without an ID, these belong to the next response of their turn.
fn precedes_response(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Prompt | Kind::Attachment | Kind::ResponseAttachment | Kind::Context | Kind::Request
    )
}

struct Linker<'a> {
    app: App,
    /// The last response with each ID as its position plus 1. Entries of earlier turns stay.
    by_id: Vec<usize>,
    /// How the current turn was answered: `Merged::answer` of its responses, without repeats.
    responses: Vec<u32>,
    /// What a message of the current turn counts toward, by its own profile.
    lists: Vec<(u32, Linked)>,
    merged: Merged<'a>,
}
impl Linker<'_> {
    /// Links the events of one turn, in ascending order. Turn 0 holds the events without a turn.
    /// Only an ID connects those, so each counts for the one response that its ID names, like
    /// text that the model wrote, and several responses there never form a list.
    fn turn(
        &mut self,
        facts: &mut [Fact],
        turn: u32,
        events: &[usize],
        changed: &mut Vec<usize>,
    ) -> Result<()> {
        self.responses.clear();
        self.lists.clear();
        let mut output = None;
        for &i in events {
            let fact = &mut facts[i];
            let mut speed = None;
            if fact.kind == Kind::Usage {
                self.by_id[key(self.app, &fact.refs)] = i + 1;
                if turn != 0 {
                    let answer = self.merged.answer(fact.own)?;
                    if !self.responses.contains(&answer) {
                        self.responses.push(answer);
                    }
                    if let Some(tokens) = fact.usage.as_ref().and_then(|usage| usage.output) {
                        output = Some(tokens.saturating_add(output.unwrap_or(0)));
                    }
                }
            } else if fact.kind == Kind::Turn
                && let Some(duration) = fact.duration.filter(|ms| *ms > 0)
            {
                speed = output.take().map(|tokens| (tokens, duration));
            }
            if set(&mut fact.speed, speed) {
                changed.push(i);
            }
        }
        let mut next = None;
        for &i in events.iter().rev() {
            if facts[i].kind == Kind::Usage {
                next = Some(i);
            }
            let response = self.response(facts, i, next.filter(|_| turn != 0));
            let anchor = match response {
                Some(at) => &facts[at],
                None => &facts[i],
            };
            let (profile, anchor) = (
                anchor.own,
                Anchor {
                    day: ids::day(anchor.time)?,
                    seq: anchor.seq,
                },
            );
            let fact = &mut facts[i];
            let written = fact.kind == Kind::Usage || fact.kind.message() == Some(1);
            let mut different = if written || turn == 0 {
                let profile = self.merged.get(fact.own, profile)?;
                set(&mut fact.linked, Linked::One(profile))
            } else {
                let list = self.list(fact.own)?;
                let different = fact.linked != *list;
                if different {
                    fact.linked = list.clone();
                }
                different
            };
            different |= set(&mut fact.anchor, anchor);
            if different {
                changed.push(i);
            }
        }
        Ok(())
    }

    /// The response that event `i` belongs to. `next` is the first one from `i` on.
    fn response(&self, facts: &[Fact], i: usize, next: Option<usize>) -> Option<usize> {
        let fact = &facts[i];
        if fact.kind == Kind::Usage {
            return Some(i);
        }
        match key(self.app, &fact.refs) {
            0 => next.filter(|_| precedes_response(fact.kind)),
            key => self.by_id[key]
                .checked_sub(1)
                .filter(|&at| facts[at].refs[TURN] == fact.refs[TURN]),
        }
    }

    /// Every profile that answered in the current turn, for a message whose own profile is `own`.
    fn list(&mut self, own: u32) -> Result<&Linked> {
        let known = self.lists.iter().position(|(profile, _)| *profile == own);
        let at = match known {
            Some(at) => at,
            None => {
                let list = self
                    .responses
                    .iter()
                    .map(|&response| self.merged.get(own, response))
                    .collect::<Result<_>>()?;
                let list = Linked::new(list).unwrap_or(Linked::One(own));
                self.lists.push((own, list));
                self.lists.len() - 1
            }
        };
        Ok(&self.lists[at].1)
    }
}

/// Profiles of events combined with those of responses. Project, app and window describe the
/// event, and everything else how the model answered.
struct Merged<'a> {
    profiles: &'a mut dyn Profiles,
    last: Option<((u32, u32), u32)>,
    known: HashMap<(u32, u32), u32>,
    answers: HashMap<u32, u32>,
    alike: HashMap<Profile, u32>,
}
impl Merged<'_> {
    /// One profile for all responses that `get` cannot tell apart. A long turn can visit dozens
    /// of windows and projects, and combining each with every other would take most of the time.
    fn answer(&mut self, response: u32) -> Result<u32> {
        if let Some(&answer) = self.answers.get(&response) {
            return Ok(answer);
        }
        let fields = Profile {
            project: EMPTY,
            app: 0,
            window: EMPTY,
            ..self.profiles.fields(response)?
        };
        let answer = *self.alike.entry(fields).or_insert(response);
        self.answers.insert(response, answer);
        Ok(answer)
    }

    fn get(&mut self, own: u32, response: u32) -> Result<u32> {
        if own == response {
            return Ok(own);
        }
        let pair = (own, response);
        if let Some((last, profile)) = self.last
            && last == pair
        {
            return Ok(profile);
        }
        let profile = match self.known.get(&pair) {
            Some(&profile) => profile,
            None => {
                let (event, answer) = (self.profiles.fields(own)?, self.profiles.fields(response)?);
                let profile = self.profiles.add(Profile {
                    project: event.project,
                    app: event.app,
                    window: event.window,
                    model: if answer.model == EMPTY {
                        event.model
                    } else {
                        answer.model
                    },
                    ..answer
                })?;
                self.known.insert(pair, profile);
                profile
            }
        };
        self.last = Some((pair, profile));
        Ok(profile)
    }
}
