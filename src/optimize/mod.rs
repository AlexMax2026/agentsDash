//! Resource Optimize. The two clients select opaque scan identities. The host alone
//! schedules work and owns the sleep assertion. No process arguments are persisted.
//!
//! ```text
//! Swift / Tauri -> command -> scan -> classify -> store + report
//! resident live -> Worker -> checks -> revalidate -> OS adapter
//! ```
mod actions;
mod automation;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as os;
mod processes;
pub(crate) mod storage;
mod store;
pub(crate) use automation::Worker;

use crate::infra::{now, paths::Paths};
use actions::{Source, cleanup};
use anyhow::{Context, Result, ensure};
use automation::{Preferences, Status};
use processes::{Observation, Report};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use store::{Gate, Locks, SCAN, SETTINGS, Store};

fn seconds() -> i64 {
    now() / 1000
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    prefs: Preferences,
    timer_end: i64,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    observations: HashMap<String, Observation>,
    protected: HashSet<String>,
    history: Vec<Value>,
    status: Status,
    heartbeat: i64,
    #[serde(default)]
    last_background: i64,
}

impl Saved {
    fn record(&mut self, title: &str, detail: &str) {
        self.history
            .insert(0, json!({"time":seconds(),"title":title,"detail":detail}));
        self.history.truncate(60);
    }
    fn read(store: &Store) -> Result<Self> {
        let saved: Self = store.read(SETTINGS)?.unwrap_or_default();
        saved.prefs.validate()?;
        Ok(saved)
    }
    fn store(&self, store: &Store) -> Result<()> {
        store.write(SETTINGS, self)
    }
}

// Observations travel with the report that produced them. Heartbeats never
// rewrite the scan, and a missing cache cannot authorize an operation.
#[derive(Serialize, Deserialize, Default)]
struct Sample {
    report: Report,
    observations: HashMap<String, Observation>,
}

impl Sample {
    fn read(store: &Store) -> Result<Self> {
        store.read(SCAN)?.context("Nothing was scanned yet")
    }
    fn pins(&mut self, saved: &Saved) {
        self.report.apply_pins(&saved.protected, &self.observations);
    }
}

fn collect(store: &Store, force: bool) -> Result<(Saved, Sample)> {
    #[cfg(target_os = "macos")]
    let raw = os::read(store, force)?;
    #[cfg(windows)]
    let raw = {
        let _ = force;
        os::read()?
    };
    let disk = storage::capacity();
    let previous = Sample::read(store).ok();
    // The scan gate serializes samples. Control commands use a separate lock
    // and remain available even if the system inventory is blocked.
    let _lock = store.lock(Gate::State);
    let mut saved = Saved::read(store)?;
    if let Some(previous) = previous {
        saved.observations = previous.observations;
    }
    let report = processes::classify(&mut saved, raw, seconds(), disk);
    let mut sample = Sample {
        report,
        observations: std::mem::take(&mut saved.observations),
    };
    store.write(SCAN, &sample)?;
    sample.pins(&saved);
    saved.update_readings(&sample.report);
    saved.store(store)?;
    Ok((saved, sample))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum Request {
    Status,
    Scan {
        #[serde(default)]
        force: bool,
    },
    Storage,
    CleanStorage {
        ids: Vec<String>,
    },
    Clean {
        ids: Vec<String>,
    },
    Stop {
        ids: Vec<String>,
        bindings: Option<Vec<actions::Binding>>,
    },
    Protect {
        id: String,
        enabled: bool,
    },
    Configure {
        prefs: Preferences,
        #[serde(default)]
        restart: bool,
    },
}

fn validate_ids(ids: &[String]) -> Result<()> {
    ensure!(
        !ids.is_empty() && ids.len() <= 256 && ids.iter().all(|s| !s.is_empty() && s.len() <= 160),
        "Invalid selection"
    );
    Ok(())
}

fn storage_response(store: &Store, ids: Option<&[String]>) -> Result<Value> {
    let _gate;
    let (message, inventory, history) = if let Some(ids) = ids {
        validate_ids(ids)?;
        let gate = store.try_lock(Gate::Storage);
        _gate = gate.context("Storage cleanup already running")?;
        let (message, inventory) = storage::clean(ids)?;
        let _lock = store.lock(Gate::State);
        let mut saved = Saved::read(store)?;
        saved.record("Storage cleanup", &message);
        saved.store(store)?;
        (message, inventory, Some(saved.history))
    } else {
        _gate = store.lock(Gate::Storage);
        (String::new(), storage::scan(), None)
    };
    let mut data = serde_json::to_value(inventory)?;
    let disk = storage::capacity();
    data["message"] = json!(message);
    if let Some(history) = history {
        data["history"] = Value::Array(history);
    }
    data["diskFree"] = json!(disk.map(|d| d.0));
    data["diskTotal"] = json!(disk.map(|d| d.1));
    Ok(data)
}

fn response(saved: &Saved, report: &Report, message: &str) -> Result<Value> {
    let mut out = serde_json::to_value(report)?;
    out["prefs"] = json!(saved.prefs);
    out["status"] = json!(saved.live_status());
    out["eligible"] = json!(saved.prefs.eligible(report));
    out["history"] = json!(saved.history);
    out["message"] = json!(message);
    Ok(out)
}

fn control(store: &Store, request: Request) -> Result<Value> {
    let _pin = if matches!(request, Request::Protect { .. }) {
        Some(store.lock(Gate::Action))
    } else {
        None
    };
    let _lock = store.lock(Gate::State);
    let mut saved = Saved::read(store)?;
    let mut sample = Sample::read(store).unwrap_or_default();
    let message = match request {
        Request::Configure { prefs, restart } => {
            prefs.validate()?;
            if restart || prefs.wake != saved.prefs.wake || prefs.duration != saved.prefs.duration {
                saved.timer_end = if prefs.wake == "timer" {
                    seconds() + prefs.duration * 60
                } else {
                    0
                };
            }
            if prefs.background && !saved.prefs.background {
                saved.last_background = seconds();
            }
            saved.prefs = prefs;
            "Settings saved. The resident monitor applies changes within a few seconds."
        }
        Request::Protect { id, enabled } => {
            let row = sample
                .report
                .rows
                .iter_mut()
                .chain(&mut sample.report.ports)
                .find(|row| row.id == id)
                .context("Resource is no longer present")?;
            row.start = sample
                .observations
                .get(&id)
                .context("Missing process identity")?
                .start;
            ensure!(
                row.start > 0 && os::present(row)?,
                "Resource is no longer present"
            );
            if enabled {
                saved.protected.insert(id);
            } else {
                saved.protected.remove(&id);
            }
            ""
        }
        _ => unreachable!(),
    };
    sample.pins(&saved);
    saved.refresh_alerts(&sample.report);
    saved.store(store)?;
    drop(_lock);
    response(&saved, &sample.report, message)
}

/// Whether the resident process has to carry out this request.
pub(crate) fn is_change(payload: &str) -> Result<bool> {
    Ok(!matches!(serde_json::from_str(payload)?, Request::Status))
}

pub(crate) fn command(paths: &Paths, payload: &str) -> Result<Value> {
    ensure!(!is_change(payload)?, "Only the running app can do this");
    answer(&Store::new(paths, &Locks::default()), payload)
}

fn answer(store: &Store, payload: &str) -> Result<Value> {
    let request: Request = serde_json::from_str(payload)?;
    match request {
        Request::Storage => storage_response(store, None),
        Request::CleanStorage { ids } => storage_response(store, Some(&ids)),
        Request::Status => Ok(serde_json::to_value(Saved::read(store)?.live_status())?),
        Request::Protect { .. } | Request::Configure { .. } => control(store, request),
        Request::Scan { force } => {
            let _scan = match store.try_lock(Gate::Scan) {
                Some(scan) => scan,
                None => {
                    let before = Sample::read(store).ok().map(|sample| sample.report.scanned);
                    let scan = store.lock(Gate::Scan);
                    if !force
                        && let Ok(mut current) = Sample::read(store)
                        && Some(current.report.scanned) != before
                    {
                        let saved = Saved::read(store)?;
                        current.pins(&saved);
                        return response(&saved, &current.report, "");
                    }
                    scan
                }
            };
            let (saved, sample) = collect(store, force)?;
            response(&saved, &sample.report, "")
        }
        Request::Clean { ref ids } | Request::Stop { ref ids, .. } => {
            validate_ids(ids)?;
            let _scan = store.lock(Gate::Scan);
            let mut sample = Sample::read(store).unwrap_or_default();
            sample.pins(&Saved::read(store)?);
            let source = if let Request::Stop { ref bindings, .. } = request {
                Source::Ports(bindings.as_deref())
            } else {
                Source::Processes
            };
            let msg = cleanup(store, &sample, ids, source)?;
            let (saved, fresh) = collect(store, false)?;
            response(&saved, &fresh.report, &msg)
        }
    }
}
