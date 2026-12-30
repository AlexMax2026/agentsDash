pub(super) mod format;

pub(crate) use format::{Used, plain_model, run_total};

use super::{App, Cursor, Event, Usage, V, content_bytes, key, project, set, string, text};

/// The label of a message that a person sent while Claude was working. Its time is when it was
/// typed, often in the middle of a call. The model gets it with the next result.
pub(crate) const QUEUED: &str = "User input · queued";

/// `Event::key` of a response with these two IDs. The message ID is kept nowhere else.
pub(crate) fn response_key(request: &str, message: &str) -> String {
    key(App::Claude, "", "Usage", &response(request, message))
}
fn response(request: &str, message: &str) -> String {
    format!("response:{request}:{message}")
}

pub(super) fn parse(c: &mut Cursor, row: &V) -> Vec<Event> {
    let sid = string(&row["sessionId"]);
    if sid.is_empty() {
        return vec![];
    }
    let agent = if text(&row["agentId"]).is_empty() {
        c.agent.clone()
    } else {
        string(&row["agentId"])
    };
    let thread = if agent.is_empty() {
        sid.clone()
    } else {
        format!("{sid}/{agent}")
    };
    if c.thread != thread {
        *c = Cursor {
            thread,
            agent: c.agent.clone(),
            provider: c.provider.clone(),
            parent: if agent.is_empty() { String::new() } else { sid },
            ..Default::default()
        };
    }
    if !row["cwd"].is_null() {
        c.project = project(&row["cwd"])
    }
    set(&mut c.version, &row["version"]);
    set(&mut c.provider, &row["provider"]);
    let id = string(&row["uuid"]);
    let msg = &row["message"];
    let mut result = Vec::new();
    match text(&row["type"]) {
        "permission_request" => result.push(Event::call(
            "Approval",
            "Approval requested",
            text(&row["toolUseID"]),
        )),
        "permission_response" => result.push(Event::call(
            "Decision",
            "Approval resolved",
            text(&row["toolUseID"]),
        )),
        "api-request" => {
            let reference = string(&row["id"]);
            c.requested = string(&row["params"]["model"]);
            if !reference.is_empty() {
                if c.request_models.len() >= 64 {
                    c.request_models.pop_first();
                }
                c.request_models
                    .insert(reference.clone(), c.requested.clone());
            }
            c.model = c.requested.clone();
            let mut e = Event::new("Request", "Client request", &reference);
            e.request = reference;
            e.evidence = "api-request.params.model".into();
            result.push(e)
        }
        "user" if format::is_unsent(row) => {}
        "attachment" if !format::is_queued(row) => {}
        "user" | "attachment" => {
            let content = format::content(row);
            for (i, b) in content.as_array().into_iter().flatten().enumerate() {
                match text(&b["type"]) {
                    "tool_result" => {
                        let mut e = Event::call(
                            "Tool result",
                            if b["is_error"] == true {
                                "Error"
                            } else {
                                "Tool output"
                            },
                            text(&b["tool_use_id"]),
                        );
                        e.request = c.links.remove(&e.call).unwrap_or_default();
                        e.bytes = content_bytes(&b["content"]);
                        if let Some((label, evidence)) = decision(row) {
                            let mut d = Event::call("Decision", label, &e.call);
                            if !e.call.is_empty() {
                                // Distinct from a permission_response Decision for the same call.
                                d.key = format!("outcome:{}", e.call);
                            }
                            d.request = e.request.clone();
                            d.evidence = evidence;
                            result.push(d)
                        }
                        let images = b["content"].as_array().into_iter().flatten().enumerate();
                        for (i, image) in images.filter(|(_, v)| v["type"] == "image") {
                            if let Some(data) = image["source"]["data"].as_str() {
                                let mut image = Event::tool_image(&e.call, i, data.len());
                                image.request = e.request.clone();
                                result.push(image)
                            }
                        }
                        result.push(e)
                    }
                    "image" | "document" => {
                        let mut e = Event::new(
                            "Attachment",
                            if b["type"] == "image" {
                                "Image block"
                            } else {
                                "Document block"
                            },
                            &format!("{id}:{i}"),
                        );
                        e.bytes = content_bytes(&b["source"]["data"]);
                        e.evidence = "Encoded transcript block".into();
                        result.push(e)
                    }
                    _ => {}
                }
            }
            if format::is_prompt(row) {
                let queued = format::is_queued(row);
                let prompt = string(&row["promptId"]);
                // A queued message belongs to the turn that was running.
                if !queued && (prompt.is_empty() || prompt != c.turn) {
                    c.turn = if prompt.is_empty() {
                        id.clone()
                    } else {
                        prompt
                    };
                    c.requested.clear();
                    c.model.clear();
                    c.last_response.clear();
                    c.effort.clear();
                }
                let label = if queued { QUEUED } else { "User input" };
                let mut e = Event::new("Prompt", label, &id);
                e.bytes = content_bytes(content);
                result.insert(0, e)
            }
        }
        "assistant" if format::is_note(row) => {}
        "assistant" if format::is_failure(row) => {
            result.push(Event::new("Error", "Client error", &id))
        }
        "assistant" => {
            let model = string(&msg["model"]);
            c.requested = c
                .request_models
                .get(text(&row["requestRef"]))
                .cloned()
                .unwrap_or_default();
            set(&mut c.requested, &row["requestedModel"]);
            c.effort = string(&row["effort"]);
            c.model = model.clone();
            let rid = string(&row["requestId"]);
            let mid = string(&msg["id"]);
            let reference = string(&row["requestRef"]);
            let key = if !rid.is_empty() || !mid.is_empty() {
                response(&rid, &mid)
            } else if !reference.is_empty() {
                format!("ref:{reference}")
            } else {
                id.clone()
            };
            let mut usage = Event::new("Usage", "Model response", &key);
            usage.response_id = rid.clone();

            usage.request = if !reference.is_empty() {
                reference
            } else if !rid.is_empty() {
                rid
            } else {
                mid
            };
            c.last_response = usage.request.clone();
            usage.returned = model;
            usage.fingerprint = string(&msg["system_fingerprint"]);
            usage.usage = Usage::from(&msg["usage"], App::Claude);
            usage.usage.unfinished = format::unfinished(row);
            usage.evidence = "requestedModel / message.model".into();
            result.push(usage);
            for (i, b) in msg["content"].as_array().into_iter().flatten().enumerate() {
                let mut e = match text(&b["type"]) {
                    "text" => {
                        let mut e = Event::new("Reply", "Assistant message", &format!("{id}:{i}"));
                        e.bytes = content_bytes(&b["text"]);
                        e
                    }
                    "tool_use" | "server_tool_use" => {
                        let name = string(&b["name"]);
                        Event::tool(&name, text(&b["id"]), &b["input"])
                    }
                    _ => continue,
                };
                e.request = c.last_response.clone();
                if !e.call.is_empty() {
                    if c.links.len() >= 512 {
                        c.links.pop_first();
                    }
                    c.links.insert(e.call.clone(), e.request.clone());
                }
                result.push(e);
            }
        }
        _ => {}
    }
    for e in &mut result {
        e.source_session = format::copied_from(row).into();
    }
    result
}

// Claude Code logs the permission outcome on the tool_result row, never the pending request.
// Automatic approvals (source "config") are not decisions; an interrupted or cancelled
// call is not a denial, but an approval given before the interruption still counts.
fn decision(row: &V) -> Option<(&'static str, String)> {
    let kind = text(&row["toolDenialKind"]);
    let outcome = &row["permissionDecision"];
    let (verdict, source) = (text(&outcome["decision"]), text(&outcome["source"]));
    let denial = format!("toolDenialKind={}", string(&row["toolDenialKind"]));
    let by = format!("permissionDecision.source={}", string(&outcome["source"]));
    match (kind, verdict, source) {
        ("user-rejected", ..) => Some(("Rejected by user", denial)),
        ("permission-rule", _, "hook") => Some(("Denied by hook", denial)),
        ("permission-rule", ..) => Some(("Denied by permission rule", denial)),
        (k, ..) if k.starts_with("automode-") => Some(("Denied by auto mode", denial)),
        ("interrupted" | "cancelled", "reject", _) => None,
        (_, "reject", _) => Some(("Denied", "permissionDecision.decision=reject".into())),
        (_, "accept", "user_permanent") => Some(("Approved by user · always", by)),
        (_, "accept", s) if s.starts_with("user_") => Some(("Approved by user", by)),
        (_, "accept", "hook") => Some(("Approved by hook", by)),
        _ => None,
    }
}
