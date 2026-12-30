use super::{
    Key, MAX_FRAME, Removal,
    code::FIRST,
    pair::PAIR_LIMIT,
    serve::{EXCHANGE, PAIR, REMOVAL},
};
use crate::infra::net::tls;
use anyhow::{Result, bail, ensure};
use futures_util::{StreamExt, stream::FuturesUnordered};
use http_body_util::{BodyExt, Full};
use hyper::{
    Request,
    body::{Bytes, Incoming},
    client::conn::http1,
};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use std::{
    fmt, io,
    net::{Ipv4Addr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    net::{TcpStream, lookup_host},
    task::JoinHandle,
    time::{sleep, timeout},
};

/// Why an address gave no connection. The other computer hears it later.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// That computer is on, and nothing listens there.
    Refused,
    Timeout,
    /// Also what macOS answers when it blocks the local network.
    NoRoute,
    UnknownName,
    /// Something answered without the expected key, or did not accept this one.
    WrongKey,
    Other,
}
impl Reason {
    fn of(error: &anyhow::Error) -> Self {
        if error.is::<tokio::time::error::Elapsed>() {
            return Self::Timeout;
        }
        let kind = error
            .chain()
            .find_map(|e| e.downcast_ref::<io::Error>())
            .map(io::Error::kind);
        match kind {
            Some(io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionReset) => {
                Self::Refused
            }
            Some(io::ErrorKind::TimedOut) => Self::Timeout,
            // Nobody has this address in the own network.
            _ if down(error) => Self::Timeout,
            Some(io::ErrorKind::HostUnreachable | io::ErrorKind::NetworkUnreachable) => {
                Self::NoRoute
            }
            _ => Self::Other,
        }
    }
}
fn down(error: &anyhow::Error) -> bool {
    #[cfg(unix)]
    const DOWN: i32 = libc::EHOSTDOWN;
    #[cfg(windows)]
    const DOWN: i32 = windows_sys::Win32::Networking::WinSock::WSAEHOSTDOWN;
    let mut causes = error.chain().filter_map(|e| e.downcast_ref::<io::Error>());
    causes.any(|e| e.raw_os_error() == Some(DOWN))
}
#[derive(Debug, Default)]
pub struct Unreachable {
    pub tried: Vec<(String, Reason)>,
}
impl Unreachable {
    /// Any answer, even a refusal, means that the way there is free.
    pub fn silent(&self) -> bool {
        let count = |list: &[Reason]| {
            let tried = self.tried.iter();
            tried.filter(|(_, reason)| list.contains(reason)).count()
        };
        let quiet = count(&[Reason::Timeout, Reason::NoRoute]);
        quiet > 0 && quiet + count(&[Reason::UnknownName]) == self.tried.len()
    }
}
impl Unreachable {
    /// macOS immediately returns no route to an address in the local network.
    pub fn denied(&self) -> bool {
        cfg!(target_os = "macos")
            && self.tried.iter().any(|(address, reason)| {
                *reason == Reason::NoRoute && address.parse().is_ok_and(crate::infra::net::nearby)
            })
    }
}
impl fmt::Display for Unreachable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Could not connect to the other computer")
    }
}
impl std::error::Error for Unreachable {}

/// The other app is of another major version.
#[derive(Debug)]
pub struct Unsupported;
impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unsupported link version")
    }
}
impl std::error::Error for Unsupported {}

type Refused = Box<dyn Fn(Removal) + Send + Sync>;
pub struct Client {
    refused: Option<Refused>,
    public: Vec<u8>,
    address: String,
    sender: http1::SendRequest<Full<Bytes>>,
    busy: Arc<AtomicBool>,
    task: JoinHandle<Result<(), hyper::Error>>,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Client {
    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn public(&self) -> &[u8] {
        &self.public
    }

    /// A standing connection can end between two requests.
    pub fn is_open(&self) -> bool {
        !self.sender.is_closed()
    }

    /// Told on every connection of a computer, also where the caller drops errors.
    pub fn on_removal(&mut self, refused: impl Fn(Removal) + Send + Sync + 'static) {
        self.refused = Some(Box::new(refused));
    }

    pub async fn exchange(&mut self, body: Vec<u8>) -> Result<Vec<u8>> {
        self.request(EXCHANGE, body, MAX_FRAME).await
    }

    pub(super) async fn pair(&mut self, body: Vec<u8>) -> Result<Vec<u8>> {
        self.request(PAIR, body, PAIR_LIMIT).await
    }

    async fn request(&mut self, path: &str, body: Vec<u8>, limit: usize) -> Result<Vec<u8>> {
        self.busy.store(true, Ordering::Release);
        let reply = self.answer(path, body, limit).await;
        self.busy.store(false, Ordering::Release);
        reply
    }
    async fn answer(&mut self, path: &str, body: Vec<u8>, limit: usize) -> Result<Vec<u8>> {
        ensure!(body.len() <= limit, "message too large");
        let request = Request::post(path)
            .header("host", "agentsdash.local")
            .body(Full::new(Bytes::from(body)))?;
        let response = self.sender.send_request(request).await?;
        let status = response.status();
        if !status.is_success() {
            let detail = response.headers().get(REMOVAL).cloned();
            let msg = read(response.into_body(), 128).await?;
            // While pairing, nobody knows yet who answers. There it comes with the proof.
            if path == EXCHANGE && status == 403 && msg == b"removed" {
                let removal: Removal = detail
                    .map(|v| serde_json::from_slice(v.as_bytes()))
                    .transpose()?
                    .unwrap_or_default();
                if let Some(refused) = &self.refused {
                    refused(removal.clone());
                }
                return Err(removal.into());
            }
            ensure!(status != 404, Unsupported);
            bail!(match (status.as_u16(), msg.as_slice()) {
                (403, b"expired") => "expired",
                (403, _) => "wrong code",
                (503, _) => "starting",
                _ => "invalid response",
            });
        }
        read(response.into_body(), limit).await
    }
}

pub(super) async fn read(mut incoming: Incoming, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    while let Some(frame) = incoming.frame().await {
        if let Ok(bytes) = frame?.into_data() {
            ensure!(bytes.len() <= limit - data.len(), "message too large");
            data.extend_from_slice(&bytes);
        }
    }
    Ok(data)
}

pub async fn connect(key: &Key, pin: &[u8], addresses: &[String], port: u16) -> Result<Client> {
    ensure!(tls::valid(pin) && key.public() != pin, "invalid peer key");
    dial(key, Some(pin), addresses, port).await
}

async fn socket(host: &str, port: u16) -> Result<TcpStream, Reason> {
    let addr = if let Ok(ip) = host.parse::<Ipv4Addr>() {
        if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() {
            return Err(Reason::UnknownName);
        }
        SocketAddr::from((ip, port))
    } else {
        let name = host.strip_suffix(".local").ok_or(Reason::UnknownName)?;
        if !(1..=63).contains(&name.len())
            || !name.bytes().all(|c| c == b'-' || c.is_ascii_alphanumeric())
        {
            return Err(Reason::UnknownName);
        }
        lookup_host((host, port))
            .await
            .ok()
            .and_then(|mut found| found.find(SocketAddr::is_ipv4))
            .ok_or(Reason::UnknownName)?
    };
    TcpStream::connect(addr)
        .await
        .map_err(|error| Reason::of(&error.into()))
}

/// Tries the last working address first, adding one more every 300 ms; the first
/// proven connection stays.
pub(super) async fn dial(
    key: &Key,
    pin: Option<&[u8]>,
    addresses: &[String],
    port: u16,
) -> Result<Client> {
    ensure!(
        (FIRST..FIRST + 16).contains(&port),
        "invalid connection port"
    );
    let mut attempts = FuturesUnordered::new();
    for (index, host) in addresses.iter().take(7).enumerate() {
        attempts.push(async move {
            let attempt = async {
                if index > 0 {
                    sleep(Duration::from_millis(300 * index as u64)).await;
                }
                let socket = timeout(Duration::from_secs(5), socket(host, port))
                    .await
                    .map_err(|_| Reason::Timeout)??;
                let stream = key
                    .0
                    .connect(socket, pin.map(Vec::from))
                    .await
                    .map_err(|error| match Reason::of(&error) {
                        Reason::Other => Reason::WrongKey,
                        reason => reason,
                    })?;
                let public = tls::peer(&stream).map_err(|_| Reason::WrongKey)?;
                let busy = Arc::new(AtomicBool::new(false));
                let io = TokioIo::new(tls::Idle::new(stream, busy.clone()));
                let (sender, conn) = http1::handshake(io).await.map_err(|_| Reason::Other)?;
                Ok(Client {
                    refused: None,
                    public,
                    address: host.clone(),
                    sender,
                    busy,
                    task: tokio::spawn(conn),
                })
            };
            attempt.await.map_err(|reason: Reason| (host, reason))
        });
    }
    let mut failed = Unreachable::default();
    while let Some(result) = attempts.next().await {
        match result {
            Ok(client) => return Ok(client),
            Err((host, reason)) => failed.tried.push((host.clone(), reason)),
        }
    }
    Err(failed.into())
}
