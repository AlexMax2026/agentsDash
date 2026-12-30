//! How many output tokens a response of Antigravity spent on thinking. No log says so. The client has
//! a row for each request to a model in the database of the conversation. Requests without an answer
//! have one without tokens, so the row can be there before they are. It is a protobuf message:
//!
//! ```text
//! 1.4.2   new input            1.4.3    output
//! 1.4.5   input from the cache 1.4.9    output for thinking
//! 1.20    a name and a value   1.4.10   the rest of the output
//!         last_step_index      the step before the response
//! ```
//!
//! `totals::agy` compares the same rows with the responses that the transcripts have.
use super::{
    database,
    proto::{Fields, Value},
    query,
};
use crate::activity::adapters::{Event, Usage};
use std::{collections::HashMap, path::Path};

/// How long a response waits for its tokens, in milliseconds. It counts from its beginning, and some
/// take minutes.
const PATIENCE: i64 = 10 * 60_000;

/// Takes the responses out of `waiting` whose thinking tokens are known now, and adds these. The
/// others stay as long as their tokens can still come.
pub(in crate::activity::index) fn settle(
    log: &Path,
    relative: &Path,
    waiting: &mut Vec<(Event, i64)>,
    now: i64,
) -> Vec<(Event, i64)> {
    let Some(first) = waiting.iter().filter_map(|(event, _)| step(event)).min() else {
        return vec![];
    };
    let requests = requests(log, relative, first).unwrap_or_default();
    // One request follows another.
    let last = requests.keys().max().copied();
    let mut settled = Vec::new();
    waiting.retain(|(event, pos)| {
        let step = step(event);
        let request = step.and_then(|step| requests.get(&step));
        // After an edit the conversation has another response with this number.
        if let Some(request) = request.filter(|request| request.is(&event.usage)) {
            let mut event = event.clone();
            event.usage.reasoning = Some(request.thinking);
            settled.push((event, *pos));
            return false;
        }
        step > last && (now - event.time).abs() < PATIENCE
    });
    settled
}

fn step(event: &Event) -> Option<u64> {
    step_of(&event.request)
}

pub(in crate::activity) fn step_of(id: &str) -> Option<u64> {
    let number = id.strip_prefix("step-")?;
    number.split('.').next()?.parse().ok()
}

fn requests(log: &Path, relative: &Path, first: u64) -> Option<HashMap<u64, Request>> {
    answered(&database(log, relative)?, first)
}

/// The answered requests in the database of a conversation, by the step of their response, down to
/// the step `first`.
pub(in crate::activity) fn answered(database: &Path, first: u64) -> Option<HashMap<u64, Request>> {
    query(database, |db| {
        let mut requests = HashMap::new();
        // The steps ascend with the rows, because an edit also removes the rows after it.
        let mut select = db.prepare("SELECT data FROM gen_metadata ORDER BY idx DESC")?;
        let mut rows = select.query([])?;
        while let Some(row) = rows.next()? {
            let Some((step, request)) = Request::read(row.get_ref(0)?.as_blob()?) else {
                continue;
            };
            requests.insert(step, request);
            if step <= first {
                break;
            }
        }
        Ok(requests)
    })
}

#[derive(Default)]
pub(in crate::activity) struct Request {
    input: i64,
    read: i64,
    output: i64,
    thinking: i64,
}
impl Request {
    /// With the step of the response. None as long as there are no tokens, and when the message says
    /// something else than is known here.
    fn read(message: &[u8]) -> Option<(u64, Self)> {
        let (mut step, mut request, mut rest) = (None, Self::default(), 0);
        let (_, Value::Bytes(message)) = Fields(message).find(|(field, _)| *field == 1)? else {
            return None;
        };
        for (field, value) in Fields(message) {
            match (field, value) {
                (4, Value::Bytes(usage)) => {
                    for (field, value) in Fields(usage) {
                        let to = match field {
                            2 => &mut request.input,
                            3 => &mut request.output,
                            5 => &mut request.read,
                            9 => &mut request.thinking,
                            10 => &mut rest,
                            _ => continue,
                        };
                        let Value::Number(count) = value else {
                            return None;
                        };
                        *to = i64::try_from(count).ok()?;
                    }
                }
                (20, Value::Bytes(named)) => {
                    let mut named = Fields(named).map(|(_, value)| value);
                    if let Some(Value::Bytes(b"last_step_index")) = named.next()
                        && let Some(Value::Bytes(number)) = named.next()
                    {
                        let last: u64 = std::str::from_utf8(number).ok()?.parse().ok()?;
                        step = last.checked_add(1);
                    }
                }
                _ => {}
            }
        }
        let whole = request.thinking.checked_add(rest) == Some(request.output);
        Some((step?, request)).filter(|(_, request)| whole && request.output > 0)
    }

    pub(in crate::activity) fn total(&self) -> i64 {
        self.input + self.read + self.output
    }

    pub(in crate::activity) fn is(&self, usage: &Usage) -> bool {
        usage.input == self.input.checked_add(self.read)
            && usage.read.unwrap_or(0) == self.read
            && usage.output == Some(self.output)
    }
}
