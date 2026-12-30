//! Take a complete Toolhelp parent map before opening any individual process.
use super::{Process, Raw, owner};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{HashMap, HashSet},
    io,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use windows_sys::Win32::{
    Foundation::{ERROR_NO_MORE_FILES, FILETIME, GetLastError, HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

pub(super) fn enumerate<T>(mut item: impl FnMut(u32, u32, String) -> T) -> Result<Vec<T>> {
    // SAFETY: the process-only snapshot is independent of a target PID. Own every valid handle.
    let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error()).context("Could not list Windows processes");
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: the initialized record remains writable until iteration completes.
    if unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) } == 0 {
        return Err(io::Error::last_os_error()).context("No processes visible");
    }
    let mut rows = Vec::new();
    loop {
        let length = entry
            .szExeFile
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..length]);
        rows.push(item(entry.th32ProcessID, entry.th32ParentProcessID, name));
        // SAFETY: same snapshot and record as the initial Process32FirstW call.
        if unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) } == 0 {
            // A partial parent map must never turn a live child into an orphan.
            if unsafe { GetLastError() } != ERROR_NO_MORE_FILES {
                return Err(io::Error::last_os_error()).context("Incomplete Windows process list");
            }
            return Ok(rows);
        }
    }
}

pub(super) fn open(pid: u32, extra: u32) -> Option<OwnedHandle> {
    // SAFETY: request a private, non-inheritable handle and close it on all paths.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | extra, 0, pid) };
    (!handle.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(handle) })
}

pub(super) fn times(handle: HANDLE) -> Option<(u64, u64)> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: the caller holds the process handle and the output records are disjoint.
    let ok = unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    if ok == 0 || ticks(creation) == 0 || ticks(exit) != 0 {
        return None;
    }
    Some((
        ticks(creation),
        ticks(kernel).saturating_add(ticks(user)) / 10_000,
    ))
}

// Keep the target, all of its helpers and the entire launcher chain. Do not include
// other children of the launcher. PID cycles from reuse terminate at the visited set.
fn family(all: &[Process], target: u32) -> HashSet<u32> {
    let mut children = HashMap::<u32, Vec<u32>>::new();
    let mut parents = HashMap::new();
    for p in all {
        children.entry(p.parent).or_default().push(p.pid);
        parents.insert(p.pid, p.parent);
    }
    let mut ids = HashSet::new();
    let mut todo = vec![target];
    while let Some(pid) = todo.pop() {
        if ids.insert(pid)
            && let Some(group) = children.get(&pid)
        {
            todo.extend_from_slice(group);
        }
    }
    let mut pid = target;
    while let Some(&parent) = parents.get(&pid) {
        if parent == 0 || !ids.insert(parent) {
            break;
        }
        pid = parent;
    }
    ids
}

pub(super) fn collect(raw: &mut Raw, target: Option<u32>) -> Result<Option<HashSet<u32>>> {
    raw.all = enumerate(|pid, parent, name| Process {
        pid,
        parent,
        name,
        ..Default::default()
    })?;
    let scope = target.map(|pid| family(&raw.all, pid));
    if let Some(ids) = &scope {
        raw.all.retain(|p| ids.contains(&p.pid));
    }
    let identity = owner::Identity::current();
    let mut denied = 0;
    let mut measured = 0;
    for p in &mut raw.all {
        if p.pid <= 4 {
            continue;
        }
        let Some(handle) = open(p.pid, 0) else {
            continue;
        };
        let handle = handle.as_raw_handle();
        let Some((start, cpu)) = times(handle) else {
            continue;
        };
        p.start = start;
        p.cpu_ms = cpu;
        let mut memory = PROCESS_MEMORY_COUNTERS::default();
        // SAFETY: the record is sized for K32GetProcessMemoryInfo and the process is still open.
        if unsafe {
            K32GetProcessMemoryInfo(
                handle,
                &mut memory,
                size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            )
        } != 0
        {
            p.bytes = memory.WorkingSetSize as u64;
            measured += 1;
        }
        if owner::candidate(&p.name)
            && !identity
                .as_ref()
                .is_some_and(|me| owner::describe(p, handle, me))
        {
            denied += 1;
        }
    }
    if let Some(pid) = target {
        ensure!(
            raw.all.iter().any(|p| p.pid == pid && p.own),
            "Process ownership or command changed"
        );
        ensure!(
            raw.all.iter().all(|p| p.start != 0),
            "Process activity could not be verified"
        );
    } else {
        // Keep inaccessible services in the listener map. Missing child CPU time must
        // disqualify a whole browser group even if its parent could be queried.
        let parents: HashMap<_, _> = raw.all.iter().map(|p| (p.pid, p.parent)).collect();
        let mut blocked = HashSet::new();
        for p in raw.all.iter().filter(|p| p.start == 0) {
            let mut pid = p.parent;
            while pid != 0 && blocked.insert(pid) {
                let Some(&parent) = parents.get(&pid) else {
                    break;
                };
                pid = parent;
            }
        }
        for p in &mut raw.all {
            if blocked.contains(&p.pid) {
                p.own = false;
            }
        }
        if identity.is_none() {
            raw.warnings
                .push("Could not verify your Windows login. Cleanup is disabled.".into());
        } else if denied > 0 {
            raw.warnings.push(format!("Ownership or arguments unavailable for {denied} development processes. They are excluded from cleanup."));
        }
        if measured == 0 {
            raw.warnings
                .push("Process memory readings unavailable.".into());
        }
    }
    Ok(scope)
}
