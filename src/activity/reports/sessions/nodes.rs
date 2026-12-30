//! What the inspector shows for each event of a turn besides what the log says: what is below it,
//! whether that failed, how long a call took and the sums of the logged bytes.
use crate::{
    activity::adapters::Usage,
    history::store::{Kind, link::CLASSES},
};
use anyhow::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

/// One entry for each of `events`, in their order. The events are newest first.
pub(super) fn nodes(events: &[Value]) -> Result<Value> {
    let ids: Vec<i64> = events
        .iter()
        .map(|event| event["id"].as_i64().unwrap_or_default())
        .collect();
    let places: HashMap<i64, usize> = ids.iter().copied().zip(0..).collect();
    let parent = |place: usize| events[place]["parent_id"].as_i64();
    // Oldest first.
    let mut children = HashMap::<i64, Vec<usize>>::new();
    for place in (0..events.len()).rev() {
        if let Some(parent) = parent(place) {
            children.entry(parent).or_default().push(place);
        }
    }
    let below = |place: usize| children.get(&ids[place]).map_or(&[][..], Vec::as_slice);
    let kind = |place: usize| events[place]["kind"].as_str().and_then(Kind::parse);
    let failed = |place: usize| {
        let event = &events[place];
        kind(place) == Some(Kind::Error)
            || event["label"] == "Error"
            || event["exit"].as_i64().is_some_and(|code| code != 0)
    };
    let inferred = |place: usize| {
        let link = events[place]["link"].as_str();
        link.is_some_and(|link| link.starts_with("Inferred"))
    };
    let node = |place: usize| -> Result<Value> {
        let event = &events[place];
        let branch = below(place)
            .iter()
            .flat_map(|&child| std::iter::once(child).chain(below(child).iter().copied()));
        let content: Vec<usize> = std::iter::once(place)
            .chain(branch)
            .filter(|&part| {
                events[part]["bytes"].is_i64() && events[part]["counted"] != Value::Bool(false)
            })
            .collect();
        let bytes = |parts: &dyn Fn(&Value) -> bool| -> i64 {
            let events = content.iter().map(|&part| &events[part]);
            let chosen = events.filter(|event| parts(event));
            chosen.filter_map(|event| event["bytes"].as_i64()).sum()
        };
        let direction =
            |incoming| (!content.is_empty()).then(|| bytes(&|e| e["incoming"] == incoming));
        // A call ends where its first result is logged.
        let result = kind(place).is_some_and(Kind::is_tool).then(|| {
            let results = below(place).iter();
            results
                .copied()
                .find(|&child| kind(child) == Some(Kind::ToolResult))
        });
        let elapsed = result.flatten().and_then(|result| {
            let [start, end] = [event, &events[result]].map(|event| event["time"].as_i64());
            (end >= start).then(|| Some(end? - start?)).flatten()
        });
        let linked = |part: &usize| {
            let above = parent(*part).and_then(|id| places.get(&id));
            inferred(*part) || above.is_some_and(|&above| inferred(above))
        };
        let mut node = breakdown(&Usage::deserialize(&event["usage"])?);
        let children: Vec<i64> = below(place).iter().map(|&child| ids[child]).collect();
        node["children"] = json!(children);
        node["failed"] = json!(failed(place) || below(place).iter().any(|&child| failed(child)));
        node["elapsed"] = json!(elapsed);
        node["sent"] = json!(direction(false));
        node["received"] = json!(direction(true));
        node["mix"] = json!(CLASSES.map(|class| bytes(&|e| e["content"] == class)));
        node["inferred"] = json!(content.iter().any(linked));
        Ok(node)
    };
    (0..events.len())
        .map(node)
        .collect::<Result<Vec<_>>>()
        .map(Value::Array)
}

/// The parts of a usage that the log does not count itself. A difference that the counted parts do
/// not allow is left out.
pub(super) fn breakdown(usage: &Usage) -> Value {
    let Usage {
        input,
        output,
        read,
        write,
        reasoning,
        total,
        ..
    } = *usage;
    let other = match (output, reasoning) {
        (Some(output), Some(reasoning)) if reasoning <= output => Some(output - reasoning),
        _ => None,
    };
    let inconsistent = matches!((input, output, total), (Some(i), Some(o), Some(t)) if t - i != o)
        || matches!((input, read), (Some(input), Some(read)) if read > input)
        || matches!((input, write), (Some(input), Some(write)) if write > input - read.unwrap_or(0))
        || matches!((output, reasoning), (Some(output), Some(part)) if part > output);
    let uncached = uncached(input, read, write);
    json!({"uncached": uncached, "other": other, "inconsistent": inconsistent})
}

pub(super) fn uncached(input: Option<i64>, read: Option<i64>, write: Option<i64>) -> Option<i64> {
    let (input, read, write) = (input?, read?, write?);
    (read <= input && write <= input - read).then(|| input - read - write)
}
