use super::{
    archive::body,
    config::{CLIENTS, Config, ROUTES, Rule, load},
    inspect::{inspect, part},
    storage::open,
};
use crate::infra::{
    http::{Counted, LIMIT, Meter, decode, send},
    now,
    paths::Paths,
    secrets::{route, signature},
    signal::Signal,
};
use anyhow::{Context, Result, ensure};
use futures_util::stream;
use http_body_util::{BodyExt, Full, StreamBody, combinators::UnsyncBoxBody};
use hyper::{
    HeaderMap, Request, Response,
    body::{Bytes, Frame, Incoming},
    header,
};
use rusqlite::params;
use serde_json::Value;
use std::{
    io,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use tokio::{
    net::TcpStream,
    sync::{Semaphore, mpsc, oneshot},
    time::{sleep, timeout},
};

pub(super) type Body = UnsyncBoxBody<Bytes, io::Error>;
type Reply = oneshot::Sender<Response<Body>>;
type Stream = mpsc::Sender<io::Result<Frame<Bytes>>>;
fn full(bytes: Bytes) -> Body {
    Full::new(bytes)
        .map_err(|never| match never {})
        .boxed_unsync()
}
pub(super) fn reject(code: u16, text: &str) -> Response<Body> {
    Response::builder()
        .status(code)
        .header("content-type", "application/json")
        .body(full(Bytes::from(
            serde_json::json!({"error":{"type":"agentsdash","message":text}}).to_string(),
        )))
        .unwrap()
}

fn field<'a>(h: &'a HeaderMap, k: &str) -> &'a str {
    h.get(k).and_then(|x| x.to_str().ok()).unwrap_or("")
}
fn clean(h: &mut HeaderMap) {
    let named = field(h, "connection")
        .split(',')
        .map(|s| s.trim().to_owned())
        .collect::<Vec<_>>();
    for n in named {
        h.remove(n);
    }
    for name in [
        "host",
        "connection",
        "proxy-authorization",
        "proxy-authenticate",
        "keep-alive",
        "transfer-encoding",
        "content-length",
        "upgrade",
        "te",
        "trailer",
        "expect",
        "accept-encoding",
        "forwarded",
        "x-forwarded-for",
        "x-forwarded-host",
        "x-agentsdash-session",
        "x-agentsdash-project",
        "referer",
        "cookie",
        "set-cookie",
    ] {
        h.remove(name);
    }
}

struct Flight {
    paths: Paths,
    cfg: Config,
    id: i64,
    app: String,
    model: String,
    session: String,
    project: String,
    meter: Arc<Meter>,
    start: i64,
    received: usize,
    delivered: usize,
    reply: Option<Reply>,
    stream: Option<Stream>,
    // Tells the gateway that a review was opened or closed.
    signal: Arc<Signal>,
}
impl Flight {
    fn rules(&self, side: &str) -> impl Iterator<Item = (usize, &Rule)> {
        self.cfg.rules.iter().enumerate().filter(move |(_, r)| {
            (r.app.is_empty() || r.app == self.app)
                && (r.direction == "Both" || r.direction == side)
                && (r.model.is_empty() || r.model == self.model)
                && (r.session.is_empty() || r.session == self.session)
                && (r.project.is_empty() || r.project == self.project)
        })
    }
    fn respond(&mut self, response: Response<Body>) -> Result<()> {
        self.reply
            .take()
            .context("Already sent")?
            .send(response)
            .map_err(|_| anyhow::anyhow!("Client closed"))
    }
    async fn gate(&mut self, side: &str, bytes: &[u8], text: &str) -> Result<bool> {
        let text = text.to_lowercase();
        let hit = self
            .rules(side)
            .filter(|(_, r)| text.contains(&r.keyword.to_lowercase()))
            .max_by_key(|(_, r)| r.action == "Block")
            .map(|(i, r)| (i + 1, r.action == "Block"));
        let db = open(&self.paths)?;
        if self.cfg.dev || hit.is_some_and(|(_, block)| !block) {
            body(&db, &self.paths, self.id, side, bytes)?;
        }
        let Some((index, block)) = hit else {
            return Ok(true);
        };
        let mut outcome = "Blocked".to_string();
        if !block {
            let deadline = now() + i64::from(self.cfg.timeout) * 1000;
            db.execute(
                "INSERT INTO reviews VALUES(?,?,?,?,'')",
                params![self.id, side, deadline, index as i64],
            )?;
            db.execute(
                "UPDATE flows SET status=?,detail=? WHERE id=?",
                params![format!("Review {side}"), format!("Rule {index}"), self.id],
            )?;
            self.signal.wake();
            loop {
                let answer: String = db.query_row(
                    "SELECT answer FROM reviews WHERE flow=? AND side=?",
                    params![self.id, side],
                    |r| r.get(0),
                )?;
                if !answer.is_empty() {
                    outcome = answer;
                    break;
                }
                if now() >= deadline
                    || self.reply.as_ref().is_none_or(Reply::is_closed)
                    || !load(&db)?.enabled
                {
                    db.execute(
                        "UPDATE reviews SET answer='Expired' WHERE flow=? AND side=? AND answer=''",
                        params![self.id, side],
                    )?;
                    outcome = "Expired".into();
                    break;
                }
                sleep(Duration::from_millis(140)).await;
            }
            self.signal.wake();
            if !self.cfg.dev {
                db.execute(
                    "DELETE FROM bodies WHERE flow=? AND side=?",
                    params![self.id, side],
                )?;
            }
            if outcome == "Allowed" {
                return Ok(true);
            }
        }
        db.execute(
            "UPDATE flows SET detail=? WHERE id=?",
            params![format!("{side} · Rule {index} · {outcome}"), self.id],
        )?;
        self.respond(reject(
            if outcome == "Expired" { 408 } else { 403 },
            &format!("agentsDash · {side} · {outcome}"),
        ))?;
        Ok(false)
    }
    fn update(&self, status: &str, done: bool) -> Result<()> {
        let db = open(&self.paths)?;
        db.execute("UPDATE flows SET status=?,sent=?,received=?,download=?,delivered=?,elapsed=? WHERE id=?",params![status,self.meter.sent.load(Ordering::Relaxed) as i64,self.meter.received.load(Ordering::Relaxed) as i64,self.received as i64,self.delivered as i64,if done{(now()-self.start).max(1)}else{0},self.id])?;
        if done {
            db.execute(
                "UPDATE reviews SET answer='Interrupted' WHERE flow=? AND answer=''",
                [self.id],
            )?;
            if !self.cfg.dev {
                db.execute("DELETE FROM bodies WHERE flow=?", [self.id])?;
            }
            self.signal.wake();
        }
        Ok(())
    }
    async fn run(
        &mut self,
        mut req: Request<Full<Bytes>>,
        up: Vec<u8>,
        url: url::Url,
    ) -> Result<&'static str> {
        let guarded = self.rules("Up").next().is_some();
        let content = inspect(&up, false, guarded)?.content;
        if guarded && !up.is_empty() {
            serde_json::from_slice::<Value>(&up)?;
        }
        if !self.gate("Up", &up, &content).await? {
            return Ok("Blocked up");
        }
        ensure!(
            !self.reply.as_ref().is_none_or(Reply::is_closed),
            "Caller gone"
        );
        self.update("Connecting", false)?;
        let host = url.host_str().context("Invalid origin")?;
        let socket = timeout(
            Duration::from_secs(20),
            TcpStream::connect((host, url.port_or_known_default().unwrap())),
        )
        .await??;
        let ip = socket.peer_addr()?.ip().to_string();
        open(&self.paths)?.execute("UPDATE flows SET ip=? WHERE id=?", params![ip, self.id])?;
        let socket = Counted(socket, self.meter.clone());
        clean(req.headers_mut());
        req.headers_mut().insert(
            header::HOST,
            url[url::Position::BeforeHost..url::Position::AfterPort].parse()?,
        );
        req.headers_mut()
            .insert(header::CONNECTION, "close".parse()?);
        req.headers_mut()
            .insert(header::ACCEPT_ENCODING, "identity".parse()?);
        let resp = if url.scheme() == "https" {
            let tls = tokio_native_tls::TlsConnector::from(
                tokio_native_tls::native_tls::TlsConnector::new()?,
            );
            send(tls.connect(host, socket).await?, req).await?
        } else {
            send(socket, req).await?
        };
        let (mut meta, mut incoming) = resp.into_parts();
        let sse = field(&meta.headers, "content-type").starts_with("text/event-stream");
        let encoding = field(&meta.headers, "content-encoding").to_string();
        let guarded = self.rules("Down").next().is_some();
        let buffered = guarded || !encoding.is_empty();
        clean(&mut meta.headers);
        meta.headers.remove(header::CONTENT_ENCODING);
        open(&self.paths)?.execute(
            "UPDATE flows SET code=? WHERE id=?",
            params![meta.status.as_u16(), self.id],
        )?;
        self.update(if buffered { "Inspecting" } else { "Streaming" }, false)?;
        if !buffered {
            let (tx, rx) = mpsc::channel(4);
            let stream = stream::unfold(rx, |mut rx| async move {
                rx.recv().await.map(|frame| (frame, rx))
            });
            self.respond(Response::from_parts(
                meta.clone(),
                StreamBody::new(stream).boxed_unsync(),
            ))?;
            self.stream = Some(tx);
        }
        let mut raw = Vec::new();
        let mut last = now();
        while let Some(frame) = timeout(Duration::from_secs(180), incoming.frame()).await? {
            let Ok(bytes) = frame?.into_data() else {
                continue;
            };
            self.received += bytes.len();
            ensure!(self.received <= LIMIT, "Capture limit exceeded");
            raw.extend_from_slice(&bytes);
            if let Some(tx) = &self.stream {
                let n = bytes.len();
                tx.send(Ok(Frame::data(bytes))).await?;
                self.delivered += n;
            }
            if now() - last > 1200 {
                self.update(if buffered { "Inspecting" } else { "Streaming" }, false)?;
                last = now();
            }
        }
        let decoded = decode(&raw, &encoding)?;
        let observed = inspect(&decoded, sse, guarded)?;
        let signature = signature(&self.paths, &observed.gemini_reply)?;
        open(&self.paths)?.execute(
            "INSERT OR REPLACE INTO measurements VALUES(?,?,?,?,?,0)",
            params![
                self.id,
                observed.input,
                observed.output,
                observed.total,
                signature
            ],
        )?;
        open(&self.paths)?.execute(
            "UPDATE flows SET returned=?,response=? WHERE id=?",
            params![observed.model, observed.response, self.id],
        )?;
        self.update("Received", false)?;
        if !self.gate("Down", &decoded, &observed.content).await? {
            return Ok("Blocked down");
        }
        if buffered {
            let n = decoded.len();
            self.respond(Response::from_parts(meta, full(Bytes::from(decoded))))?;
            self.delivered = n;
        }
        Ok("Delivered")
    }
}

fn tag(s: &str) -> String {
    if s.len() <= 256
        && s.chars()
            .all(|c| c.is_alphanumeric() || "-_./ ".contains(c))
    {
        s.to_string()
    } else {
        String::new()
    }
}
pub(super) async fn accept(
    paths: Paths,
    port: u16,
    permits: Arc<Semaphore>,
    signal: Arc<Signal>,
    req: Request<Incoming>,
) -> Result<Response<Body>> {
    let Ok(permit) = permits.try_acquire_owned() else {
        return Ok(reject(429, "Local concurrency limit"));
    };
    if field(req.headers(), "host") != format!("127.0.0.1:{port}")
        || req.headers().contains_key("origin")
        || req.uri().authority().is_some()
        || !matches!(req.method().as_str(), "POST" | "GET")
        || req.headers().contains_key("upgrade")
    {
        return Ok(reject(403, "Use the configured local provider endpoint"));
    }
    let cfg = load(&open(&paths)?)?;
    ensure!(cfg.enabled && cfg.port == port, "Gateway disabled");
    let (parts, body) = req.into_parts();
    let path = parts.uri.path_and_query().context("Missing path")?.as_str();
    let route = route(&paths)?;
    let Some(path) = path.strip_prefix(&format!("/{route}/")) else {
        return Ok(reject(404, "Unknown endpoint"));
    };
    let (client, rest) = path.split_once('/').context("Unknown client")?;
    let index = ROUTES
        .iter()
        .position(|n| *n == client)
        .context("Unknown client")?;
    let (run, rest) = if let Some(session) = rest.strip_prefix("run/") {
        let (run, tail) = session
            .split_once('/')
            .context("Missing launch identifier")?;
        (tag(run), tail)
    } else {
        (String::new(), rest)
    };
    let endpoint = rest.split('?').next().unwrap_or("");
    ensure!(
        !rest.starts_with('/') && !endpoint.contains("..") && endpoint.len() < 1024,
        "Invalid endpoint"
    );
    let url = url::Url::parse(&cfg.origins[index])?;
    let app = CLIENTS[index].to_string();
    let start = now();
    let payload = timeout(
        Duration::from_secs(45),
        http_body_util::Limited::new(body, LIMIT).collect(),
    )
    .await?
    .map_err(|_| anyhow::anyhow!("Invalid request"))?
    .to_bytes();
    let up = decode(&payload, field(&parts.headers, "content-encoding"))?;
    let v = serde_json::from_slice::<Value>(&up).unwrap_or_default();
    let mut model = part(&v, &["/model", "/request/model"]);
    if model.is_empty()
        && let Some((_, m)) = endpoint.split_once("models/")
    {
        model = tag(m.split(':').next().unwrap_or(""))
    }
    let mut session = String::new();
    for k in [
        "x-agentsdash-session",
        "thread-id",
        "session-id",
        "session_id",
        "x-session-id",
        "x-claude-code-session-id",
    ] {
        session = tag(field(&parts.headers, k));
        if !session.is_empty() {
            break;
        }
    }
    if session.is_empty() {
        session = tag(&part(
            &v,
            &["/metadata/session_id", "/session_id", "/thread_id"],
        ));
    }
    if session.is_empty()
        && let Some(user) = v.pointer("/metadata/user_id").and_then(Value::as_str)
    {
        if let Ok(meta) = serde_json::from_str::<Value>(user) {
            session = tag(&part(&meta, &["/session_id"]));
        } else if let Some((_, s)) = user.rsplit_once("_session_") {
            session = tag(s);
        }
    }
    let mut project = tag(field(&parts.headers, "x-agentsdash-project"));
    let db = open(&paths)?;
    if project.is_empty() && !run.is_empty() {
        project = db.query_row(
            "SELECT coalesce((SELECT project FROM launches WHERE run=?),'')",
            [&run],
            |r| r.get(0),
        )?;
    }
    db.execute("INSERT INTO flows(ts,app,model,session,project,run,host,port,endpoint,status,upload,dev,link) VALUES(?,?,?,?,?,?,?,?,?,'Inspecting',?,?,?)",params![start,app,model,session,project,run,url.host_str(),url.port_or_known_default(),format!("/{endpoint}"),payload.len() as i64,cfg.dev,if session.is_empty(){""}else{"Client ID"}])?;
    let id = db.last_insert_rowid();
    drop(db);
    let uri = format!("/{rest}").parse()?;
    let mut req = Request::from_parts(parts, Full::new(payload));
    *req.uri_mut() = uri;
    let (tx, rx) = oneshot::channel();
    tokio::spawn(async move {
        let _permit = permit;
        let mut f = Flight {
            paths,
            cfg,
            id,
            app,
            model,
            session,
            project,
            meter: Arc::default(),
            start,
            received: 0,
            delivered: 0,
            reply: Some(tx),
            stream: None,
            signal,
        };
        let outcome = match timeout(Duration::from_secs(1200), f.run(req, up, url)).await {
            Ok(Ok(v)) => v,
            err => {
                let status = if err.is_err() {
                    "Timeout"
                } else if f.delivered > 0 {
                    "Interrupted"
                } else {
                    "Failed closed"
                };
                if let Some(stream) = f.stream.take() {
                    let _ = stream.try_send(Err(io::Error::other("Gateway interrupted")));
                }
                if f.reply.is_some() {
                    let _ = f.respond(reject(502, status));
                }
                status
            }
        };
        if f.update(outcome, true).is_err() {
            eprintln!("Failed to finalize transport audit");
        }
    });
    Ok(rx.await?)
}
