pub(crate) mod format;

use super::{App, Cursor, Event, Usage, V, content_bytes, project, set, string, text};

fn split_effort(id: &str) -> (&str, &str) {
    id.rsplit_once('-')
        .filter(|(model, effort)| {
            !model.is_empty() && matches!(*effort, "minimal" | "low" | "medium" | "high" | "xhigh")
        })
        .unwrap_or((id, ""))
}

/// After an edit or resend, step numbers are reused from an earlier step, so reused steps add a
/// rewind suffix (e.g. `step-9.2`).
fn step_id(c: &mut Cursor, step: u64, prompt: bool) -> String {
    if prompt && step < c.next_step {
        c.rewinds += 1;
        c.used_steps = c.next_step;
    }
    c.next_step = c.next_step.max(step.saturating_add(1));
    if step < c.used_steps {
        format!("step-{step}.{}", c.rewinds + 1)
    } else {
        format!("step-{step}")
    }
}

/// The ID that a row alone gives to a step or a call whose number was used before.
pub(crate) fn plain_id(id: &str) -> Option<String> {
    let (step, rest) = id.strip_prefix("step-")?.split_once('.')?;
    let call = rest.find('/').map_or("", |at| &rest[at..]);
    Some(format!("step-{step}{call}"))
}

/// The key of a step whose number was used before, from the key that its row alone gives. `turn` is
/// the prompt that went back.
pub(crate) fn repeated(key: &str, turn: &str) -> Option<String> {
    let (_, rewinds) = turn.strip_prefix("step-")?.split_once('.')?;
    let step = key.rfind('|')? + 1;
    let end = key[step..].find('/').map_or(key.len(), |at| step + at);
    Some(format!("{}.{rewinds}{}", &key[..end], &key[end..]))
}

pub(super) fn parse(c: &mut Cursor, row: &V) -> Vec<Event> {
    let Some(step) = row["step_index"].as_u64() else {
        return vec![];
    };
    let typ = text(&row["type"]);
    let id = step_id(c, step, typ == "USER_INPUT");
    set(&mut c.version, &row["version"]);
    set(&mut c.parent, &row["parent_conversation_id"]);
    if !row["workspace"].is_null() {
        c.project = project(&row["workspace"])
    }
    if typ == "USER_INPUT" {
        c.turn = id.clone();
        c.model.clear();
        c.effort.clear();
        c.requested.clear();
        c.results.clear();
        c.links.clear();
        let mut e = Event::new("Prompt", "User input", &id);
        e.bytes = content_bytes(&row["content"]);
        return vec![e];
    }
    if typ == "GENERIC" {
        let exit = row["exit_code"].as_i64();
        let failed = !row["error"].is_null() || exit.is_some_and(|n| n != 0);
        let label = if failed { "Error" } else { "Output step" };
        let mut e = Event::new("Tool result", label, &id);
        e.exit = exit;
        e.call = string(&row["tool_call_id"]);
        let next = c.results.remove(&step);
        if e.call.is_empty()
            && let Some(call) = next
        {
            e.call = call;
            e.evidence = "Inferred from call order".into()
        }
        e.request = c.links.remove(&e.call).unwrap_or_default();
        if e.call.is_empty() {
            e.kind = "Output".into();
            e.evidence = "Unattributed generic step".into();
        }
        e.bytes = content_bytes(&row["content"]);
        return vec![e];
    }
    if typ == "CHECKPOINT" {
        // CHECKPOINT rows omit the model.
        if c.model.is_empty() {
            (c.model, c.effort) = c.answered.clone();
        }
        let mut e = Event::new("Usage", "Context compaction", &id);
        e.request = id.clone();
        e.usage = Usage::from(row, App::Agy);
        e.evidence = "CHECKPOINT · model of the previous response".into();
        return vec![e];
    }
    if typ != "PLANNER_RESPONSE" {
        return vec![];
    }
    let (model, effort) = split_effort(text(&row["model"]));
    c.model = model.into();
    c.effort = effort.into();
    c.answered = (c.model.clone(), c.effort.clone());
    c.requested = string(&row["requested_model"]);
    let mut e = Event::new("Usage", "Planner response", &id);
    e.request = id.clone();
    e.usage = Usage::from(row, App::Agy);
    e.returned = string(&row["response_model"]);
    e.observed = string(&row["model"]);
    if e.returned.is_empty() {
        e.model = c.model.clone();
    }
    e.evidence = "PLANNER_RESPONSE.model · transcript".into();
    let mut result = vec![e];
    if !text(&row["content"]).is_empty() {
        let mut e = Event::new("Reply", "Assistant message", &id);
        e.bytes = content_bytes(&row["content"]);
        e.request = id.clone();
        result.push(e)
    }
    // The model has every result by now. A call without one was not run.
    c.results.clear();
    c.links.clear();
    for (i, b) in row["tool_calls"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let name = string(&b["name"]);
        let mut key = string(&b["id"]);
        if key.is_empty() {
            key = format!("{id}/tool-{i}")
        }
        let mut e = Event::tool(&name, &key, &b["args"]);
        e.request = id.clone();
        result.push(e);
        c.links.insert(key.clone(), id.clone());
        // The steps after an answer are the results of its calls in their order. They are written as
        // they end.
        c.results.insert(step.saturating_add(1 + i as u64), key);
    }
    result
}
