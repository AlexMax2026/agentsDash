//! Read kernel process identities, TCP state and CoreSimulator independently.
//! No shell and no caller-supplied executables, paths or device selectors.
use super::processes::{Device, Entry, Process, Raw, Socket};
use crate::infra::program;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
mod inventory;
use std::{
    collections::{BTreeMap, HashSet},
    mem::{MaybeUninit, size_of},
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

fn output(exe: &str, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new(exe);
    cmd.args(args).env("LC_ALL", "C");
    let out = program::run(cmd, "", Duration::from_secs(6))?.context("System query timed out")?;
    ensure!(out.ok, "System query unavailable");
    Ok(out.text)
}

fn info(pid: i32) -> Option<libc::proc_taskallinfo> {
    let mut data = MaybeUninit::<libc::proc_taskallinfo>::uninit();
    let size = size_of::<libc::proc_taskallinfo>() as i32;
    // SAFETY: The requested flavor fills exactly one proc_taskallinfo.
    unsafe {
        (libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTASKALLINFO,
            0,
            data.as_mut_ptr().cast(),
            size,
        ) == size)
            .then(|| data.assume_init())
    }
}

fn text(bytes: &[libc::c_char]) -> String {
    let v: Vec<_> = bytes
        .iter()
        .take_while(|b| **b != 0)
        .map(|b| *b as u8)
        .collect();
    String::from_utf8_lossy(&v).into_owned()
}

fn cwd(pid: i32) -> String {
    let mut data = MaybeUninit::<libc::proc_vnodepathinfo>::uninit();
    let size = size_of::<libc::proc_vnodepathinfo>() as i32;
    // SAFETY: As above, using the vnode path flavor and matching type.
    unsafe {
        if libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            data.as_mut_ptr().cast(),
            size,
        ) != size
        {
            return String::new();
        }
        text(data.assume_init().pvi_cdir.vip_path.as_flattened())
    }
}

fn arguments(pid: i32, buffer: &mut [u8]) -> String {
    let mut key = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size = buffer.len();
    // SAFETY: capacity is passed by reference, with no sysctl input payload.
    if unsafe {
        libc::sysctl(
            key.as_mut_ptr(),
            3,
            buffer.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    } != 0
        || size <= 4
    {
        return String::new();
    }
    // The executable path precedes argv. Never include the environment.
    let count = u32::from_ne_bytes(buffer[..4].try_into().unwrap()) as usize;
    let data = &buffer[4..size];
    let Some(end) = data.iter().position(|v| *v == 0) else {
        return String::new();
    };
    let Some(start) = data[end..].iter().position(|v| *v != 0) else {
        return String::new();
    };
    data[end + start..]
        .split(|v| *v == 0)
        .take(count)
        .map(|s| String::from_utf8_lossy(s))
        .collect::<Vec<_>>()
        .join(" ")
}

fn birth(b: &libc::proc_bsdinfo) -> u64 {
    b.pbi_start_tvsec * 1_000_000 + b.pbi_start_tvusec
}

#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    fn mach_timebase_info(clock: *mut Timebase) -> i32;
}

fn all_ids() -> Result<Vec<i32>> {
    let mut ids = vec![0i32; 65536];
    // SAFETY: proc_listallpids writes at most the supplied buffer size in bytes.
    let n = unsafe { libc::proc_listallpids(ids.as_mut_ptr().cast(), (ids.len() * 4) as i32) };
    ensure!(n > 0 && n < ids.len() as i32, "Process list unavailable");
    ids.truncate(n as usize);
    Ok(ids)
}

fn processes(ids: &[i32]) -> Result<Vec<Process>> {
    let mut clock = Timebase { numer: 1, denom: 1 };
    // SAFETY: mach_timebase_info writes into the supplied structure.
    ensure!(
        unsafe { mach_timebase_info(&mut clock) } == 0 && clock.denom != 0,
        "CPU clock unavailable"
    );
    let mut buffer = vec![0; 262144];
    let mut all = Vec::new();
    for &pid in ids {
        let Some(v) = info(pid) else { continue };
        let b = v.pbsd;
        let t = v.ptinfo;
        let mut name = text(&b.pbi_name);
        if name.is_empty() {
            name = text(&b.pbi_comm);
        }
        let own = b.pbi_uid == unsafe { libc::geteuid() };
        let mut project = String::new();
        let mut args = String::new();
        let lower = name.to_ascii_lowercase();
        if own
            && [
                "chrom",
                "headless",
                "firefox",
                "msedge",
                "python",
                "node",
                "deno",
                "bun",
                "dotnet",
                "uvicorn",
                "launchd_sim",
            ]
            .iter()
            .any(|w| lower.contains(w))
            && !lower.contains("helper")
        {
            args = arguments(pid, &mut buffer);
            let dir = cwd(pid);
            if lower == "launchd_sim" {
                args.push_str(&dir);
            }
            project = Path::new(&dir)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
        }
        let ticks = t.pti_total_user.saturating_add(t.pti_total_system);
        all.push(Process {
            pid: b.pbi_pid,
            parent: b.pbi_ppid,
            start: birth(&b),
            name,
            args,
            bytes: t.pti_resident_size,
            cpu_ms: (ticks as f64 * clock.numer as f64 / clock.denom as f64 / 1e6) as u64,
            own,
            project,
        });
    }
    ensure!(!all.is_empty(), "No processes visible");
    Ok(all)
}

// A process header proves that lsof saw a PID, but not that it saw every socket.
// Check its per-file records against the kernel's socket descriptors for the family.
type SocketIds = HashSet<(u32, i32)>;

fn socket_ids(ids: &[i32]) -> Result<SocketIds> {
    let mut expected = SocketIds::new();
    let empty = libc::proc_fdinfo {
        proc_fd: 0,
        proc_fdtype: 0,
    };
    let mut buffer = vec![empty; 256];
    for &pid in ids {
        loop {
            let bytes = size_of_val(&buffer[..]);
            // SAFETY: PROC_PIDLISTFDS fills the supplied array of proc_fdinfo records.
            let n = unsafe {
                libc::proc_pidinfo(
                    pid,
                    libc::PROC_PIDLISTFDS,
                    0,
                    buffer.as_mut_ptr().cast(),
                    bytes as i32,
                )
            };
            ensure!(
                n > 0 && n as usize <= bytes && n % libc::PROC_PIDLISTFD_SIZE == 0,
                "Could not verify process descriptors"
            );
            let count = (n / libc::PROC_PIDLISTFD_SIZE) as usize;
            if count + 1 >= buffer.len() {
                ensure!(buffer.len() < 65536, "Process descriptor limit reached");
                buffer.resize(buffer.len() * 2, empty);
                continue;
            }
            for fd in &buffer[..count] {
                if fd.proc_fdtype == libc::PROX_FDTYPE_SOCKET as u32 {
                    expected.insert((pid as u32, fd.proc_fd));
                }
            }
            break;
        }
    }
    Ok(expected)
}

// -F0 separates fields with NUL and records with newline. File names can
// contain newlines, so only a NUL followed by newline ends a record.
fn sockets(text: &str, mut expected: Option<SocketIds>) -> Result<Vec<Socket>> {
    ensure!(
        text.len() < 2 * 1024 * 1024 && text.ends_with("\0\n"),
        "Incomplete TCP inventory"
    );
    let mut pid = 0u32;
    let mut rows = Vec::new();
    for record in text.split_terminator("\0\n") {
        let mut fields = record.split('\0');
        let header = fields.next().unwrap_or_default();
        if let Some(value) = header.strip_prefix('p') {
            pid = value.parse().context("Invalid process header")?;
            continue;
        }
        let fd = header
            .strip_prefix('f')
            .context("Missing file descriptor")?;
        ensure!(pid > 0, "Missing process header");
        let number = fd.parse::<i32>().ok();
        let required = expected
            .as_mut()
            .is_some_and(|set| number.is_some_and(|id| set.remove(&(pid, id))));
        let mut protocol = None;
        let mut kind = None;
        let mut endpoint = None;
        let mut state = None;
        for field in fields {
            if let Some(value) = field.strip_prefix('P') {
                protocol = Some(value);
            } else if let Some(value) = field.strip_prefix('t') {
                kind = Some(value);
            } else if let Some(value) = field.strip_prefix('n') {
                endpoint = Some(value);
            } else if let Some(value) = field.strip_prefix("TST=") {
                state = Some(value);
            }
        }
        if protocol != Some("TCP") {
            // A descriptor can disappear or be reused between kernel reads.
            // Only explicitly identified non-TCP sockets can be ignored.
            ensure!(
                expected.is_some()
                    && (!required
                        || matches!(protocol, Some("UDP" | "ICMP" | "ICMPV6"))
                        || matches!(
                            kind,
                            Some("unix" | "systm" | "route" | "ndrv" | "key" | "KQUEUE")
                        )),
                "Socket protocol could not be verified"
            );
            continue;
        }
        let state = state
            .filter(|v| !v.is_empty())
            .context("Missing TCP state")?;
        let listening = state == "LISTEN";
        let local = endpoint
            .and_then(|s| s.split("->").next())
            .and_then(|s| s.rsplit_once(':'));
        let (address, port) = match local {
            Some((address, port)) if !address.is_empty() => {
                (address.trim_matches(['[', ']']), port.parse::<u16>().ok())
            }
            _ => ("", None),
        };
        // A non-listener is always busy, even for an unbound or unnamed endpoint.
        ensure!(
            !listening || port.is_some_and(|p| p > 0),
            "Missing listener port"
        );
        rows.push(Socket {
            pid,
            port: port.unwrap_or(0),
            address: address.into(),
            listening,
        });
    }
    ensure!(
        expected.is_none_or(|set| set.is_empty()),
        "Some sockets could not be verified"
    );
    Ok(rows)
}

fn devices(data: &Value) -> Result<Vec<Device>> {
    let mut devices = Vec::new();
    for (key, items) in data["devices"].as_object().context("Missing devices")? {
        let Some((_, ver)) = key.split_once(".iOS-") else {
            continue;
        };
        for item in items.as_array().context("Missing devices")? {
            let Some(udid) = item["udid"].as_str().filter(|s| valid_device(s)) else {
                continue;
            };
            devices.push(Device {
                device: udid.into(),
                name: item["name"].as_str().unwrap_or("iOS Simulator").into(),
                tool: format!("iOS {}", ver.replace('-', ".")),
                state: item["state"].as_str().unwrap_or("Unknown").into(),
                process: None,
            });
        }
    }
    devices.sort_by_key(|d| (d.state != "Booted", d.name.clone()));
    Ok(devices)
}

fn valid_device(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

fn runtimes(data: &Value, mounts: Option<&HashSet<String>>) -> Result<Vec<Value>> {
    let mut images = BTreeMap::<&str, Value>::new();
    for item in data.as_object().context("Missing runtime list")?.values() {
        if item["platformIdentifier"] != "com.apple.platform.iphonesimulator" {
            continue;
        }
        let Some(path) = item["path"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let volume = item["mountPath"].as_str().unwrap_or_default();
        let mounted = mounts.map(|m| !volume.is_empty() && m.contains(volume));
        let row=images.entry(path).or_insert_with(||json!({
            "image":path,"os":format!("iOS {}",item["version"].as_str().unwrap_or("Unknown")),
            "volume":volume,"mb":item["sizeBytes"].as_u64().unwrap_or(0)/1_000_000,"mounted":mounted,"states":[]
        }));
        if mounted == Some(true) {
            row["mounted"] = json!(true);
            row["volume"] = json!(volume);
        }
        if let Some(state) = item["state"].as_str() {
            let states = row["states"].as_array_mut().unwrap();
            if !states.iter().any(|s| s == state) {
                states.push(json!(state));
            }
        }
    }
    Ok(images.into_values().collect())
}

/// Whether `xcrun` can reach the simulator tool. The Command Line Tools do not include it, and
/// without any developer tools `xcrun` makes macOS ask the user to install them.
fn xcode_selected() -> bool {
    output("/usr/bin/xcode-select", &["-p"]).is_ok_and(|dir| is_xcode(&dir))
}

fn is_xcode(developer: &str) -> bool {
    let dir = developer.trim_end();
    !dir.is_empty() && dir != inventory::COMMAND_LINE_TOOLS
}

fn simctl(args: &[&str]) -> Result<Value> {
    ensure!(xcode_selected(), "No Xcode selected");
    let args = [&["simctl"][..], args].concat();
    Ok(serde_json::from_str(&output("/usr/bin/xcrun", &args)?)?)
}

pub(super) fn read(store: &super::Store, force: bool) -> Result<Raw> {
    let mut raw = Raw::default();
    inventory::memory(&mut raw);
    raw.all = processes(&all_ids()?)?;
    inventory::simulators(store, force, &mut raw);
    if let Ok(text) = output("/usr/sbin/lsof", &["-nP", "-iTCP", "-FpfPntT0"])
        && let Ok(rows) = sockets(&text, None)
    {
        raw.connections_known = !rows.is_empty();
        raw.sockets = rows;
    }
    Ok(raw)
}

pub(super) fn present(row: &Entry) -> Result<bool> {
    Ok(info(row.pid.context("Missing process")? as i32)
        .is_some_and(|p| birth(&p.pbsd) == row.start))
}

fn family(pid: u32) -> Result<Vec<i32>> {
    const PROC_PPID_ONLY: u32 = 6;
    let mut pending = vec![pid as i32];
    let mut seen = HashSet::new();
    let mut children = [0i32; 1024];
    while let Some(parent) = pending.pop() {
        ensure!(
            seen.insert(parent) && seen.len() <= 1024,
            "Process tree changed"
        );
        // SAFETY: PROC_PPID_ONLY yields a byte count of child pids in this buffer.
        let bytes = unsafe {
            libc::proc_listpids(
                PROC_PPID_ONLY,
                parent as u32,
                children.as_mut_ptr().cast(),
                size_of_val(&children) as i32,
            )
        };
        ensure!(
            bytes >= 0 && (bytes as usize) < size_of_val(&children) && bytes % 4 == 0,
            "Could not verify child processes"
        );
        pending.extend_from_slice(&children[..bytes as usize / 4]);
    }
    let mut ids: Vec<_> = seen.into_iter().collect();
    ids.sort_unstable();
    Ok(ids)
}

pub(super) fn recheck(row: &Entry) -> Result<Raw> {
    let mut raw = Raw::default();
    let pid = row.pid.context("Missing process")?;
    ensure!(present(row)?, "Process changed");
    if row.device.is_some() {
        raw.devices = devices(&simctl(&["list", "devices", "booted", "--json"])?)?;
    }
    let ids = family(pid)?;
    let expected = socket_ids(&ids)?;
    if !expected.is_empty() {
        // Only request descriptors which can be sockets. This avoids listing every
        // open file in a large browser or simulator and bounds the lsof response.
        let owners: HashSet<_> = expected.iter().map(|(p, _)| *p).collect();
        let fds: HashSet<_> = expected.iter().map(|(_, fd)| *fd).collect();
        let filter = owners
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let files = fds
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let data = output(
            "/usr/sbin/lsof",
            &["-nP", "-a", "-p", &filter, "-d", &files, "-FpfPntT0"],
        )?;
        raw.sockets = sockets(&data, Some(expected.clone()))?;
    }
    ensure!(socket_ids(&ids)? == expected, "Socket descriptors changed");
    raw.connections_known = true;
    raw.all = processes(&ids)?;
    ensure!(
        raw.all.len() == ids.len() && family(pid)? == ids,
        "Process tree changed"
    );
    if row.device.is_some() {
        // A debugger may sit outside launchd_sim. Its name alone blocks shutdown.
        for id in all_ids()? {
            if ids.binary_search(&id).is_ok() {
                continue;
            }
            let mut buf = [0; 64];
            // SAFETY: proc_name writes a NUL-terminated name within the buffer.
            if unsafe { libc::proc_name(id, buf.as_mut_ptr().cast(), buf.len() as u32) } > 0 {
                let name = text(&buf);
                if super::processes::debugger(&name) {
                    anyhow::bail!("A simulator, test or debugger is active");
                }
            }
        }
    }
    Ok(raw)
}

pub(super) fn stop(row: &Entry) -> Result<()> {
    let pid = row.pid.context("Missing process")? as i32;
    let current = info(pid).context("Process exited")?.pbsd;
    ensure!(
        pid > 1 && birth(&current) == row.start && current.pbi_uid == unsafe { libc::geteuid() },
        "Process changed"
    );
    if let Some(device) = &row.device {
        ensure!(
            valid_device(device) && row.category == "device",
            "Invalid device"
        );
        output("/usr/bin/xcrun", &["simctl", "shutdown", device])?;
    } else {
        ensure!(
            matches!(row.category.as_str(), "browser" | "server") && current.pbi_ppid == 1,
            "Launcher changed"
        );
        // A single verified root, never a process group or a name pattern.
        ensure!(
            unsafe { libc::kill(pid, libc::SIGTERM) } == 0,
            "Stop request denied"
        );
        for _ in 0..12 {
            if info(pid).is_none_or(|v| birth(&v.pbsd) != row.start) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        anyhow::bail!("Stop requested, exit not yet confirmed");
    }
    Ok(())
}

mod power;
pub(super) use power::plugged;

#[derive(Default)]
pub(super) struct Awake(Option<(Child, bool)>);
impl Awake {
    pub fn set(&mut self, enabled: bool, display_sleep: bool) -> bool {
        if let Some((child, display)) = &mut self.0 {
            if enabled && *display == display_sleep && matches!(child.try_wait(), Ok(None)) {
                return true;
            }
            let _ = child.kill();
            let _ = child.wait();
            self.0 = None;
        }
        if enabled {
            self.0 = Command::new("/usr/bin/caffeinate")
                .arg(if display_sleep { "-i" } else { "-di" })
                .arg("-w")
                .arg(std::process::id().to_string())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
                .map(|child| (child, display_sleep));
        }
        self.0.is_some()
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        self.set(false, true);
    }
}
