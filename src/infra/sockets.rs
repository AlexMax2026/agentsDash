//! A point-in-time connection view. Do not perform DNS lookups or
//! assign process counters to individual model requests.
use anyhow::Result;
#[cfg(target_os = "macos")]
use anyhow::ensure;
use serde_json::{Value, json};
use std::net::IpAddr;

fn app_of(process: &str) -> Option<&'static str> {
    let lower = process.to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    match stem {
        "codex" | "codex helper" => Some("Codex"),
        "claude" | "claude helper" => Some("Claude Code"),
        "agy" | "antigravity" | "antigravity helper" => Some("agy"),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn parse(raw: &str) -> Vec<Value> {
    let mut owner = None;
    let mut rows = Vec::new();
    for line in raw.lines() {
        let mut c = line.split(',');
        let name = c.next().unwrap_or("").trim();
        let Some((local, remote)) = name.split_once("<->") else {
            owner = name.rsplit_once('.').and_then(|(name, pid)| {
                let app = app_of(name)?;
                Some((app, name, pid.parse::<u32>().ok()?))
            });
            continue;
        };
        let Some((app, process, pid)) = owner else {
            continue;
        };
        let Some((proto, _)) = local.split_once(' ') else {
            continue;
        };
        let port_sep = if proto.ends_with('6') { '.' } else { ':' };
        let Some((ip, port)) = remote.trim().rsplit_once(port_sep) else {
            continue;
        };
        let addr = ip.split('%').next().unwrap_or("");
        let (Ok(address), Ok(port)) = (addr.parse::<IpAddr>(), port.parse::<u16>()) else {
            continue;
        };
        let mut count = || c.next()?.trim().parse::<u64>().ok();
        let received = count();
        let sent = count();
        rows.push(
            json!({"app":app,"process":process,"pid":pid,"address":address.to_string(),"port":port,
            "transport":proto.to_uppercase(),"sent":sent,"received":received}),
        );
    }
    rows
}

#[cfg(target_os = "macos")]
pub(crate) fn connections() -> Result<Value> {
    let mut cmd = std::process::Command::new("/usr/bin/nettop");
    cmd.args(["-n", "-x", "-L", "1", "-J", "bytes_in,bytes_out"]);
    for process in [
        "codex",
        "Codex",
        "Codex Helper",
        "claude",
        "Claude",
        "Claude Helper",
        "agy",
        "Antigravity",
        "Antigravity Helper",
    ] {
        cmd.args(["-p", process]);
    }
    let output = cmd.output()?;
    ensure!(output.status.success(), "Network statistics unavailable");
    Ok(json!(parse(&String::from_utf8_lossy(&output.stdout))))
}

#[cfg(windows)]
pub(crate) fn connections() -> Result<Value> {
    use std::{
        collections::HashMap,
        ffi::OsString,
        mem::{size_of, zeroed},
        net::{Ipv4Addr, Ipv6Addr},
        os::windows::ffi::OsStringExt,
        ptr,
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, INVALID_HANDLE_VALUE, NO_ERROR},
        NetworkManagement::IpHelper::{
            GetExtendedTcpTable, MIB_TCP_STATE_LISTEN, MIB_TCP6ROW_OWNER_PID,
            MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
            TCP_TABLE_OWNER_PID_ALL,
        },
        Networking::WinSock::{AF_INET, AF_INET6},
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
    };

    let mut owners: HashMap<u32, (&'static str, String)> = HashMap::new();
    // SAFETY: snapshot handle is closed before returning.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap != INVALID_HANDLE_VALUE {
        let mut entry: PROCESSENTRY32W = unsafe { zeroed() };
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = OsString::from_wide(&entry.szExeFile[..len])
                    .to_string_lossy()
                    .into_owned();
                if let Some(app) = app_of(&name) {
                    owners.insert(entry.th32ProcessID, (app, name));
                }
                if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                    break;
                }
            }
        }
        unsafe { CloseHandle(snap) };
    }
    if owners.is_empty() {
        return Ok(json!([]));
    }

    let read_table = |family: u16| -> Option<Vec<u8>> {
        let mut size: u32 = 0;
        let status = unsafe {
            GetExtendedTcpTable(
                ptr::null_mut(),
                &mut size,
                0,
                u32::from(family),
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        if status != ERROR_INSUFFICIENT_BUFFER || size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let status = unsafe {
            GetExtendedTcpTable(
                buf.as_mut_ptr().cast(),
                &mut size,
                0,
                u32::from(family),
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        };
        (status == NO_ERROR).then_some(buf)
    };

    let mut rows = Vec::new();
    if let Some(buf) = read_table(AF_INET)
        && buf.len() >= size_of::<u32>()
    {
        let count = unsafe { ptr::read_unaligned(buf.as_ptr().cast::<u32>()) } as usize;
        let base = unsafe {
            buf.as_ptr()
                .add(std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table))
        };
        let max = (buf.len() - std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table))
            / size_of::<MIB_TCPROW_OWNER_PID>();
        for i in 0..count.min(max) {
            let row = unsafe { ptr::read_unaligned(base.cast::<MIB_TCPROW_OWNER_PID>().add(i)) };
            if row.dwState == MIB_TCP_STATE_LISTEN as u32 {
                continue;
            }
            let port = u16::from_be(row.dwRemotePort as u16);
            if port == 0 {
                continue;
            }
            let Some((app, process)) = owners.get(&row.dwOwningPid) else {
                continue;
            };
            let addr = IpAddr::V4(Ipv4Addr::from(row.dwRemoteAddr.to_ne_bytes()));
            if addr.is_unspecified() {
                continue;
            }
            rows.push(json!({
                "app": app,
                "process": process,
                "pid": row.dwOwningPid,
                "address": addr.to_string(),
                "port": port,
                "transport": "TCP4",
                "sent": null,
                "received": null,
            }));
        }
    }
    if let Some(buf) = read_table(AF_INET6)
        && buf.len() >= size_of::<u32>()
    {
        let count = unsafe { ptr::read_unaligned(buf.as_ptr().cast::<u32>()) } as usize;
        let base = unsafe {
            buf.as_ptr()
                .add(std::mem::offset_of!(MIB_TCP6TABLE_OWNER_PID, table))
        };
        let max = (buf.len() - std::mem::offset_of!(MIB_TCP6TABLE_OWNER_PID, table))
            / size_of::<MIB_TCP6ROW_OWNER_PID>();
        for i in 0..count.min(max) {
            let row = unsafe { ptr::read_unaligned(base.cast::<MIB_TCP6ROW_OWNER_PID>().add(i)) };
            if row.dwState == MIB_TCP_STATE_LISTEN as u32 {
                continue;
            }
            let port = u16::from_be(row.dwRemotePort as u16);
            if port == 0 {
                continue;
            }
            let Some((app, process)) = owners.get(&row.dwOwningPid) else {
                continue;
            };
            let addr = IpAddr::V6(Ipv6Addr::from(row.ucRemoteAddr));
            if addr.is_unspecified() {
                continue;
            }
            rows.push(json!({
                "app": app,
                "process": process,
                "pid": row.dwOwningPid,
                "address": addr.to_string(),
                "port": port,
                "transport": "TCP6",
                "sent": null,
                "received": null,
            }));
        }
    }
    Ok(json!(rows))
}
