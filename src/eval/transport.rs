use super::*;
use crate::infra::http::{self, Counted, Meter};
use http_body_util::{BodyExt, Full};
use hyper::{Request, body::Bytes};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Instant,
};
use tokio::net::TcpStream;

// A fixed 64 × 64 blue PNG. Nothing is read from the user's device.
pub(super) const TILE: &str = "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAAb0lEQVR4nO3PAQkAAAyEwO9feoshgnABdNvJ8QUNyPEFDcjxBQ3I8QUNyPEFDcjxBQ3I8QUNyPEFDcjxBQ3I8QUNyPEFDcjxBQ3I8QUNyPEFDcjxBQ3I8QUNyPEFDcjxBQ3I8QUNyPEFDcjxBQ2oPcf88OIhvJ6vAAAAAElFTkSuQmCC";

fn payload(c: &Config, p: &Probe) -> Value {
    let data = format!("data:image/png;base64,{TILE}");
    let mut body = match c.protocol.as_str() {
        "Messages" => {
            let mut content = vec![json!({"type":"text","text":p.prompt})];
            if p.image {
                content.push(json!({"type":"image","source":{"type":"base64","media_type":"image/png","data":TILE}}));
            }
            json!({"model":c.model,"max_tokens":p.limit,"messages":[{"role":"user","content":content}]})
        }
        "Gemini" => {
            let mut parts = vec![json!({"text":p.prompt})];
            if p.image {
                parts.push(json!({"inline_data":{"mime_type":"image/png","data":TILE}}));
            }
            json!({"contents":[{"role":"user","parts":parts}],"generationConfig":{"maxOutputTokens":p.limit}})
        }
        "Responses" => {
            let mut content = vec![json!({"type":"input_text","text":p.prompt})];
            if p.image {
                content.push(json!({"type":"input_image","image_url":data}));
            }
            json!({"model":c.model,"store":false,"max_output_tokens":p.limit,"input":[{"role":"user","content":content}]})
        }
        _ => {
            let content = if p.image {
                json!([{"type":"text","text":p.prompt},{"type":"image_url","image_url":{"url":data}}])
            } else {
                json!(p.prompt)
            };
            json!({"model":c.model,"max_completion_tokens":p.limit,"messages":[{"role":"user","content":content}]})
        }
    };
    if let Some(t) = c.temperature {
        if c.protocol == "Gemini" {
            body["generationConfig"]["temperature"] = json!(t)
        } else {
            body["temperature"] = json!(t)
        }
    }
    body
}

fn decode_usage(v: &Value, s: &mut Sample) -> Result<()> {
    const LIMIT: u64 = 1_000_000_000;
    for path in [
        "/usage",
        "/usageMetadata",
        "/usage/prompt_tokens_details",
        "/usage/input_tokens_details",
    ] {
        ensure!(
            v.pointer(path).is_none_or(Value::is_object),
            "Invalid usage"
        );
    }
    let count = |paths: &[&str]| -> Result<Option<u64>> {
        let mut value = None;
        for path in paths {
            if let Some(raw) = v.pointer(path) {
                let n = raw
                    .as_u64()
                    .filter(|&n| n <= LIMIT)
                    .context("Invalid usage")?;
                ensure!(value.is_none_or(|previous| previous == n), "Invalid usage");
                value = Some(n);
            }
        }
        Ok(value)
    };
    let input = count(&[
        "/usage/input_tokens",
        "/usage/prompt_tokens",
        "/usageMetadata/promptTokenCount",
    ])?;
    // Messages reports cache tokens separately. Other providers include
    // cached reads in the prompt count.
    let read = count(&["/usage/cache_read_input_tokens"])?;
    let write = count(&["/usage/cache_creation_input_tokens"])?;
    let cached = count(&[
        "/usage/cache_read_input_tokens",
        "/usage/prompt_tokens_details/cached_tokens",
        "/usage/input_tokens_details/cached_tokens",
        "/usageMetadata/cachedContentTokenCount",
    ])?;
    let cache = cached.unwrap_or(0) + write.unwrap_or(0);
    let input = input.map(|i| i + read.unwrap_or(0) + write.unwrap_or(0));
    let known_input = input.unwrap_or(cache);
    ensure!((cache..=LIMIT).contains(&known_input), "Invalid usage");

    let mut output = count(&[
        "/usage/output_tokens",
        "/usage/completion_tokens",
        "/usageMetadata/candidatesTokenCount",
    ])?;
    let total = count(&["/usageMetadata/totalTokenCount", "/usage/total_tokens"])?;
    if let Some(total) = total {
        ensure!(total >= known_input + output.unwrap_or(0), "Invalid usage");
        if let Some(i) = input {
            // Gemini totals can include thinking tokens outside the candidate count.
            ensure!(
                output.is_none_or(|o| i + o == total)
                    || v.pointer("/usageMetadata/totalTokenCount").is_some(),
                "Invalid usage"
            );
            output = Some(total - i);
        }
    }
    s.input = input;
    s.output = output;
    s.total = total;
    s.cached = cached;
    s.written = write;
    Ok(())
}

fn decode_answer(v: &Value, s: &mut Sample, key: &str) -> String {
    let pick = |names: &[&str]| {
        names
            .iter()
            .find_map(|p| v.pointer(p)?.as_str())
            .unwrap_or("")
    };
    let safe = |value: &str| {
        if deck::safe(value) && (key.is_empty() || !value.contains(key)) {
            value.to_owned()
        } else {
            String::new()
        }
    };
    s.returned = safe(pick(&["/model", "/modelVersion"]));
    s.fingerprint = safe(pick(&["/system_fingerprint", "/systemFingerprint"]));
    let reason = pick(&[
        "/choices/0/finish_reason",
        "/stop_reason",
        "/candidates/0/finishReason",
        "/status",
    ]);
    let mut text = pick(&["/choices/0/message/content", "/output_text"]).to_string();
    let mut parts = |a: &Value| {
        for part in a.as_array().into_iter().flatten() {
            if part["type"] == "refusal" {
                s.state = "Refused".into();
            }
            if part["thought"] != true
                && let Some(t) = part["text"].as_str()
            {
                text.push_str(t)
            }
        }
    };
    parts(&v["content"]);
    parts(&v["candidates"][0]["content"]["parts"]);
    for item in v["output"].as_array().into_iter().flatten() {
        parts(&item["content"])
    }
    if matches!(
        reason,
        "length" | "max_tokens" | "MAX_TOKENS" | "incomplete"
    ) {
        s.state = "Truncated".into()
    }
    if matches!(
        reason,
        "content_filter" | "refusal" | "SAFETY" | "BLOCKLIST"
    ) || !v["choices"][0]["message"]["refusal"].is_null()
        || !v["promptFeedback"]["blockReason"].is_null()
    {
        s.state = "Refused".into()
    }
    if !v["choices"][0]["message"]["tool_calls"].is_null() || reason == "tool_use" {
        s.state = "Unexpected tool".into()
    }
    text
}

/// Read the usage and the answer of one reply. The state is set when it cannot be scored.
pub(super) fn decode(v: &Value, s: &mut Sample, key: &str) -> String {
    if decode_usage(v, s).is_err() {
        s.state = "Invalid usage".into();
        return String::new();
    }
    decode_answer(v, s, key)
}

async fn exchange(
    c: &Config,
    p: &Probe,
    key: &str,
    meter: Arc<Meter>,
    s: &mut Sample,
    start: Instant,
) -> Result<String> {
    let url = url::Url::parse(&c.endpoint())?;
    // IPv6 brackets belong to the HTTP authority, not the TCP or TLS host.
    let host = url
        .host_str()
        .context("Invalid host")?
        .trim_matches(['[', ']']);
    let mut req = Request::post(url.path())
        .header(
            "host",
            &url[url::Position::BeforeHost..url::Position::AfterPort],
        )
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .header("accept-encoding", "identity")
        .header("connection", "close");
    if c.protocol == "Messages" {
        req = req.header("anthropic-version", "2023-06-01")
    }
    if !key.is_empty() {
        req = match c.protocol.as_str() {
            "Gemini" => req.header("x-goog-api-key", key),
            "Messages" => req.header("x-api-key", key),
            _ => req.header("authorization", format!("Bearer {key}")),
        }
    }
    let req = req.body(Full::new(Bytes::from(serde_json::to_vec(&payload(c, p))?)))?;
    let raw =
        TcpStream::connect((host, url.port_or_known_default().context("Invalid port")?)).await?;
    s.ip = raw.peer_addr()?.ip().to_string();
    let socket = Counted(raw, meter);
    let resp = if url.scheme() == "https" {
        let tls = tokio_native_tls::TlsConnector::from(
            tokio_native_tls::native_tls::TlsConnector::new()?,
        );
        http::send(tls.connect(host, socket).await?, req).await?
    } else {
        http::send(socket, req).await?
    };
    let (meta, mut body) = resp.into_parts();
    s.code = meta.status.as_u16();
    let mut bytes = vec![];
    while let Some(frame) = body.frame().await {
        if let Ok(chunk) = frame?.into_data() {
            if bytes.is_empty() && !chunk.is_empty() {
                s.first_ms = Some(start.elapsed().as_millis() as u64);
            }
            ensure!(
                bytes.len() + chunk.len() <= 2 * 1024 * 1024,
                "Oversized reply"
            );
            bytes.extend_from_slice(&chunk)
        }
    }
    if !meta.status.is_success() {
        s.state = match s.code {
            401 | 403 => "Authorization failed".into(),
            429 => "Rate limited".into(),
            400 | 413 | 422 => "Unsupported or restricted".into(),
            _ => format!("HTTP {}", s.code),
        };
        return Ok(String::new());
    }
    let encoding = meta
        .headers
        .get("content-encoding")
        .and_then(|x| x.to_str().ok())
        .unwrap_or("");
    let bytes = http::decode(&bytes, encoding)?;
    let v: Value = serde_json::from_slice(&bytes)?;
    Ok(decode(&v, s, key))
}

pub(super) async fn ask(c: &Config, p: &Probe, key: &str) -> Sample {
    let mut s = Sample {
        at: now(),
        probe: p.id.clone(),
        ..Default::default()
    };
    let meter = Arc::new(Meter::default());
    let start = Instant::now();
    let result = tokio::time::timeout(
        Duration::from_secs(c.timeout.into()),
        exchange(c, p, key, meter.clone(), &mut s, start),
    )
    .await;
    s.elapsed = start.elapsed().as_millis() as u64;
    s.sent = meter.sent.load(Ordering::Relaxed);
    s.received = meter.received.load(Ordering::Relaxed);
    match result {
        Ok(Ok(text)) if s.state.is_empty() => s.extract(p, &text, c.details),
        Ok(Ok(_)) => (),
        Ok(Err(_)) => {
            s.state = if s.code == 0 {
                "Connection failed"
            } else {
                "Invalid response"
            }
            .into()
        }
        Err(_) => s.state = "Timeout".into(),
    }
    s
}
