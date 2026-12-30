mod format;

use super::{
    App, Author, Cursor, Event, Usage, V, author, content, content_bytes, project, set, string,
    text,
};
use anyhow::Result;
pub(super) use format::personal;
pub(crate) use format::{
    is_later as codex_is_later, limited_models, measured as codex_measured, thread as codex_thread,
};

// Count the embedded representation only. A local path, URL or file
// reference does not tell us how many bytes were sent.
fn embedded(v: &V) -> Option<&str> {
    let (_, body) = v.as_str()?.strip_prefix("data:")?.split_once(";base64,")?;
    Some(body)
}
// A forked rollout starts with a copy of its ancestors' history. Its own counters go on from the
// total there.
pub(super) fn copied(c: &mut Cursor, row: &V) -> bool {
    if format::owns(c, row) {
        return false;
    }
    let total = &row["payload"]["info"]["total_token_usage"];
    if !total.is_null() {
        c.cumulative = Usage::from(total, App::Codex);
    }
    true
}
/// Codex logs each user prompt in up to three ways; `way` indexes the channel so matching rows
/// share a per-turn key.
fn prompt(c: &mut Cursor, way: usize, row: &V) -> Option<Event> {
    if author(App::Codex, row) == Author::Local {
        return None;
    }
    let key = message(&c.turn, &mut c.messages[way]);
    let mut e = Event::new("Prompt", "User input", &key);
    e.bytes = content_bytes(content(App::Codex, row));
    Some(e)
}
/// Codex logs each reply in two ways; outside a turn, only their shared `id` deduplicates them.
fn reply(c: &mut Cursor, way: usize, id: &V, content: &V) -> Event {
    let key = if c.turn.is_empty() {
        text(id).into()
    } else {
        message(&c.turn, &mut c.replies[way])
    };
    let mut e = Event::new("Reply", "Assistant message", &key);
    e.bytes = content_bytes(content);
    e
}
/// What ran for a call, which can be one of many in a script.
fn execution(p: &V, label: &str) -> Event {
    let it = &p["item"];
    let mut e = Event::call("Execution", label, text(&it["id"]));
    e.started_at_ms = p["started_at_ms"].as_i64().filter(|v| *v >= 0);
    e.duration = it["duration"]["secs"]
        .as_i64()
        .and_then(|s| s.checked_mul(1000))
        .and_then(|ms| {
            ms.checked_add(
                it["duration"]["nanos"]
                    .as_i64()
                    .unwrap_or(0)
                    .saturating_add(500_000)
                    / 1_000_000,
            )
        });
    e
}
fn message(turn: &str, earlier: &mut usize) -> String {
    let nth = *earlier;
    *earlier += 1;
    if nth == 0 || turn.is_empty() {
        turn.into()
    } else {
        later_message(turn, nth)
    }
}
/// The key of a message that is not the first of its turn, from the key of the first one.
pub(crate) fn later_message(first: &str, earlier: usize) -> String {
    format!("{first}:{earlier}")
}
pub(super) fn parse(c: &mut Cursor, row: &V) -> Vec<Event> {
    let p = &row["payload"];
    let typ = text(&p["type"]);
    let kind = text(&row["type"]);
    if kind == "session_meta" {
        let id = string(&p["id"]);
        let first = c.thread.is_empty();
        if !id.is_empty() && id != c.thread {
            *c = Cursor {
                thread: id,
                ..Default::default()
            }
        }
        if first {
            c.own_from = p["subagent_history_start_ordinal"].as_u64().unwrap_or(0);
            c.forked_from = string(&p["forked_from_id"]);
        }
        c.project = project(&p["cwd"]);
        set(&mut c.version, &p["cli_version"]);
        set(&mut c.provider, &p["model_provider"]);
        set(
            &mut c.parent,
            &p["source"]["subagent"]["thread_spawn"]["parent_thread_id"],
        );
        set(&mut c.parent, &p["parent_thread_id"]);
        return vec![];
    }
    if let Some(id) = p["thread_id"].as_str() {
        if c.thread.is_empty() {
            c.thread = id.into()
        } else if id != c.thread {
            return vec![];
        }
    }
    let turn = format::turn(c, p);
    if !turn.is_empty() && c.turn != turn {
        c.turn = turn.into();
        c.turn_start = None;
        c.modern = false;
        c.messages = Default::default();
        c.replies = Default::default();
        c.root_turn.clear();
        c.pending.clear();
        c.last_response.clear();
    }
    set(&mut c.root_turn, &p["root_turn_id"]);
    let e = match (kind, typ) {
        ("event_msg", "thread_settings_applied") => {
            set(&mut c.requested, &p["thread_settings"]["model"]);
            c.model = c.requested.clone();
            set(&mut c.provider, &p["thread_settings"]["model_provider_id"]);
            return vec![];
        }
        ("event_msg", "task_started") => {
            c.last_response.clear();
            return vec![];
        }
        ("turn_context", _) => {
            set(&mut c.requested, &p["model"]);
            c.model = c.requested.clone();
            set(&mut c.effort, &p["effort"]);
            if c.project.is_empty() {
                c.project = project(&p["cwd"])
            }
            let mut e = Event::new("Context", "Turn settings", &c.turn);
            e.evidence = "turn_context.model".into();
            e
        }
        ("token_usage_record", _) => {
            let id = string(&p["response_id"]);
            // Thread totals and context-window counters use different baselines.
            c.modern = true;
            c.last_response = id.clone();
            set(&mut c.model, &p["model"]);
            let key = if id.is_empty() {
                String::new()
            } else {
                format!("response:{id}")
            };
            let mut e = Event::new("Usage", "Model response", &key);
            e.response_id = id;
            e.request = string(&p["request_id"]);
            e.reported_total = Some(p["usage"]["total_tokens"].as_i64().is_some_and(|n| n >= 0));
            e.usage = Usage::from(&p["usage"], App::Codex);
            e.observed = string(&p["model"]);
            e.returned = string(&p["response_model"]);
            e.fingerprint = string(&p["system_fingerprint"]);
            e.evidence = if e.observed.is_empty() {
                "token_usage_record"
            } else {
                "token_usage_record.model · client usage"
            }
            .into();
            e
        }
        ("event_msg", "token_count") => {
            let info = &p["info"];
            let now = Usage::from(&info["total_token_usage"], App::Codex);
            if c.modern {
                if now.total.is_some() {
                    c.cumulative = now
                }
                return vec![];
            }
            let last = Usage::from(&info["last_token_usage"], App::Codex);
            let measured = format::measured(&last);
            let totals = now.total.zip(c.cumulative.total);
            let reset = totals.is_some_and(|(now, before)| now < before);
            let mut uncertain = false;
            let usage = match (now.total, c.cumulative.total) {
                (Some(a), Some(b)) if a == b => return vec![],
                (Some(a), Some(b)) if a > b => {
                    // Forks and context compaction can introduce large baseline jumps.
                    // Prefer a complete measured response over an unexplained delta.
                    if measured == Some(true) && last.total != Some(a - b) {
                        uncertain = true;
                        last
                    } else {
                        now.delta(&c.cumulative)
                    }
                }
                // Nothing was answered.
                _ if measured == Some(false) => Usage::default(),
                // The total begins here.
                _ => last,
            };
            if now.total.is_some() {
                c.cumulative = now
            }
            let mut events = Vec::new();
            if usage.total.is_some() {
                let mut e = Event::new("Usage", "Reported usage", "");
                e.usage = usage;
                e.evidence = if uncertain {
                    "token_count · counter jump, last usage only"
                } else {
                    "token_count · no response ID"
                }
                .into();
                events.push(e);
            }
            if reset {
                events.push(Event::new("Gap", "Usage counter reset", ""));
            }
            return events;
        }
        ("response_item", "message") if text(&p["role"]) == "user" => {
            let Some(e) = prompt(c, 0, row) else {
                return vec![];
            };
            e
        }
        ("event_msg", "user_message") => {
            let Some(e) = prompt(c, 1, row) else {
                return vec![];
            };
            e
        }
        ("response_item", "message") if text(&p["role"]) == "assistant" => {
            reply(c, 0, &p["id"], &p["content"])
        }
        ("response_item", "function_call" | "custom_tool_call") => {
            let name = string(&p["name"]);
            let input = [&p["arguments"], &p["input"]];
            let input = input
                .into_iter()
                .find(|v| v.is_string())
                .unwrap_or(&V::Null);
            Event::tool(&name, text(&p["call_id"]), input)
        }
        ("response_item", "tool_search_call") => {
            Event::tool("tool_search", text(&p["call_id"]), &p["arguments"])
        }
        (
            "response_item",
            "function_call_output" | "custom_tool_call_output" | "tool_search_output",
        ) => {
            let mut e = Event::call("Tool result", "Tool output", text(&p["call_id"]));
            e.bytes = content_bytes(&p["output"]);
            if let Some(blocks) = p["output"].as_array().filter(|v| v.len() <= 64) {
                e.blocks = blocks
                    .iter()
                    .filter_map(|b| b["text"].as_str().map(str::len))
                    .collect();
            }
            e
        }
        ("event_msg", "item_completed") => {
            let it = &p["item"];
            let id = text(&it["id"]);
            match text(&it["type"]) {
                "UserMessage" => {
                    let Some(e) = prompt(c, 2, row) else {
                        return vec![];
                    };
                    e
                }
                "AgentMessage" => reply(c, 1, &it["id"], &it["content"]),
                "CommandExecution" => {
                    let mut e = execution(p, &format!("Command · {}", text(&it["status"])));
                    e.exit = it["exit_code"].as_i64();
                    e
                }
                // The result of a script does not tell which of its tools failed.
                "McpToolCall" | "DynamicToolCall" => {
                    let label = match text(&it["status"]) {
                        "failed" => "Error",
                        "completed" => "Complete",
                        status => status,
                    };
                    execution(p, label)
                }
                "ImageView" => Event::new("Image", "Local image view", id),
                "FileChange" => Event::new("File", "Local file change", id),
                "SubAgentActivity" => {
                    let mut e = Event::new("Subagent", "Child thread", id);
                    e.call = string(&it["agent_thread_id"]);
                    e
                }
                _ => return vec![],
            }
        }
        (
            "event_msg",
            "exec_approval_request" | "apply_patch_approval_request" | "request_permissions",
        ) => Event::call("Approval", "Approval requested", text(&p["call_id"])),
        ("event_msg", "error") => Event::new("Error", "Client error", ""),
        ("event_msg", "task_complete" | "turn_aborted") => {
            if !format::ends(c, p) {
                return vec![];
            }
            let mut e = Event::new(
                "Turn",
                if typ == "turn_aborted" {
                    "Aborted"
                } else if p["error"].is_null() {
                    "Complete"
                } else {
                    "Error"
                },
                &c.turn,
            );
            e.turn_start = c.turn_start.clone();
            e.started_at_ms = c.turn_start.as_ref().map(|s| s.time);
            e.duration = p["duration_ms"].as_i64().filter(|n| *n >= 0);
            e.first_token_ms = p["time_to_first_token_ms"].as_i64().filter(|n| *n >= 0);
            e
        }
        _ => return vec![],
    };
    let is_reply = e.kind == "Reply";
    let output = e.kind == "Tool result";
    let extract = (e.kind == "Prompt" || is_reply) && kind == "response_item";
    let mut result = vec![e];
    if extract {
        for (i, block) in p["content"].as_array().into_iter().flatten().enumerate() {
            let (label, value) = match text(&block["type"]) {
                "input_image" | "output_image" => ("Image block", &block["image_url"]),
                "input_file" | "output_file" => ("Document block", &block["file_data"]),
                _ => continue,
            };
            let Some(body) = embedded(value) else {
                continue;
            };
            let key = if c.turn.is_empty() {
                String::new()
            } else {
                format!("{}:{i}:{}", c.turn, blake3::hash(body.as_bytes()))
            };
            let mut block = Event::new(
                if is_reply {
                    "Response attachment"
                } else {
                    "Attachment"
                },
                label,
                &key,
            );
            block.bytes = Some(body.len() as i64);
            block.evidence = "Encoded transcript block".into();
            result.push(block);
        }
    }
    if output {
        let call = result[0].call.clone();
        for (i, block) in p["output"].as_array().into_iter().flatten().enumerate() {
            if block["type"] == "input_image"
                && let Some(body) = embedded(&block["image_url"])
            {
                result.push(Event::tool_image(&call, i, body.len()));
            }
        }
    }
    if kind == "response_item" {
        // A delayed item or an automatic compaction must not replace the active turn.
        for item in &mut result {
            if turn.is_empty() {
                item.turn = string(format::nested(p));
            }
            item.response_id = string(&p["response_id"]);
            item.request = string(&p["request_id"]);
        }
        if format::is_early(c, p) {
            result.retain(|item| item.kind != "Prompt");
        }
    }
    result
}

// Codex can rewrite timestamps while copying a complete turn into a fork.
// Only global turn UUIDs can move an event out of its thread namespace.
pub(crate) fn codex_identity(e: &Event, row: &V) -> Result<Option<String>> {
    if !format::is_uuid(&e.turn) {
        return Ok(None);
    }
    let Some(key) = e
        .key
        .strip_prefix(&format!("Codex|{}|{}|", e.thread, e.kind))
    else {
        return Ok(None);
    };
    let key = if key.starts_with("line:") {
        let mut hash = blake3::Hasher::new();
        if e.kind == "Usage" && row["payload"]["info"]["total_token_usage"]["total_tokens"].is_i64()
        {
            serde_json::to_writer(&mut hash, &row["payload"]["info"])?;
        } else if let Some(n) = row["ordinal"].as_u64() {
            hash.update(&n.to_le_bytes());
            serde_json::to_writer(&mut hash, &row["payload"])?;
        } else {
            return Ok(None);
        }
        hash.finalize().to_hex().to_string()
    } else {
        key.to_owned()
    };
    Ok(Some(format!("Codex|turn={}|{}|{key}", e.turn, e.kind)))
}
