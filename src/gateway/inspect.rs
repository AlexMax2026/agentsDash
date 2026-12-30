use anyhow::{Result, ensure};
use serde_json::Value;

pub(super) fn part(v: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| v.pointer(key)?.as_str().filter(|s| !s.is_empty()))
        .unwrap_or("")
        .chars()
        .take(256)
        .collect()
}
fn fragments(v: &Value, s: &mut String) {
    match v {
        Value::Array(a) => {
            for e in a {
                fragments(e, s)
            }
        }
        Value::Object(o) => {
            for (k, e) in o {
                if matches!(
                    k.as_str(),
                    "text"
                        | "delta"
                        | "partial_json"
                        | "arguments"
                        | "content"
                        | "input"
                        | "output"
                        | "name"
                        | "refusal"
                        | "functionCall"
                        | "args"
                ) || e.is_array()
                    || e.is_object()
                {
                    fragments(e, s)
                }
            }
        }
        Value::String(t) => s.push_str(t),
        _ => (),
    }
}
#[derive(Default)]
pub(super) struct Observed {
    pub(super) model: String,
    pub(super) response: String,
    pub(super) content: String,
    pub(super) gemini_reply: String,
    pub(super) input: Option<i64>,
    pub(super) output: Option<i64>,
    pub(super) total: Option<i64>,
}
pub(super) fn inspect(data: &[u8], sse: bool, inspect_rules: bool) -> Result<Observed> {
    let mut observed = Observed::default();
    let text = std::str::from_utf8(data)?;
    let (mut model, mut response, mut content) = (String::new(), String::new(), String::new());
    let mut parse = |item: &str| -> Result<()> {
        if item == "[DONE]" || item.is_empty() {
            return Ok(());
        }
        let Ok(v) = serde_json::from_str::<Value>(item) else {
            ensure!(!inspect_rules || !sse, "Invalid event");
            return Ok(());
        };
        if response.is_empty() {
            response = part(&v, &["/response/id", "/message/id", "/responseId", "/id"])
        }
        if model.is_empty() {
            model = part(
                &v,
                &[
                    "/model",
                    "/response/model",
                    "/message/model",
                    "/modelVersion",
                ],
            )
        }
        for p in ["/response/usage", "/message/usage", "/usage"] {
            if let Some(values) = v.pointer(p) {
                use crate::activity::adapters::{App, Usage};
                let u = Usage::from(
                    values,
                    if p == "/message/usage" || values.get("cache_read_input_tokens").is_some() {
                        App::Claude
                    } else {
                        App::Codex
                    },
                );
                observed.input = u.input.or(observed.input);
                observed.output = u.output.or(observed.output);
                observed.total = values["total_tokens"].as_i64().or(observed.total);
            }
        }
        if let Some(u) = v.get("usageMetadata") {
            observed.input = u["promptTokenCount"].as_i64().or(observed.input);
            // Gemini counts thinking apart from the answer. Output includes it, as for every app.
            let parts = ["candidatesTokenCount", "thoughtsTokenCount"].map(|k| u[k].as_i64());
            let output = parts.into_iter().flatten().reduce(i64::saturating_add);
            observed.output = output.or(observed.output);
            observed.total = u["totalTokenCount"].as_i64().or(observed.total);
        }
        if let Some(parts) = v
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
        {
            for p in parts {
                if p["thought"] != true
                    && let Some(s) = p["text"].as_str()
                {
                    observed.gemini_reply.push_str(s);
                }
            }
        }
        if inspect_rules {
            fragments(&v, &mut content);
            // Include decoded values even for nested tool arguments with custom field names.
            fn collect(v: &Value, s: &mut String) {
                match v {
                    Value::Array(a) => {
                        for item in a {
                            collect(item, s)
                        }
                    }
                    Value::Object(a) => {
                        for item in a.values() {
                            collect(item, s)
                        }
                    }
                    Value::String(t) => {
                        s.push('\n');
                        s.push_str(t)
                    }
                    _ => (),
                }
            }
            collect(&v, &mut observed.content);
        }
        Ok(())
    };
    if sse {
        for l in text.lines() {
            if let Some(part) = l.strip_prefix("data:") {
                parse(part.trim())?
            }
        }
    } else {
        parse(text)?
    }
    if inspect_rules {
        content.push('\n');
        content.push_str(text);
    }
    observed.model = model;
    observed.response = response;
    observed.content.push_str(&content);
    if observed.total.is_none()
        && let (Some(i), Some(o)) = (observed.input, observed.output)
    {
        observed.total = i.checked_add(o);
    }
    Ok(observed)
}
