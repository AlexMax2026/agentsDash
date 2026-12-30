//! Classify a process tree once for both the Processes and Ports tabs.
use super::{Saved, os, seconds};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Default, Deserialize)]
pub(super) struct Process {
    pub pid: u32,
    pub parent: u32,
    pub start: u64,
    pub name: String,
    pub args: String,
    pub bytes: u64,
    pub cpu_ms: u64,
    pub own: bool,
    #[serde(default)]
    pub project: String,
}
#[derive(Deserialize)]
pub(super) struct Socket {
    pub pid: u32,
    pub address: String,
    pub port: u16,
    pub listening: bool,
}

#[derive(Default)]
pub(super) struct Raw {
    pub all: Vec<Process>,
    pub sockets: Vec<Socket>,
    pub connections_known: bool,
    pub total: Option<u64>,
    pub available: Option<u64>,
    pub pressure: Option<String>,
    pub commit: Option<u64>,
    pub devices: Vec<Device>,
    pub runtimes: Vec<Value>,
    pub warnings: Vec<String>,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Device {
    pub device: String,
    pub name: String,
    pub tool: String,
    pub state: String,
    pub process: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub(super) struct Entry {
    pub id: String,
    #[serde(rename = "type")]
    pub category: String,
    pub name: String,
    tool: String,
    pub pid: Option<u32>,
    count: usize,
    agent: String,
    project: String,
    session: String,
    cpu: Option<f64>,
    pub mb: u64,
    pub idle: Option<i64>,
    pub kind: String,
    pub(super) reason: String,
    pub personal: bool,
    pub device: Option<String>,
    pub(super) port: Option<u16>,
    pub(super) address: String,
    conflict: bool,
    #[serde(skip)]
    pub start: u64,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct Report {
    pub scanned: i64,
    pub rows: Vec<Entry>,
    pub ports: Vec<Entry>,
    ranks: Vec<Value>,
    total: Option<u64>,
    available: Option<u64>,
    pub disk_free: Option<u64>,
    disk_total: Option<u64>,
    pub devices: Vec<Device>,
    pub runtimes: Vec<Value>,
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub pressure: Option<String>,
    #[serde(skip)]
    pub commit: Option<u64>,
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub(super) struct Observation {
    #[serde(default)]
    pub start: u64,
    at: i64,
    quiet_since: i64,
    cpu_ms: u64,
    agent: String,
    project: String,
    test: bool,
    // Missing evidence can only restart the observation window, never enable cleanup.
    #[serde(default)]
    unattended: bool,
}

impl Observation {
    pub(super) fn invalidate(&mut self) {
        self.quiet_since = 0;
        self.unattended = false;
    }
}

impl Report {
    // Keep the unpinned verdict in the cache so both tabs can change a pin
    // without throwing away the reason or repeating the inventory.
    pub fn apply_pins(
        &mut self,
        pins: &HashSet<String>,
        observations: &HashMap<String, Observation>,
    ) {
        for row in self.rows.iter_mut().chain(&mut self.ports) {
            row.personal = pins.contains(&row.id);
            if row.personal {
                row.kind = "protected".into();
                row.reason = "Protected by you.".into();
            }
            if let Some(old) = observations.get(&row.id) {
                row.start = old.start;
            }
        }
    }
}

const QUIET_CPU_MS_PER_SECOND: u64 = 5;
const ACTION_WINDOW_SECONDS: u64 = 5;

pub(super) fn revalidate(
    row: &Entry,
    previous: &Observation,
    expected: Option<&HashSet<(&str, u16)>>,
) -> Result<Entry> {
    verify_samples(row, previous, expected, || {
        Ok((os::recheck(row)?, seconds()))
    })
}

fn verify_samples(
    row: &Entry,
    previous: &Observation,
    expected: Option<&HashSet<(&str, u16)>>,
    mut sample: impl FnMut() -> Result<(Raw, i64)>,
) -> Result<Entry> {
    ensure!(
        row.start != 0 && row.start == previous.start,
        "Process changed"
    );
    let mut baseline = previous.clone();
    for _ in 0..2 {
        let (raw, at) = sample()?;
        let elapsed = at.abs_diff(baseline.at);
        let cpu = baseline.cpu_ms;
        // A targeted query must never replace unrelated observations or pins.
        let mut scratch = Saved::default();
        scratch.observations.insert(row.id.clone(), baseline);
        let report = classify(&mut scratch, raw, at, None);
        let candidates = if let Some(expected) = expected {
            let live: HashSet<_> = report
                .ports
                .iter()
                .filter(|item| item.id == row.id)
                .filter_map(|item| Some((item.address.as_str(), item.port?)))
                .collect();
            ensure!(
                !expected.is_empty() && live == *expected,
                "Listener addresses changed"
            );
            report.ports
        } else {
            report.rows
        };
        let current = candidates
            .into_iter()
            .find(|item| {
                item.id == row.id
                    && item.category == row.category
                    && item.kind == "ready"
                    && item.start == row.start
            })
            .context("Activity changed")?;
        if elapsed <= ACTION_WINDOW_SECONDS {
            return Ok(current);
        }
        // A long average can hide a recent CPU burst. Cap the allowed increase
        // and require another short-interval reading before stopping an old selection.
        baseline = scratch
            .observations
            .remove(&row.id)
            .context("Missing process identity")?;
        ensure!(
            baseline.cpu_ms.abs_diff(cpu) <= ACTION_WINDOW_SECONDS * QUIET_CPU_MS_PER_SECOND,
            "CPU activity changed. Refresh before stopping."
        );
    }
    anyhow::bail!("Could not verify recent activity")
}

fn name(p: &Process) -> String {
    p.name
        .to_ascii_lowercase()
        .trim_end_matches(".exe")
        .to_owned()
}

pub(super) fn debugger(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().trim_end_matches(".exe"),
        "xcodebuild" | "xctest" | "lldb" | "debugserver" | "simulator"
    ) || name.ends_with("-Runner")
}

fn agent(p: &Process) -> &'static str {
    match name(p).as_str() {
        "codex" | "codex-cli" | "codex helper" => "Codex",
        "claude" | "claude helper" => "Claude Code",
        "agy" | "antigravity" | "antigravity helper" => "Antigravity",
        _ => "",
    }
}

fn tool(p: &Process) -> Option<(&'static str, &'static str)> {
    let n = name(p);
    let a = p.args.to_ascii_lowercase();
    let browser = n.contains("chrom") || n == "msedge" || n.contains("headless") || n == "firefox";
    if browser
        && !a.is_empty()
        && !n.contains("helper")
        && (a
            .split_whitespace()
            .any(|arg| arg == "--headless" || arg.starts_with("--headless="))
            || n.contains("headless"))
        && !a.contains("--type=")
    {
        let t = if a.contains("playwright") {
            "Playwright"
        } else if a.contains("puppeteer") {
            "Puppeteer"
        } else {
            "Headless browser"
        };
        return Some(("browser", t));
    }
    if matches!(
        n.as_str(),
        "cargo" | "rustc" | "xcodebuild" | "msbuild" | "swift-frontend" | "clang" | "clang++"
    ) {
        return Some(("compiler", "Build tool"));
    }
    if n.contains("watchman") {
        return Some(("watcher", "File watcher"));
    }
    if n.starts_with("mcp-") {
        return Some(("mcp", "MCP server"));
    }
    if n == "node"
        || n == "bun"
        || n.starts_with("python")
        || n == "deno"
        || n == "uvicorn"
        || n == "dotnet"
    {
        // A checkout name or arbitrary application argument may contain "vite".
        // Match the actual script, never the full command line or an eval payload.
        let mut words = a.split_whitespace();
        let mut script = words.next().unwrap_or_default();
        if script.starts_with('"') && !script.ends_with('"') {
            script = words.find(|word| word.ends_with('"')).unwrap_or_default();
        }
        let base = |word: &str| {
            word.trim_matches('"')
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .trim_end_matches(".exe")
                .to_owned()
        };
        if base(script) == n {
            script = words.next().unwrap_or_default();
        }
        if script == "-m" && n.starts_with("python") {
            script = words.next().unwrap_or_default();
        }
        let script = base(script);
        return match script.trim_end_matches(".js").trim_end_matches(".mjs") {
            "vitest" => Some(("test", "Vitest")),
            "playwright" => Some(("test", "Playwright")),
            "puppeteer" => Some(("test", "Puppeteer")),
            "pytest" => Some(("test", "pytest")),
            "jest" => Some(("test", "Jest")),
            "vite" if n == "node" || n == "bun" => Some(("server", "Vite")),
            "next" if words.next() == Some("dev") => Some(("server", "Next.js")),
            "uvicorn" | "uvicorn.exe" => Some(("server", "Uvicorn")),
            "http.server" if n.starts_with("python") => Some(("server", "Python HTTP")),
            "webpack" if n == "node" => Some(("server", "Webpack")),
            "--watch" => Some(("watcher", "File watcher")),
            _ if a.contains("mcp") => Some(("mcp", "MCP server")),
            _ if a.contains("playwright") => Some(("test", "Playwright")),
            _ if a.contains("puppeteer") => Some(("test", "Puppeteer")),
            _ => None,
        };
    }
    None
}

fn ancestors<'a>(
    p: &'a Process,
    by: &'a HashMap<u32, &Process>,
) -> impl Iterator<Item = &'a Process> {
    std::iter::successors(Some(p), move |child| {
        by.get(&child.parent)
            .copied()
            .filter(|parent| parent.pid != child.pid && parent.start <= child.start)
    })
    .take(32)
}

pub(super) fn classify(
    saved: &mut Saved,
    mut raw: Raw,
    at: i64,
    disk: Option<(u64, u64)>,
) -> Report {
    let mut result = Report {
        scanned: at,
        total: raw.total,
        available: raw.available,
        pressure: raw.pressure,
        commit: raw.commit,
        warnings: raw.warnings,
        disk_free: disk.map(|v| v.0),
        disk_total: disk.map(|v| v.1),
        runtimes: raw.runtimes,
        ..Default::default()
    };
    let mut totals = BTreeMap::<&str, u64>::new();
    let mut by = HashMap::new();
    let mut tools = HashMap::new();
    let mut roots = HashMap::new();
    let mut debugging = false;
    for p in &raw.all {
        *totals.entry(&p.name).or_default() += p.bytes;
        by.insert(p.pid, p);
        if let Some(t) = tool(p) {
            tools.insert(p.pid, t);
        }
        if debugger(&p.name) {
            debugging = true;
        }
        if name(p) == "launchd_sim" {
            for dev in &raw.devices {
                if dev.state == "Booted" && p.args.contains(&dev.device) {
                    roots.insert(p.pid, dev.device.clone());
                }
            }
        }
    }
    let mut ranked: Vec<_> = totals.into_iter().collect();
    ranked.sort_by_key(|v| std::cmp::Reverse(v.1));
    result.ranks = ranked
        .into_iter()
        .take(12)
        .map(|(name, bytes)| json!({"name":name,"mb":bytes/1_000_000}))
        .collect();
    if !raw.connections_known {
        result
            .warnings
            .push("TCP activity could not be verified. Cleanup is paused.".into());
    }
    if disk.is_none() {
        result.warnings.push("Disk capacity unavailable.".into());
    }
    let mut groups = HashMap::<u32, Vec<&Process>>::new();
    let parents: HashSet<_> = raw.all.iter().map(|p| p.parent).collect();
    let mut busy = HashSet::new();
    let mut listeners = BTreeMap::<u32, Vec<&Socket>>::new();
    for s in &raw.sockets {
        if s.listening {
            listeners.entry(s.pid).or_default().push(s);
        } else {
            busy.insert(s.pid);
        }
    }
    for p in &raw.all {
        let owner = ancestors(p, &by)
            .filter(|v| {
                roots.contains_key(&v.pid) || tools.get(&v.pid).is_some_and(|t| t.0 == "browser")
            })
            .last();
        if let Some(owner) = owner {
            groups.entry(owner.pid).or_default().push(p);
        } else if tools.contains_key(&p.pid) || listeners.contains_key(&p.pid) {
            groups.insert(p.pid, vec![p]);
        }
    }
    let mut previous = std::mem::take(&mut saved.observations);
    for (pid, group) in groups {
        let p = by[&pid];
        let dev = roots
            .get(&pid)
            .and_then(|udid| raw.devices.iter_mut().find(|d| d.device == *udid));
        let (category, label) = if dev.is_some() {
            ("device", "Simulator")
        } else {
            tools
                .get(&pid)
                .copied()
                .unwrap_or(("service", "TCP listener"))
        };
        let id = identity(p, dev.as_deref().map(|d| d.device.as_str()));
        let (title, tool, device) = if let Some(d) = dev {
            d.process = Some(id.clone());
            (d.name.clone(), d.tool.clone(), Some(d.device.clone()))
        } else {
            (p.name.clone(), label.to_string(), None)
        };
        let old = previous.remove(&id).unwrap_or_default();
        let agent = ancestors(p, &by)
            .map(agent)
            .find(|name| !name.is_empty())
            .map(str::to_owned)
            .unwrap_or(old.agent);
        let project = if p.project.is_empty() {
            old.project
        } else {
            p.project.clone()
        };
        let cpu_ms = group.iter().map(|p| p.cpu_ms).sum::<u64>();
        let elapsed = at - old.at;
        let cpu = (old.at > 0 && elapsed > 0 && cpu_ms >= old.cpu_ms)
            .then(|| (cpu_ms - old.cpu_ms) as f64 / (elapsed as f64 * 10.0));
        let connected = group.iter().any(|p| busy.contains(&p.pid));
        let has_test = category == "device"
            && group
                .iter()
                .any(|p| p.name.ends_with("-Runner") || p.name == "xctest");
        let test = old.test || has_test;
        let personal = saved.protected.contains(&id);
        let orphan = if cfg!(windows) {
            p.parent > 0 && !by.contains_key(&p.parent)
        } else {
            p.parent == 1
        };
        // Never count time attached to the launcher or a debugger as idle.
        let workers = category == "server" && parents.contains(&pid);
        let unattended = raw.connections_known
            && !workers
            && !connected
            && !has_test
            && if category == "device" {
                !debugging
            } else {
                orphan
            };
        let quiet = unattended
            && old.unattended
            && old.at > 0
            && (0..=3900).contains(&elapsed)
            && cpu_ms >= old.cpu_ms
            && cpu_ms - old.cpu_ms <= elapsed as u64 * QUIET_CPU_MS_PER_SECOND;
        let quiet_since = if quiet { old.quiet_since.min(at) } else { at };
        let idle = quiet.then_some((at - quiet_since) / 60);
        let known_browser = category == "browser"
            && p.args.split_whitespace().any(|arg| {
                arg.trim_matches('"')
                    .strip_prefix("--user-data-dir=")
                    .is_some_and(|path| {
                        let profile = path.rsplit(['/', '\\']).next().unwrap_or_default();
                        profile.starts_with("playwright_chromiumdev_profile-")
                            || profile.starts_with("puppeteer_dev_chrome_profile-")
                    })
            });
        let local = listeners.get(&pid).is_some_and(|ls| {
            ls.iter().all(|s| {
                s.address
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|a| a.is_loopback())
            })
        });
        let identified = known_browser
            || (category == "server" && local && !agent.is_empty())
            || (category == "device" && test);
        let (kind, reason) = if !p.own || p.start == 0 || category == "service" {
            (
                "protected",
                "Shared service or system process. Use its own service manager.",
            )
        } else if workers {
            (
                "protected",
                "This server manages child processes. Stop it through its launcher.",
            )
        } else if connected {
            ("protected", "There is an active TCP connection.")
        } else if category == "device" && debugging {
            ("protected", "A simulator, test or debugger is active.")
        } else if category != "device" && !orphan {
            (
                "protected",
                "The launcher is still present or could not be verified.",
            )
        } else if !identified {
            (
                "review",
                "Could not verify an abandoned test or local agent server. Kept running.",
            )
        } else if !quiet || idle.unwrap_or(0) < 1 {
            (
                "review",
                "Waiting for another quiet sample at least one minute later.",
            )
        } else if category == "device" {
            (
                "ready",
                "The observed test exited. Shutting down this device preserves its data.",
            )
        } else {
            (
                "ready",
                "The launcher exited. No active TCP clients or significant CPU work were observed between checks.",
            )
        };
        let entry = Entry {
            id: id.clone(),
            category: category.into(),
            name: title,
            tool,
            pid: Some(pid),
            count: group.len(),
            agent: agent.clone(),
            project: project.clone(),
            session: String::new(),
            cpu,
            mb: group.iter().map(|p| p.bytes).sum::<u64>() / 1_000_000,
            idle,
            kind: kind.into(),
            reason: reason.into(),
            personal,
            device,
            port: listeners.get(&pid).and_then(|v| v.first()).map(|s| s.port),
            start: p.start,
            ..Default::default()
        };
        saved.observations.insert(
            id,
            Observation {
                start: p.start,
                at,
                quiet_since,
                cpu_ms,
                agent,
                project,
                test,
                unattended,
            },
        );
        if let Some(addrs) = listeners.get(&pid) {
            for addr in addrs {
                result.ports.push(Entry {
                    port: Some(addr.port),
                    address: addr.address.clone(),
                    ..entry.clone()
                });
            }
        }
        if category != "service" {
            result.rows.push(entry);
        }
    }
    let mut unmatched_device = false;
    for dev in &mut raw.devices {
        if dev.state == "Booted" && dev.process.is_none() {
            unmatched_device = true;
            let id = format!("device-{}", dev.device);
            dev.process = Some(id.clone());
            result.rows.push(Entry {
                id,
                name: dev.name.clone(),
                category: "device".into(),
                tool: dev.tool.clone(),
                kind: "protected".into(),
                device: Some(dev.device.clone()),
                reason: "The device is booted but its process could not be verified.".into(),
                ..Default::default()
            });
        }
    }
    if unmatched_device {
        result.warnings.push("Some booted simulators could not be matched to a process. Their protections were kept.".into());
    }
    result.devices = raw.devices;
    // Do not drop pins on a partial query. Keep them for the kernel
    // lifetime of their process, including when a tool temporarily changes its arguments.
    if raw.connections_known
        && result.warnings.is_empty()
        && saved
            .protected
            .iter()
            .any(|id| !saved.observations.contains_key(id))
    {
        let live: HashSet<_> = raw.all.iter().map(|p| identity(p, None)).collect();
        saved
            .protected
            .retain(|id| saved.observations.contains_key(id) || live.contains(id));
    }
    result.rows.sort_by_key(|r| std::cmp::Reverse(r.mb));
    result.ports.sort_by_key(|r| (r.port, r.pid));
    result
        .ports
        .dedup_by(|a, b| a.id == b.id && a.port == b.port && a.address == b.address);
    mark_conflicts(&mut result.ports);
    result
}

fn mark_conflicts(ports: &mut [Entry]) {
    // None means multiple owners. Two bindings of the same server do not conflict.
    let mut owners = HashMap::new();
    let mut projects = HashMap::new();
    for row in ports.iter() {
        let Some(port) = row.port else { continue };
        let merge = |p: &mut Option<u32>| {
            if *p != row.pid {
                *p = None
            }
        };
        owners.entry(port).and_modify(merge).or_insert(row.pid);
        if !row.project.is_empty() {
            projects
                .entry((row.project.as_str(), row.tool.as_str(), port))
                .and_modify(merge)
                .or_insert(row.pid);
        }
    }
    let flags: Vec<_> = ports
        .iter()
        .map(|row| {
            let Some(port) = row.port else { return false };
            owners.get(&port).is_some_and(|pid| *pid != row.pid)
                || (row.category == "server"
                    && !row.project.is_empty()
                    && [port.checked_sub(1), port.checked_add(1)]
                        .into_iter()
                        .flatten()
                        .any(|adjacent| {
                            projects
                                .get(&(row.project.as_str(), row.tool.as_str(), adjacent))
                                .is_some_and(|pid| *pid != row.pid)
                        }))
        })
        .collect();
    for (row, conflict) in ports.iter_mut().zip(flags) {
        row.conflict = conflict;
    }
}

pub(super) fn identity(p: &Process, device: Option<&str>) -> String {
    let key = format!(
        "{}:{}:{}:{}",
        p.pid,
        p.start,
        p.name,
        device.unwrap_or_default()
    );
    blake3::hash(key.as_bytes()).to_hex()[..32].to_string()
}
