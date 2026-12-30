use super::{
    Invitation, Key, MAX_FRAME, call,
    code::FIRST,
    pair::{self, Finish, PAIR_LIMIT, Shown},
};
use crate::infra::net::tls;
use anyhow::{Context, Result, bail, ensure};
use http_body_util::Full;
use hyper::{
    Method, Request, Response,
    body::{Bytes, Incoming},
    header::{CONNECTION, HeaderValue},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
    io,
    net::Ipv4Addr,
    sync::{
        Arc, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{Mutex, Notify, Semaphore},
    time::{Instant, timeout_at},
};

pub async fn listen(preferred: Option<u16>) -> Result<TcpListener> {
    listen_on(Ipv4Addr::UNSPECIFIED, preferred).await
}

pub async fn listen_on(ip: Ipv4Addr, preferred: Option<u16>) -> Result<TcpListener> {
    let range = FIRST..FIRST + 16;
    let start = preferred
        .filter(|port| range.contains(port))
        .unwrap_or(FIRST);
    let rounds = 1;
    for round in 0..rounds {
        if round > 0 {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        for port in (start..range.end).chain(FIRST..start) {
            match TcpListener::bind((ip, port)).await {
                Ok(listener) => return Ok(listener),
                Err(e) if e.kind() == io::ErrorKind::AddrInUse => continue,
                Err(error) => return Err(error.into()),
            }
        }
    }
    bail!("no free connection port")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Known,
    Removed,
    Unknown,
}

/// The only answer a removed key still gets, and during pairing only for the right
/// code. Names who removed it or where its history continues.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Removal {
    pub at: i64,
    pub successor: Option<String>,
}
impl std::fmt::Display for Removal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("removed")
    }
}
impl std::error::Error for Removal {}
pub(super) const REMOVAL: &str = "agentsdash-removal";
pub(super) const PAIR: &str = "/1/pair";
pub(super) const EXCHANGE: &str = "/1/exchange";

/// The next connection. An error can come from a stranger that hung up early, or from too many open
/// files, and none of them may end the listener. The pause is for one that lasts.
pub async fn accept(listener: &TcpListener) -> TcpStream {
    patient(|| listener.accept()).await.0
}
pub(super) async fn patient<T, F>(mut next: impl FnMut() -> F) -> T
where
    F: Future<Output = io::Result<T>>,
{
    let mut told = false;
    loop {
        match next().await {
            Ok(socket) => return socket,
            Err(error) => {
                if !std::mem::replace(&mut told, true) {
                    eprintln!("Could not accept a connection: {error}");
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

/// Two connections stand per pair of computers. The others are left over from a network that
/// went away, which only the caller notices.
pub(super) const SEATS: usize = 8;
/// The open connections of each paired key, oldest first.
type Taken = HashMap<Vec<u8>, VecDeque<Arc<Notify>>>;
#[derive(Clone, Default)]
struct Seats(Arc<std::sync::Mutex<Taken>>);
struct Seat {
    all: Seats,
    peer: Vec<u8>,
    /// A newer connection needs the place.
    over: Arc<Notify>,
}
impl Seats {
    fn take(&self, peer: Vec<u8>) -> Seat {
        let over = Arc::new(Notify::new());
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let list = all.entry(peer.clone()).or_default();
        list.push_back(over.clone());
        if list.len() > SEATS
            && let Some(oldest) = list.pop_front()
        {
            oldest.notify_one();
        }
        drop(all);
        Seat {
            all: self.clone(),
            peer,
            over,
        }
    }
}
impl Drop for Seat {
    fn drop(&mut self) {
        let mut all = self.all.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(list) = all.get_mut(&self.peer) {
            list.retain(|over| !Arc::ptr_eq(over, &self.over));
            if list.is_empty() {
                all.remove(&self.peer);
            }
        }
    }
}

pub trait Handler: Clone + Send + Sync + 'static {
    fn access(&self, public: &[u8]) -> Access;
    fn removal(&self, public: &[u8]) -> Removal;
    fn invitation(&self) -> Option<Invitation>;
    fn identity(&self) -> impl Future<Output = Result<Value>> + Send;
    fn paired(&self, public: Vec<u8>, identity: Value) -> impl Future<Output = Result<()>> + Send;
    fn exchange(
        &self,
        public: Vec<u8>,
        page: Vec<u8>,
    ) -> impl Future<Output = Result<Vec<u8>>> + Send;
}

#[derive(Clone)]
pub struct Server {
    key: Key,
    slots: Arc<Semaphore>,
    seats: Seats,
}

impl Server {
    pub fn new(key: Key) -> Self {
        Self {
            key,
            slots: Arc::new(Semaphore::new(8)),
            seats: Seats::default(),
        }
    }

    pub async fn serve(&self, socket: TcpStream, handler: impl Handler) -> Result<()> {
        let slot = self.slots.try_acquire().context("too many handshakes")?;
        let deadline = Instant::now() + tls::HANDSHAKE;
        let gate = handler.clone();
        let local = self.key.public().to_vec();
        let stream = timeout_at(
            deadline,
            self.key.0.accept(socket, move |public| {
                public != local
                    && (gate.access(public) != Access::Unknown
                        || gate.invitation().is_some_and(|code| code.active()))
            }),
        )
        .await
        .context("TLS handshake timed out")??;
        let peer = tls::peer(&stream)?;
        let access = handler.access(&peer);
        let unknown = access == Access::Unknown;
        let seat = (access == Access::Known).then(|| self.seats.take(peer.clone()));
        let proven = Arc::new(Notify::new());
        let session = Arc::new(Mutex::new(Session {
            local: self.key.public().to_vec(),
            peer,
            handler,
            unknown,
            invitation: None,
            proven: proven.clone(),
        }));
        let busy = Arc::new(AtomicBool::new(true));
        let serving = busy.clone();
        let service = service_fn(move |request| {
            let (session, busy) = (session.clone(), serving.clone());
            async move {
                busy.store(true, Ordering::Release);
                let reply = session.lock().await.handle(request).await;
                busy.store(false, Ordering::Release);
                reply
            }
        });
        let mut connection = Box::pin(
            http1::Builder::new()
                .max_buf_size(16 * 1024)
                .serve_connection(TokioIo::new(tls::Idle::new(stream, busy)), service),
        );
        if access == Access::Removed {
            // It gets one answer, and no more time than a handshake.
            let answered = timeout_at(deadline, connection).await;
            return Ok(answered.context("no request in time")??);
        }
        if unknown {
            tokio::select! {
                result = &mut connection => return Ok(result?),
                result = timeout_at(deadline, proven.notified()) => result.context("pairing proof timed out")?,
            }
        }
        drop(slot);
        let Some(seat) = seat else {
            return Ok(connection.await?);
        };
        tokio::select! {
            result = connection => Ok(result?),
            _ = seat.over.notified() => bail!("too many connections"),
        }
    }
}

struct Session<H> {
    local: Vec<u8>,
    peer: Vec<u8>,
    handler: H,
    unknown: bool,
    invitation: Option<Invitation>,
    proven: Arc<Notify>,
}

type Reply = Result<Response<Full<Bytes>>>;

fn reply(status: u16, data: impl Into<Bytes>) -> Reply {
    Ok(Response::builder()
        .status(status)
        .body(Full::new(data.into()))?)
}

fn last(reply: Reply) -> Reply {
    let mut reply = reply?;
    let headers = reply.headers_mut();
    headers.insert(CONNECTION, HeaderValue::from_static("close"));
    Ok(reply)
}

impl<H: Handler> Session<H> {
    fn refuse(&self) -> Reply {
        let detail = serde_json::to_vec(&self.handler.removal(&self.peer))?;
        last(Ok(Response::builder()
            .status(403)
            .header(REMOVAL, detail)
            .body(Full::new("removed".into()))?))
    }
    /// The code that is shown here still works, with the next key of this computer.
    async fn refuse_pairing(&self, request: Request<Incoming>) -> Reply {
        let Some(code) = self.handler.invitation() else {
            return reply(403, "expired");
        };
        let data = call::read(request.into_body(), PAIR_LIMIT).await?;
        match code.prove(&data, &self.local, &self.peer, false) {
            Err(reason) => reply(403, reason),
            Ok(shown) => reply(
                200,
                pair::encode(&Shown {
                    shown,
                    identity: Value::Null,
                    removed: Some(self.handler.removal(&self.peer)),
                })?,
            ),
        }
    }
    async fn handle(&mut self, request: Request<Incoming>) -> Reply {
        let access = self.handler.access(&self.peer);
        if access == Access::Removed {
            // Without the code this is no answer yet that anybody can rely on.
            return if request.uri().path() == PAIR {
                last(self.refuse_pairing(request).await)
            } else {
                self.refuse()
            };
        }
        if request.method() != Method::POST {
            return reply(404, "");
        }
        match request.uri().path() {
            PAIR => {
                if let Some(invitation) = self.invitation.as_ref() {
                    let data = call::read(request.into_body(), PAIR_LIMIT).await?;
                    let finish: Finish = pair::decode(&data)?;
                    let removed = self.handler.access(&self.peer) == Access::Removed;
                    if removed || !invitation.consume() {
                        return last(reply(403, "expired"));
                    }
                    self.handler
                        .paired(self.peer.clone(), finish.identity)
                        .await?;
                    invitation.cancel();
                    self.invitation.take();
                    return last(reply(200, ""));
                }
                let Some(code) = self.handler.invitation() else {
                    return reply(403, "expired");
                };
                let data = call::read(request.into_body(), PAIR_LIMIT).await?;
                let proof = match code.prove(&data, &self.local, &self.peer, true) {
                    Ok(proof) => proof,
                    Err(reason) => return reply(403, reason),
                };
                self.proven.notify_one();
                self.invitation = Some(code);
                let identity = self.handler.identity().await?;
                reply(
                    200,
                    pair::encode(&Shown {
                        shown: proof,
                        identity,
                        removed: None,
                    })?,
                )
            }
            EXCHANGE if !self.unknown && access == Access::Known => {
                let page = call::read(request.into_body(), MAX_FRAME).await?;
                if self.handler.access(&self.peer) != Access::Known {
                    return self.refuse();
                }
                // A removal during the exchange also makes it fail. The other
                // computer has to hear the reason, not a closed connection.
                let response = self.handler.exchange(self.peer.clone(), page).await;
                if self.handler.access(&self.peer) != Access::Known {
                    return self.refuse();
                }
                let response = response?;
                ensure!(response.len() <= MAX_FRAME, "message too large");
                reply(200, response)
            }
            EXCHANGE => reply(403, "wrong code"),
            _ => reply(404, ""),
        }
    }
}

impl<H> Drop for Session<H> {
    fn drop(&mut self) {
        if let Some(offer) = &self.invitation {
            offer.cancel();
        }
    }
}
