//! Explicit local reverse proxy. Each request owns one upstream HTTP/1
//! connection. Counts are TCP payload bytes read/written below TLS.
pub(crate) mod admin;
pub mod archive;
pub mod config;
mod inspect;
mod relay;
pub mod storage;

use crate::infra::{now, paths::Paths, signal::Signal};
use anyhow::Result;
use hyper_util::rt::TokioIo;
use rusqlite::Connection;
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    sync::Semaphore,
    time::{Instant, sleep_until},
};

/// Links recorded exchanges to their responses, and says whether some still wait.
type Resolve = fn(&Paths, &Connection) -> Result<bool>;

// The relay record goes stale after ten seconds, so other processes can tell a gateway
// that stopped from one that is listening.
const HEARTBEAT: Duration = Duration::from_secs(2);
/// The time between two attempts to link exchanges, and the pause while the gateway is off and an
/// exchange still waits for its response.
const RESOLVE: i64 = 15_000;
const PRUNE: i64 = 30_000;
// While nothing is recorded and nothing waits, only old records expire.
const IDLE: i64 = 3_600_000;

/// Relay until the signal stops. Wake it after changing the settings or deciding a
/// review. `changed` runs whenever the settings, state or pending reviews may differ.
pub(crate) fn start(
    paths: Paths,
    resolve: Resolve,
    signal: Arc<Signal>,
    changed: impl Fn(&Connection) + Send + 'static,
) -> Result<std::thread::JoinHandle<()>> {
    let db = storage::open(&paths);
    Ok(std::thread::Builder::new()
        .name("gateway".into())
        .spawn(move || {
            let result = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .map_err(anyhow::Error::from)
                .and_then(|runtime| runtime.block_on(serve(&paths, db?, resolve, signal, changed)));
            if let Err(err) = result {
                eprintln!("Gateway stopped: {err}");
            }
        })?)
}
async fn serve(
    paths: &Paths,
    db: Connection,
    resolve: Resolve,
    signal: Arc<Signal>,
    changed: impl Fn(&Connection),
) -> Result<()> {
    storage::recover(&db)?;
    storage::signal(&db, "Off", 0)?;
    // Whether the record already says that the gateway is off.
    let mut off = true;
    let permits = Arc::new(Semaphore::new(8));
    let (mut pruned, mut resolved) = (0, 0);
    let mut waiting = false;
    let mut listener: Option<(TcpListener, u16)> = None;
    while !signal.stopped() {
        let cfg = config::load(&db)?;
        // Dev recording also keeps the text of log events, whether the gateway is on or off.
        let every = if cfg.enabled || cfg.dev { PRUNE } else { IDLE };
        if !(0..every).contains(&(now() - pruned)) {
            storage::prune(&db, &cfg, false)?;
            pruned = now();
        }
        // No page links them. While off, every round asks, so that an exchange that finished just now
        // is not missed.
        if !cfg.enabled || !(0..RESOLVE).contains(&(now() - resolved)) {
            waiting = resolve(paths, &db).unwrap_or_else(|_| {
                eprintln!("Will retry transcript matching");
                true
            });
            resolved = now();
        }
        if listener
            .as_ref()
            .is_some_and(|(_, port)| !cfg.enabled || *port != cfg.port)
        {
            listener = None;
        }
        if cfg.enabled && listener.is_none() {
            listener = TcpListener::bind(("127.0.0.1", cfg.port))
                .await
                .ok()
                .map(|l| (l, cfg.port));
        }
        let (state, port) = match &listener {
            Some((_, port)) => ("Listening", *port),
            None if cfg.enabled => ("Port unavailable", cfg.port),
            None => ("Off", 0),
        };
        // Readers look at the age of the record only while the gateway is on.
        if cfg.enabled || !off {
            storage::signal(&db, state, port)?;
            off = !cfg.enabled;
        }
        changed(&db);

        let pause = if cfg.enabled {
            HEARTBEAT
        } else if waiting || admin::reviewing(&db)? {
            // A pending review leaves the list when its deadline passes.
            Duration::from_millis(RESOLVE as u64)
        } else {
            let rest = every - (now() - pruned);
            Duration::from_millis(rest.clamp(0, every) as u64)
        };
        let next = Instant::now() + pause;
        loop {
            let accepted = async {
                match &listener {
                    Some((l, _)) => l.accept().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = signal.woken() => break,
                () = sleep_until(next) => break,
                Ok((socket, _)) = accepted => {
                    let (paths, permits, signal) = (paths.clone(), permits.clone(), signal.clone());
                    tokio::spawn(connection(socket, paths, port, permits, signal));
                }
            }
        }
    }
    storage::signal(&db, "Off", 0)?;
    storage::recover(&db)?;
    changed(&db);
    Ok(())
}

async fn connection(
    socket: tokio::net::TcpStream,
    paths: Paths,
    port: u16,
    permits: Arc<Semaphore>,
    signal: Arc<Signal>,
) {
    let service = hyper::service::service_fn(move |req| {
        let (paths, permits, signal) = (paths.clone(), permits.clone(), signal.clone());
        async move {
            Ok::<_, Infallible>(
                relay::accept(paths, port, permits, signal, req)
                    .await
                    .unwrap_or_else(|_| relay::reject(400, "Local relay rejected request")),
            )
        }
    });
    let _ = hyper::server::conn::http1::Builder::new()
        .timer(hyper_util::rt::TokioTimer::new())
        .header_read_timeout(Duration::from_secs(15))
        .serve_connection(TokioIo::new(socket), service)
        .await;
}
