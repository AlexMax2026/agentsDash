//! The forms that the logs of Claude Code have had. A field or a marker in the row shows its form,
//! never the version or the operating system: one log can have rows of several versions, and macOS
//! and Windows write the same forms.
//!
//! ```text
//! form             in the row                                versions             seen in 2026
//! final count      `stop_reason` in every row of an answer   2.1.219 to 2.1.281   from 24 Jul
//!                                                            from 2.1.308         from 22 Oct
//! late count       `stop_reason` null until the last row     2.1.229 to 2.1.304   14 Aug to 22 Oct
//!                  -> the last row replaces the others
//! no count         `stop_reason` null in every row, since    2.1.286 to 2.1.304   5 to 22 Oct
//!                  then only in answers that were cut off
//!                  -> `Usage::unfinished`
//! failed request   model `<synthetic>`,                      from 2.1.229         from 14 Aug
//!                  `isApiErrorMessage` true
//!                  -> an error, not an answer
//! note             model `<synthetic>`,                      from 2.1.219         from 25 Jul
//!                  `isApiErrorMessage` false
//!                  -> no event, the client had nothing to ask the model
//! queued message   type `attachment` with a                  from 2.1.219         from 24 Jul
//!                  `queued_command` of origin `human`
//!                  -> a prompt inside the running turn, with the time when it was typed
//! named author     `origin.kind`                             from 2.1.219         from 24 Jul
//!                  `turnOrigin`                              from 2.1.281         from 28 Sep
//!                  -> many rows have neither, then the start of the text tells, see `author`
//! marked copy      `requestSessionId`, in answers only       from 2.1.326         from 19 Nov
//!                  -> names the session of the original. Its token counts can all be 0
//! plain copy       nothing, also beside marked ones. Its     from 2.1.219         from 25 Jul
//!                  `sessionId` can still be the original's
//!                  -> the older log has the original, see `store::merge`
//! total of a run   type `cost-state` without a time, only    from 2.1.281         from 28 Sep
//!                  in the log of a main session
//!                  -> no event, see `totals::claude`
//! split total      `cacheCreationEphemeral1hInputTokens`     from 2.1.317         from 4 Nov
//!                  in it
//!                  -> before that, a total does not say how long the cache keeps a write
//! ```
use super::super::{V, string, text};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The row has only the count from the start of the answer. A log without the field never said so.
pub(super) fn unfinished(row: &V) -> bool {
    let stop = row["message"].get("stop_reason");
    stop.is_some_and(V::is_null)
}

fn is_synthetic(row: &V) -> bool {
    row["message"]["model"] == "<synthetic>"
}
pub(super) fn is_note(row: &V) -> bool {
    is_synthetic(row) && row["isApiErrorMessage"] == false
}
pub(super) fn is_failure(row: &V) -> bool {
    row["isApiErrorMessage"] == true || is_synthetic(row) && !is_note(row)
}

pub(super) fn is_unsent(row: &V) -> bool {
    row["isCompactSummary"] == true || row["isVisibleInTranscriptOnly"] == true
}

/// Client notices also use `queued_command`, so only `human` origin counts.
pub(super) fn is_queued(row: &V) -> bool {
    let queued = &row["attachment"];
    queued["type"] == "queued_command" && queued["origin"]["kind"] == "human"
}

pub(in crate::activity::adapters) fn content(row: &V) -> &V {
    match &row["attachment"]["prompt"] {
        V::Null => &row["message"]["content"],
        queued => queued,
    }
}

pub(in crate::activity::adapters) fn origin(row: &V) -> Option<&str> {
    [
        &row["origin"]["kind"],
        &row["attachment"]["origin"]["kind"],
        &row["turnOrigin"],
    ]
    .map(text)
    .into_iter()
    .find(|v| !v.is_empty())
}

pub(super) fn copied_from(row: &V) -> &str {
    text(&row["requestSessionId"])
}

pub(super) fn is_prompt(row: &V) -> bool {
    let content = content(row);
    let has = |kinds: &[&str]| {
        let mut blocks = content.as_array().into_iter().flatten();
        blocks.any(|b| kinds.contains(&text(&b["type"])))
    };
    let says = content.is_string()
        || has(&["text"])
        || has(&["image", "document"]) && !has(&["tool_result"]);
    says && row["isMeta"] != true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Used {
    /// Neither read from the cache nor written to it.
    pub input: i64,
    pub output: i64,
    pub read: i64,
    pub write: i64,
    /// The part of `write` that the cache keeps for an hour. None when the total does not tell.
    pub write_1h: Option<i64>,
    pub searches: i64,
}

/// What Claude Code has counted since a run of it began. It writes this when the run ends.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RunTotal {
    /// A copied log can also contain totals for the original session.
    pub session: String,
    /// A resumed run may continue the previous run's numbers or restart at 0.
    pub begun: i64,
    pub lasted: i64,
    pub models: BTreeMap<String, Used>,
}

pub(crate) fn run_total(row: &V) -> Option<RunTotal> {
    if row["type"] != "cost-state" {
        return None;
    }
    let mut models = BTreeMap::new();
    for (name, counts) in row["modelUsage"].as_object()? {
        let count = |key: &str| counts[key].as_i64().filter(|n| *n >= 0);
        let used = Used {
            input: count("inputTokens")?,
            output: count("outputTokens")?,
            read: count("cacheReadInputTokens")?,
            write: count("cacheCreationInputTokens")?,
            write_1h: count("cacheCreationEphemeral1hInputTokens"),
            searches: count("webSearchRequests").unwrap_or(0),
        };
        models.insert(plain_model(name).to_owned(), used);
    }
    Some(RunTotal {
        session: string(&row["sessionId"]),
        begun: row["startTime"].as_i64()?,
        lasted: row["totalDuration"].as_i64()?,
        models,
    })
}

/// The name of a model without the date of its version, which a total can have where the answers
/// have none.
pub(crate) fn plain_model(name: &str) -> &str {
    match name.rsplit_once('-') {
        Some((plain, date)) if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) => plain,
        _ => name,
    }
}
