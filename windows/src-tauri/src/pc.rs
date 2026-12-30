//! Samples "This PC" every five seconds (matching Mac's 5s cadence, 720 samples = 1 hour)
//! without external drivers or administrator privileges.
use crate::host::HostHandle;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const INTERVAL: Duration = Duration::from_secs(5);

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn start_sampler(host: HostHandle) {
    thread::spawn(move || {
        #[cfg(windows)]
        win::run(host);
        #[cfg(not(windows))]
        let _ = host;
    });
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::{
        ffi::{OsStr, OsString},
        mem::{size_of, zeroed},
        os::windows::ffi::{OsStrExt, OsStringExt},
        ptr,
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_SUCCESS, FILETIME, INVALID_HANDLE_VALUE},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Performance::{
                PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER,
                PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
                PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhGetFormattedCounterValue,
                PdhOpenQueryW,
            },
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            SystemInformation::{GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO},
            Threading::{
                GetProcessTimes, GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
    };

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn ft_to_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
    }

    fn agent_of(name: &str) -> Option<&'static str> {
        let lower = name.to_ascii_lowercase();
        let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
        match stem {
            "codex" | "codex helper" => Some("Codex"),
            "claude" | "claude helper" => Some("Claude Code"),
            "agy" | "antigravity" | "antigravity helper" => Some("agy"),
            _ => None,
        }
    }

    struct PdhCounters {
        query: PDH_HQUERY,
        disk_read: PDH_HCOUNTER,
        disk_write: PDH_HCOUNTER,
        net_recv: PDH_HCOUNTER,
        net_sent: PDH_HCOUNTER,
        gpu_util: PDH_HCOUNTER,
        gpu_dedicated: PDH_HCOUNTER,
        gpu_shared: PDH_HCOUNTER,
    }

    #[derive(Default)]
    struct Rates {
        disk: Option<(f64, f64)>,
        download: f64,
        upload: f64,
        gpu: Option<f64>,
        gpu_memory: Option<f64>,
    }

    impl PdhCounters {
        fn open() -> Option<Self> {
            let mut query: PDH_HQUERY = ptr::null_mut();
            if unsafe { PdhOpenQueryW(ptr::null(), 0, &mut query) } != ERROR_SUCCESS {
                return None;
            }
            let add = |path: &str| -> PDH_HCOUNTER {
                let mut handle: PDH_HCOUNTER = ptr::null_mut();
                let w = wide(path);
                let res = unsafe { PdhAddEnglishCounterW(query, w.as_ptr(), 0, &mut handle) };
                if res == ERROR_SUCCESS {
                    handle
                } else {
                    ptr::null_mut()
                }
            };
            let counters = Self {
                query,
                disk_read: add("\\PhysicalDisk(_Total)\\Disk Read Bytes/sec"),
                disk_write: add("\\PhysicalDisk(_Total)\\Disk Write Bytes/sec"),
                net_recv: add("\\Network Interface(*)\\Bytes Received/sec"),
                net_sent: add("\\Network Interface(*)\\Bytes Sent/sec"),
                gpu_util: add("\\GPU Engine(*)\\Utilization Percentage"),
                gpu_dedicated: add("\\GPU Adapter Memory(*)\\Dedicated Usage"),
                gpu_shared: add("\\GPU Adapter Memory(*)\\Shared Usage"),
            };
            unsafe { PdhCollectQueryData(query) };
            Some(counters)
        }

        fn scalar(counter: PDH_HCOUNTER) -> Option<f64> {
            if counter.is_null() {
                return None;
            }
            let mut val: PDH_FMT_COUNTERVALUE = unsafe { zeroed() };
            let status = unsafe {
                PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, ptr::null_mut(), &mut val)
            };
            if status == ERROR_SUCCESS {
                let v = unsafe { val.Anonymous.doubleValue };
                if v.is_finite() && v >= 0.0 {
                    return Some(v);
                }
            }
            None
        }

        /// The instances of a counter with their values. None when the counter does not exist here.
        fn instances(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
            if counter.is_null() {
                return None;
            }
            let mut buf_size = 0u32;
            let mut item_count = 0u32;
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    ptr::null_mut(),
                )
            };
            if status != PDH_MORE_DATA || buf_size == 0 {
                return None;
            }
            // The names follow the items in the same buffer.
            let mut buf = vec![0u8; buf_size as usize];
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    buf.as_mut_ptr().cast(),
                )
            };
            if status != ERROR_SUCCESS {
                return None;
            }
            let items = buf.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let mut found = Vec::with_capacity(item_count as usize);
            for i in 0..item_count as usize {
                let item = unsafe { ptr::read_unaligned(items.add(i)) };
                if item.FmtValue.CStatus == ERROR_SUCCESS {
                    let v = unsafe { item.FmtValue.Anonymous.doubleValue };
                    if v.is_finite() && v >= 0.0 {
                        found.push((unsafe { text(item.szName) }, v));
                    }
                }
            }
            Some(found)
        }

        fn sum(counter: PDH_HCOUNTER) -> Option<f64> {
            Some(
                Self::instances(counter)?
                    .iter()
                    .map(|(_, value)| value)
                    .sum(),
            )
        }

        fn collect(&self) -> Rates {
            if unsafe { PdhCollectQueryData(self.query) } != ERROR_SUCCESS {
                return Rates::default();
            }
            Rates {
                disk: Self::scalar(self.disk_read).zip(Self::scalar(self.disk_write)),
                download: Self::sum(self.net_recv).unwrap_or(0.0),
                upload: Self::sum(self.net_sent).unwrap_or(0.0),
                gpu: Self::instances(self.gpu_util).map(|parts| busiest_engine(&parts)),
                gpu_memory: Self::sum(self.gpu_dedicated)
                    .zip(Self::sum(self.gpu_shared))
                    .map(|(dedicated, shared)| dedicated + shared),
            }
        }
    }

    /// # Safety
    /// `name` must be null or point to text that ends with a zero.
    unsafe fn text(name: *const u16) -> String {
        if name.is_null() {
            return String::new();
        }
        let len = (0..).take_while(|&i| unsafe { *name.add(i) } != 0).count();
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name, len) })
    }

    /// The load of a GPU is that of its busiest engine, as in Task Manager. Each process has its own
    /// part of an engine, such as `pid_4_luid_0x0_0x1_phys_0_eng_0_engtype_3D`.
    fn busiest_engine(parts: &[(String, f64)]) -> f64 {
        let mut engines: HashMap<&str, f64> = HashMap::new();
        for (name, value) in parts {
            let engine = name.find("luid_").map_or(name.as_str(), |at| &name[at..]);
            *engines.entry(engine).or_default() += value;
        }
        (engines.into_values().fold(0.0, f64::max) / 100.0).min(1.0)
    }

    impl Drop for PdhCounters {
        fn drop(&mut self) {
            unsafe { PdhCloseQuery(self.query) };
        }
    }

    fn system_times() -> Option<(u64, u64, u64)> {
        let mut idle: FILETIME = unsafe { zeroed() };
        let mut kernel: FILETIME = unsafe { zeroed() };
        let mut user: FILETIME = unsafe { zeroed() };
        if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0 {
            Some((ft_to_u64(idle), ft_to_u64(kernel), ft_to_u64(user)))
        } else {
            None
        }
    }

    #[derive(Default)]
    struct Memory {
        capacity: u64,
        used: u64,
        swap: u64,
        pressure: i32,
    }

    fn memory_status() -> Memory {
        let mut mem: MEMORYSTATUSEX = unsafe { zeroed() };
        mem.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut mem) } == 0 {
            return Memory {
                pressure: 1,
                ..Memory::default()
            };
        }
        let used = mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys);
        let commit = mem.ullTotalPageFile.saturating_sub(mem.ullAvailPageFile);
        let swap = commit.saturating_sub(used);
        let pressure = if mem.dwMemoryLoad >= 92 {
            4
        } else if mem.dwMemoryLoad >= 80 {
            2
        } else {
            1
        };
        Memory {
            capacity: mem.ullTotalPhys,
            used,
            swap,
            pressure,
        }
    }

    fn cpu_count() -> f64 {
        let mut info: SYSTEM_INFO = unsafe { zeroed() };
        unsafe { GetSystemInfo(&mut info) };
        (info.dwNumberOfProcessors.max(1)) as f64
    }

    fn sample_agents(
        prev_cpu: &mut HashMap<u32, u64>,
        elapsed_100ns: f64,
        cores: f64,
    ) -> HashMap<&'static str, (f64, f64)> {
        let mut result: HashMap<&'static str, (f64, f64)> = HashMap::new();
        let mut next_cpu = HashMap::new();
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == INVALID_HANDLE_VALUE {
            return result;
        }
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
                if let Some(app) = agent_of(&name) {
                    let pid = entry.th32ProcessID;
                    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
                    if !handle.is_null() {
                        let mut create: FILETIME = unsafe { zeroed() };
                        let mut exit: FILETIME = unsafe { zeroed() };
                        let mut kernel: FILETIME = unsafe { zeroed() };
                        let mut user: FILETIME = unsafe { zeroed() };
                        let mut cpu_share = 0.0;
                        if unsafe {
                            GetProcessTimes(handle, &mut create, &mut exit, &mut kernel, &mut user)
                        } != 0
                        {
                            let total = ft_to_u64(kernel) + ft_to_u64(user);
                            if let Some(prev) = prev_cpu.get(&pid) {
                                let delta = total.saturating_sub(*prev) as f64;
                                if elapsed_100ns > 0.0 {
                                    cpu_share = (delta / (elapsed_100ns * cores)).clamp(0.0, 1.0);
                                }
                            }
                            next_cpu.insert(pid, total);
                        }
                        let mut pmc: PROCESS_MEMORY_COUNTERS = unsafe { zeroed() };
                        let mut mem_bytes = 0.0;
                        if unsafe {
                            K32GetProcessMemoryInfo(
                                handle,
                                &mut pmc,
                                size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                            )
                        } != 0
                        {
                            mem_bytes = pmc.WorkingSetSize as f64;
                        }
                        unsafe { CloseHandle(handle) };
                        let entry = result.entry(app).or_insert((0.0, 0.0));
                        entry.0 += cpu_share;
                        entry.1 += mem_bytes;
                    }
                }
                if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                    break;
                }
            }
        }
        unsafe { CloseHandle(snap) };
        *prev_cpu = next_cpu;
        result
    }

    pub fn run(host: HostHandle) {
        let pdh = PdhCounters::open();
        let cores = cpu_count();
        let mut prev_sys = system_times();
        let mut prev_agents: HashMap<u32, u64> = HashMap::new();
        let mut prev_tick = Instant::now();
        // Warm up agent map before first interval.
        let _ = sample_agents(&mut prev_agents, 0.0, cores);

        loop {
            thread::sleep(INTERVAL);
            let now_tick = Instant::now();
            let elapsed_100ns = now_tick.duration_since(prev_tick).as_secs_f64() * 1e7;
            prev_tick = now_tick;

            let cur_sys = system_times();
            let cpu = match (prev_sys, cur_sys) {
                (Some((pi, pk, pu)), Some((ci, ck, cu))) => {
                    let idle = ci.saturating_sub(pi) as f64;
                    let total = (ck.saturating_sub(pk) + cu.saturating_sub(pu)) as f64;
                    if total > 0.0 {
                        ((total - idle) / total).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                }
                _ => 0.0,
            };
            prev_sys = cur_sys;

            let memory = memory_status();
            let agents_map = sample_agents(&mut prev_agents, elapsed_100ns, cores);
            let mut agents_json = serde_json::Map::new();
            for (app, (c, m)) in agents_map {
                agents_json.insert(app.into(), json!({ "cpu": c, "memory": m }));
            }

            let rates = pdh.as_ref().map(PdhCounters::collect).unwrap_or_default();
            let disk = rates
                .disk
                .map(|(read, write)| json!({ "read": read, "write": write }));

            let reading: Value = json!({
                "time": now_ms(),
                "cpu": cpu,
                "agents": Value::Object(agents_json),
                "gpu": rates.gpu,
                "gpuMemory": rates.gpu_memory,
                "capacity": memory.capacity,
                "memory": memory.used,
                "swap": memory.swap,
                "pressure": memory.pressure,
                "download": rates.download,
                "upload": rates.upload,
                "disk": disk,
            });
            host.fire("reading", reading);
        }
    }
}
