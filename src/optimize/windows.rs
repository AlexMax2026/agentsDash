//! Native snapshots for this PC. Only a target's own process family is inspected again on cleanup.
mod owner;
mod process;
mod tcp;

use super::processes::{Entry, Process, Raw, Socket};
use anyhow::{Context, Result, ensure};
use std::{mem::size_of, os::windows::io::AsRawHandle};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::{
        Power::{
            ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, GetSystemPowerStatus,
            SYSTEM_POWER_STATUS, SetThreadExecutionState,
        },
        ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION},
        Threading::{
            PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
        },
    },
};

pub(super) fn process_names() -> Result<Vec<String>> {
    process::enumerate(|_, _, name| name)
}

pub(super) fn read() -> Result<Raw> {
    let mut raw = Raw::default();
    process::collect(&mut raw, None)?;
    tcp::collect(&mut raw, None);
    let mut perf = PERFORMANCE_INFORMATION::default();
    // SAFETY: supplied buffer and length refer to the same structure.
    if unsafe { K32GetPerformanceInfo(&mut perf, size_of::<PERFORMANCE_INFORMATION>() as u32) } != 0
    {
        let mb = |pages: usize| pages as u64 * perf.PageSize as u64 / 1_000_000;
        raw.total = Some(mb(perf.PhysicalTotal));
        raw.available = Some(mb(perf.PhysicalAvailable));
        raw.commit = (perf.CommitTotal as u64 * 100).checked_div(perf.CommitLimit as u64);
    } else {
        raw.warnings.push("Memory readings unavailable.".into());
    }
    Ok(raw)
}

pub(super) fn present(row: &Entry) -> Result<bool> {
    let pid = row.pid.context("Missing process")?;
    let Some(handle) = process::open(pid, 0) else {
        return Ok(false);
    };
    Ok(process::times(handle.as_raw_handle()).is_some_and(|(start, _)| start == row.start))
}

pub(super) fn recheck(row: &Entry) -> Result<Raw> {
    let pid = row.pid.context("Missing process")?;
    let mut raw = Raw::default();
    let scope = process::collect(&mut raw, Some(pid))?;
    ensure!(
        raw.all
            .iter()
            .any(|p| p.pid == pid && p.start == row.start && p.name == row.name),
        "Process changed"
    );
    tcp::collect(&mut raw, scope.as_ref());
    ensure!(raw.connections_known, "Could not verify TCP activity");
    Ok(raw)
}

pub(super) fn stop(row: &Entry) -> Result<()> {
    let pid = row.pid.context("Missing process")?;
    ensure!(
        pid > 4
            && row.kind == "ready"
            && !row.personal
            && matches!(row.category.as_str(), "browser" | "server"),
        "Invalid selection"
    );
    let handle = process::open(pid, PROCESS_TERMINATE | PROCESS_SYNCHRONIZE)
        .context("Could not open the selected process")?;
    let handle = handle.as_raw_handle();
    ensure!(
        process::times(handle).is_some_and(|(birth, _)| birth == row.start),
        "Process changed"
    );
    ensure!(
        owner::Identity::current().is_some_and(|me| me.owns(handle)),
        "Could not verify the selected process owner"
    );
    // SAFETY: the same handle was checked for exact creation time and login ownership.
    ensure!(
        unsafe { TerminateProcess(handle, 1) } != 0,
        "Stop request denied"
    );
    ensure!(
        unsafe { WaitForSingleObject(handle, 1000) } == WAIT_OBJECT_0,
        "Stop requested, exit not yet confirmed"
    );
    Ok(())
}

pub(super) fn plugged() -> Option<bool> {
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: only the supplied status is written.
    if unsafe { GetSystemPowerStatus(&mut power) } == 0 {
        return None;
    }
    match power.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Awake {
    active: bool,
}
impl Awake {
    pub fn set(&mut self, enabled: bool, display_sleep: bool) -> bool {
        let mut flags = ES_CONTINUOUS;
        if enabled {
            flags |= ES_SYSTEM_REQUIRED;
            if !display_sleep {
                flags |= ES_DISPLAY_REQUIRED;
            }
        }
        // This thread owns the assertion for the resident host's lifetime.
        if unsafe { SetThreadExecutionState(flags) } != 0 {
            self.active = enabled;
        }
        self.active
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        self.set(false, true);
    }
}
