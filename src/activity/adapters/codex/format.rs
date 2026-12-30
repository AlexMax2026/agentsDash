//! What differs between the logs of Codex. A row shows its format by the marks below and by nothing
//! else: the version in a log is the one that began it, also after a newer Codex has rewritten it.
//!
//! ```text
//! mark                            sessions with it             what follows
//! ------------------------------  ---------------------------  -------------------------------------
//! token_count                     0.48 on, 2025-10-27 on       a response is what the total gains
//! token_usage_record              0.148 on, 2026-08-14 on      it is the response, not the counters
//! forked_from_id                  0.147 on, 2026-08-06 on      a copy comes first, and its turns are
//!                                                              older than the session
//! subagent_history_start_ordinal  0.147 on, 2026-08-06 on      the copy ends there at the latest
//! turn rollout-N                  to 0.153.4, to 2026-09-08    rewritten: N stands for the turn that
//!                                                              runs, and the ordinal above for the
//!                                                              end of the log
//! message without any turn        0.48, 2025-10-27 to 28       the prompt comes again in its turn
//! content_item_kinds              0.147 on, 2026-08-22 on      says who wrote a message
//! limit_id other than codex       0.147 on, 2026-08-11 on      its limits are only for the models in
//!                                                              limit_name
//! ```
//!
//! Seen in the 987 logs of one Mac on 2026-12-22.
use super::super::{Cursor, Usage, V, string, text};

/// Whether a row belongs to the session of its log. A fork starts with a copy of the history before
/// it. Its first row says where the copy ends, but not in a rewritten log. So the first turn that
/// began after the session ends the copy too.
pub(super) fn owns(c: &mut Cursor, row: &V) -> bool {
    if c.thread.is_empty() || c.forked_from.is_empty() {
        return true;
    }
    if row["type"] == "session_meta" {
        return string(&row["payload"]["id"]) == c.thread;
    }
    if c.line < c.own_from && is_later(&c.thread, &row["payload"]) {
        c.own_from = c.line;
    }
    c.line >= c.own_from
}

/// Whether a row names a turn that began after the session `thread`.
pub(crate) fn is_later(thread: &str, p: &V) -> bool {
    let Some(session) = created(thread) else {
        return false;
    };
    let named = text(&p["turn_id"]);
    let mut turns = [named, text(nested(p))].into_iter().filter_map(created);
    if turns.any(|time| time >= session) {
        return true;
    }
    // Some IDs have no time. The first row of such a turn has it, in seconds.
    let timeless = created(named).is_none() && !is_generated(named);
    let started = p["started_at"].as_i64();
    p["type"] == "task_started" && timeless && started.is_some_and(|time| time >= session / 1000)
}

/// The turn that a row names. Empty when it is the running one. A generated name is one only as long
/// as no row has the real one.
pub(super) fn turn<'a>(c: &Cursor, p: &'a V) -> &'a str {
    let named = text(&p["turn_id"]);
    let unknown = is_generated(&c.turn);
    if is_generated(named) {
        let opens = p["type"] == "task_started" && (unknown || c.turn.is_empty());
        return if opens { named } else { "" };
    }
    let real = text(nested(p));
    if named.is_empty() && unknown && is_uuid(real) {
        return real;
    }
    named
}

/// Whether a turn that ends is the running one. A generated turn also ends after the real one did.
pub(super) fn ends(c: &Cursor, p: &V) -> bool {
    let named = text(&p["turn_id"]);
    !is_generated(named) || named == c.turn
}

pub(super) fn nested(p: &V) -> &V {
    &p["internal_chat_message_metadata_passthrough"]["turn_id"]
}

/// Whether a message stands before its turn, where the oldest logs have it a first time.
pub(super) fn is_early(c: &Cursor, p: &V) -> bool {
    c.turn.is_empty() && nested(p).is_null()
}

/// Whether a person wrote a message in the user's place. None when the log does not say.
pub(crate) fn personal(p: &V) -> Option<bool> {
    let kinds = &p["internal_chat_message_metadata_passthrough"]["content_item_kinds"];
    let mut kinds = kinds.as_array()?.iter().map(text);
    Some(kinds.any(|kind| kind.starts_with("user.")))
}

/// The models that the limits of a row are for. Empty when they cover every model.
pub(crate) fn limited_models(limits: &V) -> &str {
    let name = text(&limits["limit_name"]);
    match text(&limits["limit_id"]) {
        "" | "codex" => "",
        id if name.is_empty() => id,
        _ => name,
    }
}

fn is_generated(turn: &str) -> bool {
    turn.starts_with("rollout-")
}

/// Whether a `last_token_usage` is a response, whose parts add up to its total. After a compaction the
/// size of the new context stands there. None without the parts.
pub(crate) fn measured(last: &Usage) -> Option<bool> {
    let parts = last.input?.checked_add(last.output?)?;
    Some(parts > 0 && last.total == Some(parts))
}

/// The thread of a log by its file name, `rollout-2026-12-20T16-43-24-ID.jsonl`. When a thread goes
/// on in another log, more follows after the ID.
pub(crate) fn thread(name: &str) -> Option<&str> {
    let id = name.strip_prefix("rollout-")?.get(20..56)?;
    is_uuid(id).then_some(id)
}

/// When the session or turn with this ID began, in milliseconds. Only version 7 of UUIDs has a time.
fn created(id: &str) -> Option<i64> {
    let time = [id.get(..8)?, id.get(9..13)?].concat();
    let timed = is_uuid(id) && id.as_bytes()[14] == b'7';
    i64::from_str_radix(&time, 16).ok().filter(|_| timed)
}

pub(super) fn is_uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
