//! Memory and mount readings are cheap kernel calls. Only Xcode inventory
//! metadata can be reused; actions always verify a live booted device.
use super::{Device, Raw, devices, runtimes, simctl, text, xcode_selected};
use crate::optimize::{
    seconds,
    store::{Store, XCODE},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    ffi::CStr,
    fs,
    mem::{MaybeUninit, size_of},
    ptr,
};

fn sysctl<const N: usize>(name: &CStr) -> Option<[u8; N]> {
    let mut val = [0u8; N];
    let mut len = N;
    // SAFETY: both call sites supply integer kernel properties of the checked size.
    let ok = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            ptr::from_mut(&mut val).cast(),
            &mut len,
            ptr::null_mut(),
            0,
        )
    };
    (ok == 0 && len == N).then_some(val)
}

unsafe extern "C" {
    fn mach_host_self() -> libc::mach_port_t;
    static mach_task_self_: libc::mach_port_t;
    fn mach_port_deallocate(
        task: libc::mach_port_t,
        port: libc::mach_port_t,
    ) -> libc::kern_return_t;
}

pub(super) fn memory(raw: &mut Raw) {
    raw.pressure = sysctl(c"kern.memorystatus_vm_pressure_level")
        .map(i32::from_ne_bytes)
        .and_then(|value| match value {
            1 => Some("Normal".into()),
            2 => Some("Warning".into()),
            4 => Some("Critical".into()),
            _ => None,
        });
    let mut stats = MaybeUninit::<libc::vm_statistics64>::uninit();
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: HOST_VM_INFO64 writes count integers. Release our send right
    // on both success and failure before reading initialized fields.
    unsafe {
        let host = mach_host_self();
        let ok = libc::host_statistics64(
            host,
            libc::HOST_VM_INFO64,
            stats.as_mut_ptr().cast(),
            &mut count,
        );
        mach_port_deallocate(mach_task_self_, host);
        if ok == libc::KERN_SUCCESS
            && count == libc::HOST_VM_INFO64_COUNT
            && let Some(total) = sysctl(c"hw.memsize").map(u64::from_ne_bytes)
        {
            let v = stats.assume_init();
            // The kernel's free count already includes speculative pages.
            let pages = u64::from(v.free_count) + u64::from(v.inactive_count);
            raw.total = Some(total / 1_000_000);
            raw.available = Some((pages * libc::vm_page_size as u64).min(total) / 1_000_000);
            return;
        }
    }
    raw.warnings
        .push("Physical memory statistics unavailable.".into());
}

fn volumes() -> Option<HashSet<String>> {
    // SAFETY: MNT_NOWAIT uses the cached mount table without querying volumes.
    unsafe {
        let n = libc::getfsstat(ptr::null_mut(), 0, libc::MNT_NOWAIT);
        if !(1..65536).contains(&n) {
            return None;
        }
        let cap = n as usize + 4;
        let mut list = Vec::<libc::statfs>::with_capacity(cap);
        let wrote = libc::getfsstat(
            list.as_mut_ptr(),
            (cap * size_of::<libc::statfs>()) as i32,
            libc::MNT_NOWAIT,
        );
        if wrote <= 0 || wrote as usize >= cap {
            return None;
        }
        list.set_len(wrote as usize);
        Some(
            list.iter()
                .map(|v| text(&v.f_mntonname))
                .filter(|v| v.contains("CoreSimulator"))
                .collect(),
        )
    }
}

const XCODES: [&str; 2] = ["/Applications/Xcode.app", "/Applications/Xcode-beta.app"];
pub(super) const COMMAND_LINE_TOOLS: &str = "/Library/Developer/CommandLineTools";

// Never probe a path from DEVELOPER_DIR or follow a user-configured selection.
// xcode-select changes the system link. Include the standard installations so
// replacement or initial installation also invalidates a failed query.
fn developer_key() -> String {
    use std::os::unix::fs::MetadataExt;
    let mut key = blake3::Hasher::new();
    if let Some(dir) = std::env::var_os("DEVELOPER_DIR") {
        key.update(dir.as_encoded_bytes());
    }
    if let Ok(dir) = fs::read_link("/var/db/xcode_select_link") {
        key.update(&[0]);
        key.update(dir.as_os_str().as_encoded_bytes());
    }
    for path in XCODES.into_iter().chain([COMMAND_LINE_TOOLS]) {
        if let Ok(meta) = fs::symlink_metadata(path) {
            key.update(path.as_bytes());
            key.update(&meta.ino().to_le_bytes());
            key.update(&meta.mtime().to_le_bytes());
        }
    }
    key.finalize().to_hex().to_string()
}

const RETRY_SECONDS: i64 = 20;

#[derive(Default, Serialize, Deserialize)]
struct Catalog {
    device_time: i64,
    runtime_time: i64,
    developer: String,
    devices: Vec<Device>,
    runtimes: Vec<Value>,
    mounts: Option<HashSet<String>>,
    device_failure: Option<Vec<(u32, u64)>>,
    runtime_failed: bool,
}

fn simulators_running(raw: &Raw) -> Vec<(u32, u64)> {
    let mut active: Vec<_> = raw
        .all
        .iter()
        .filter(|p| p.name == "launchd_sim")
        .map(|p| (p.pid, p.start))
        .collect();
    active.sort_unstable();
    active
}

fn current(now: i64, last: i64, ttl: i64) -> bool {
    last > 0 && (0..ttl).contains(&now.saturating_sub(last))
}

impl Catalog {
    fn devices_current(&self, raw: &Raw, now: i64) -> bool {
        if let Some(previous) = &self.device_failure {
            return current(now, self.device_time, RETRY_SECONDS)
                && *previous == simulators_running(raw);
        }
        if !current(now, self.device_time, 60) {
            return false;
        }
        let live: Vec<_> = raw.all.iter().filter(|p| p.name == "launchd_sim").collect();
        let booted: Vec<_> = self
            .devices
            .iter()
            .filter(|d| d.state == "Booted")
            .collect();
        live.len() == booted.len()
            && booted
                .iter()
                .all(|d| live.iter().any(|p| p.args.contains(&d.device)))
            && self
                .devices
                .iter()
                .all(|d| matches!(d.state.as_str(), "Booted" | "Shutdown"))
    }

    fn refresh(
        &self,
        raw: &Raw,
        now: i64,
        developer: &str,
        mounts: &Option<HashSet<String>>,
        force: bool,
    ) -> (bool, bool) {
        let changed = force || self.developer != developer;
        let ttl = if self.runtime_failed {
            RETRY_SECONDS
        } else {
            300
        };
        (
            changed || !self.devices_current(raw, now),
            changed || self.mounts != *mounts || !current(now, self.runtime_time, ttl),
        )
    }

    fn publish(self, raw: &mut Raw) {
        if self.device_failure.is_some() {
            raw.warnings
                .push("iOS devices unavailable. Check the selected Xcode installation.".into());
        } else {
            raw.devices = self.devices;
        }
        if self.runtime_failed {
            raw.warnings
                .push("Could not verify iOS runtime images.".into());
        } else {
            raw.runtimes = self.runtimes;
        }
    }
}

pub(super) fn simulators(store: &Store, force: bool, raw: &mut Raw) {
    let now = seconds();
    let developer = developer_key();
    let mut cache: Catalog = store.read(XCODE).ok().flatten().unwrap_or_default();
    let mounts = volumes();
    let (need_devices, need_runtime) = cache.refresh(raw, now, &developer, &mounts, force);
    if need_devices || need_runtime {
        cache.developer = developer;
        // Without Xcode there is nothing to list and nothing to warn about. An installed one that is
        // not selected still fails below, so that the user learns of it.
        let installed = XCODES.iter().any(|path| fs::symlink_metadata(path).is_ok());
        let absent = !installed && !xcode_selected();
        let list = |args: &[&str], none| if absent { Ok(none) } else { simctl(args) };
        // Both commands start the same CoreSimulator tool. Overlapping them
        // raises peak memory and CPU on a cold scan or explicit refresh.
        if need_devices {
            let result = list(&["list", "devices", "--json"], json!({"devices":{}}))
                .and_then(|v| devices(&v));
            cache.device_failure = result.is_err().then(|| simulators_running(raw));
            cache.devices = result.unwrap_or_default();
            cache.device_time = seconds();
        }
        if need_runtime {
            let result = list(&["runtime", "list", "-j"], json!({}))
                .and_then(|v| runtimes(&v, mounts.as_ref()));
            cache.runtime_failed = result.is_err();
            cache.runtimes = result.unwrap_or_default();
            cache.mounts = mounts;
            cache.runtime_time = seconds();
        }
        if store.write(XCODE, &cache).is_err() {
            raw.warnings
                .push("Xcode inventory could not be cached.".into());
        }
    }
    cache.publish(raw);
}
