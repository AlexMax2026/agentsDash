//! What happens when a key arrives that the store already has. Copied, resumed and forked
//! transcripts repeat events, and clients write the same response several times while it grows.
use super::{Fact, Kind, LINKED, SOURCE_SESSION};
use crate::activity::adapters::{App, Event, Usage};
use std::cmp::Ordering;

/// Starts the evidence of a usage counter that carries no response ID.
pub const COUNTER: &str = "token_count";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Keep,
    /// The content stays, and the new line becomes its source.
    Position,
    /// The new content takes the place of the stored one in the same session.
    Replace,
    /// The new content replaces the stored one and belongs to its own session.
    Move,
}

/// How the new event relates to the stored one. Both have the same key, app and kind.
/// `born` says when the logs of the stored and the new Claude event were created, in microseconds.
/// It is None for one log, and when one of them is gone or its disk does not tell.
#[derive(Clone, Copy, Debug)]
pub enum Relation {
    SameSession {
        /// `same_content` holds.
        equal: bool,
        /// The stored position is worthless: its log is gone, or the log is being read again from
        /// the start and did not contain the event at an earlier line.
        stale: bool,
        /// It follows the stored line in the same log.
        later: bool,
        born: Option<(i64, i64)>,
    },
    OtherSession {
        born: Option<(i64, i64)>,
    },
}

pub fn merge(app: App, stored: &Fact, new: &Event, relation: Relation) -> Verdict {
    let kind = stored.kind;
    let fuller = match kind {
        Kind::Usage => {
            let stored = stored.usage.as_deref().map_or((true, None), completeness);
            completeness(&new.usage).cmp(&stored)
        }
        Kind::ToolResult => new.bytes.cmp(&stored.bytes),
        _ => Ordering::Equal,
    };
    // The key of a counter contains a hash of the counter, so the same time means the same line.
    // Its share of the running total depends on what was read before it.
    let recount = app == App::Codex
        && kind == Kind::Usage
        && new.time == stored.time
        && fuller.is_ne()
        && new.evidence.starts_with(COUNTER);
    match relation {
        Relation::SameSession {
            equal,
            stale,
            later,
            born,
        } => {
            // The last line of an agy step or a prompt counts.
            let newest = app == App::Agy || kind == Kind::Prompt && new.bytes.is_some();
            let better = if born.is_some() {
                original(stored, new, fuller, born)
            } else if equal {
                stale || newest && later
            } else {
                recount || newest || fuller.is_gt() && (app == App::Claude || kind == Kind::Usage)
            };
            match (better, equal) {
                (false, _) => Verdict::Keep,
                (true, true) => Verdict::Position,
                (true, false) => Verdict::Replace,
            }
        }
        Relation::OtherSession { born } => {
            let moves = match app {
                App::Codex => new.time < stored.time || recount,
                App::Claude => original(stored, new, fuller, born),
                App::Agy => false,
            };
            if moves { Verdict::Move } else { Verdict::Keep }
        }
    }
}

/// Claude copies the history of a session into another log, which is of another session or of the
/// same one. Whether the new event is the original and the stored one its copy.
fn original(stored: &Fact, new: &Event, fuller: Ordering, born: Option<(i64, i64)>) -> bool {
    // Only some versions mark a copy.
    let marked = (stored.refs[SOURCE_SESSION] != 0).cmp(&!new.source_session.is_empty());
    let said = fuller.then(marked);
    let order = match born {
        // The older log has the original. That is certain when one of the logs was there as its
        // event happened.
        Some((old, own)) if old / 1000 <= stored.time || own / 1000 <= new.time => {
            old.cmp(&own).then(said)
        }
        // In a folder that was restored none was, so what the rows say comes first.
        Some((old, own)) => said.then(old.cmp(&own)),
        None => said,
    };
    order.is_gt()
}

/// How complete a usage record is. The count from the start of an answer is less than any other,
/// and an absent number is less than one that is there.
fn completeness(usage: &Usage) -> (bool, Option<i64>) {
    (!usage.unfinished, usage.total)
}

/// Whether two facts of one session say the same, wherever they were read. A link that was only
/// inferred later does not count as a difference, and the author goes with the position, because it
/// describes the line there.
pub fn same_content(stored: &Fact, new: &Fact) -> bool {
    let mut refs = stored.refs;
    let inferred = refs[LINKED] != 0 && new.refs[LINKED] == 0;
    if inferred {
        refs[LINKED] = 0;
    }
    let start = |fact: &Fact| fact.turn_start.as_deref().map(|start| start.time);
    stored.time == new.time
        && stored.kind == new.kind
        && stored.purpose == new.purpose
        && stored.own == new.own
        && stored.label == new.label
        && (inferred || stored.evidence == new.evidence)
        && stored.source_type == new.source_type
        && refs == new.refs
        && stored.bytes == new.bytes
        && stored.duration == new.duration
        && stored.first_token == new.first_token
        && stored.exit == new.exit
        && stored.started == new.started
        && start(stored) == start(new)
        && stored.reported_total == new.reported_total
        && stored.blocks == new.blocks
        && stored.usage == new.usage
}
