use crate::tray;
use agentsdash::app::{Paths, run_desktop};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
};
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;

type Waiters = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

pub fn cli_path() -> Option<PathBuf> {
    let cli = std::env::current_exe()
        .ok()?
        .with_file_name("agentsdash-cli.exe");
    cli.is_file().then_some(cli)
}

#[derive(Clone)]
pub struct HostHandle {
    inbox: mpsc::Sender<String>,
    next_id: Arc<AtomicU64>,
    state: Arc<Mutex<Option<Value>>>,
    fatal: Arc<Mutex<Option<String>>>,
    waiters: Waiters,
}

impl HostHandle {
    pub fn start(app: AppHandle) -> Self {
        let (tx, rx) = mpsc::channel::<String>();
        let state: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
        let fatal: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let waiters: Waiters = Arc::new(Mutex::new(HashMap::new()));

        let state_bg = state.clone();
        let fatal_bg = fatal.clone();
        let waiters_bg = waiters.clone();
        let app_bg = app.clone();

        thread::spawn(move || {
            let mut paths = match Paths::from_env() {
                Ok(p) => p,
                Err(err) => {
                    let msg = err.to_string();
                    *fatal_bg.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg.clone());
                    let _ = app_bg.emit("host-fatal", &msg);
                    return;
                }
            };
            if let Some(cli) = cli_path() {
                paths.helper = cli;
            }
            crate::autostart::ensure_default_on_first_run(&paths);
            let build = format!("windows-{}", env!("CARGO_PKG_VERSION"));
            let state_cb = state_bg.clone();
            let waiters_cb = waiters_bg.clone();
            let app_cb = app_bg.clone();
            let result = run_desktop(paths, build, rx, move |line| {
                if let Ok(msg) = serde_json::from_str::<Value>(line) {
                    if let Some(next_state) = msg.get("state") {
                        *state_cb.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(next_state.clone());
                        let _ = app_cb.emit("host-state", next_state);
                        tray::update(&app_cb, next_state);
                    } else if let Some(id) = msg.get("id").and_then(Value::as_u64)
                        && let Some(waiter) = waiters_cb
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove(&id)
                    {
                        let reply = if let Some(err) = msg.get("error").and_then(Value::as_str) {
                            Err(err.to_owned())
                        } else {
                            Ok(msg.get("result").cloned().unwrap_or(Value::Null))
                        };
                        let _ = waiter.send(reply);
                    }
                }
                true
            });
            match result {
                Ok(()) => app_bg.exit(0),
                Err(err) => {
                    let msg = err.to_string();
                    *fatal_bg.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg.clone());
                    let _ = app_bg.emit("host-fatal", &msg);
                }
            }
        });

        Self {
            inbox: tx,
            next_id: Arc::new(AtomicU64::new(1)),
            state,
            fatal,
            waiters,
        }
    }

    pub fn current_state(&self) -> Value {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let fatal = self.fatal.lock().unwrap_or_else(|e| e.into_inner()).clone();
        json!({ "state": state, "fatal": fatal })
    }

    pub fn is_gateway_listening(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|s| s.pointer("/gateway/state"))
            .and_then(Value::as_str)
            == Some("Listening")
    }

    pub fn fire(&self, op: &str, data: Value) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let line = json!({ "id": id, "op": op, "data": data }).to_string();
        let _ = self.inbox.send(line);
    }

    pub async fn send(&self, op: &str, data: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.waiters
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, tx);
        let line = json!({ "id": id, "op": op, "data": data }).to_string();
        if self.inbox.send(line).is_err() {
            self.waiters
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            return Err("Monitoring host is not running.".into());
        }
        rx.await
            .map_err(|_| "Monitoring host closed before answering.".to_owned())?
    }
}
