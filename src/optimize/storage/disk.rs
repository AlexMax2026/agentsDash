//! Inspect only known, plain local trees. Never follow directory aliases or mounted subtrees.
use crate::infra::platform;
use std::{
    env,
    fs::{self, Metadata},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use super::Cache;

pub(super) fn home() -> Option<PathBuf> {
    let path =
        PathBuf::from(env::var_os("AGENTSDASH_HOME").or_else(|| env::var_os(platform::HOME))?);
    #[cfg(target_os = "macos")]
    let path = if path.starts_with("/var") || path.starts_with("/tmp") {
        Path::new("/private").join(path.strip_prefix("/").ok()?)
    } else {
        path
    };
    plain_dir(&path).then_some(path)
}

#[cfg(target_os = "macos")]
pub(crate) fn capacity(path: &Path) -> Option<(u64, u64)> {
    use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};
    let p = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut info = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: statfs writes the complete structure on success, while p stays live.
    if unsafe { libc::statfs(p.as_ptr(), info.as_mut_ptr()) } != 0 {
        return None;
    }
    let info = unsafe { info.assume_init() };
    let mb = |blocks: u64| blocks.saturating_mul(u64::from(info.f_bsize)) / 1_000_000;
    Some((mb(info.f_bavail), mb(info.f_blocks)))
}

#[cfg(windows)]
pub(crate) fn capacity(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let p: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut size) = (0u64, 0u64);
    // SAFETY: p is NUL terminated. The first two out parameters are writable and the last is optional.
    let ok = unsafe { GetDiskFreeSpaceExW(p.as_ptr(), &mut free, &mut size, std::ptr::null_mut()) };
    (ok != 0).then_some((free / 1_000_000, size / 1_000_000))
}

pub(super) fn cloud(name: &str) -> bool {
    name.get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("onedrive"))
        || [
            "cloudstorage",
            "mobile documents",
            "icloud drive",
            "dropbox",
            "google drive",
        ]
        .iter()
        .any(|marker| name.eq_ignore_ascii_case(marker))
}

pub(super) fn plain_dir(path: &Path) -> bool {
    if !path.is_absolute()
        || path.components().any(|part| match part {
            Component::ParentDir => true,
            Component::Normal(s) => s.to_str().is_none_or(cloud),
            #[cfg(windows)]
            Component::Prefix(p) => !matches!(
                p.kind(),
                std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
            ),
            _ => false,
        })
    {
        return false;
    }
    let mut cursor = PathBuf::new();
    for part in path.components() {
        cursor.push(part);
        if matches!(part, Component::Normal(_))
            && !fs::symlink_metadata(&cursor).is_ok_and(|m| m.is_dir() && !platform::linked(&m))
        {
            return false;
        }
    }
    true
}

pub(super) fn plain_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !platform::linked(&m))
}

// A .git file points outside a worktree. Treat ambiguous markers as protected too.
pub(super) fn linked_checkout(project: &Path) -> bool {
    match fs::symlink_metadata(project.join(".git")) {
        Ok(meta) => !meta.is_dir() || platform::linked(&meta),
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

pub(super) struct Budget {
    until: Instant,
    remaining: usize,
}

impl Budget {
    pub(super) fn new() -> Self {
        Self {
            until: Instant::now() + Duration::from_secs(6),
            remaining: 300_000,
        }
    }

    pub(super) fn available(&self) -> bool {
        self.remaining > 0 && Instant::now() < self.until
    }

    pub(super) fn time_left(&self) -> Duration {
        self.until.saturating_duration_since(Instant::now())
    }

    // Verification gets one tree's worth of entries for each pass. Both passes
    // share the inventory deadline. Never stage a tree without a reserve for rollback.
    pub(super) fn verification(&self, cost: Cost, passes: u32) -> anyhow::Result<Self> {
        let reserve = (cost.elapsed * 2).max(Duration::from_millis(100));
        anyhow::ensure!(
            self.time_left() >= reserve * passes,
            "Too little time left to verify the cache. Try selecting fewer items."
        );
        Ok(Self {
            until: self.until,
            remaining: cost.entries,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Cost {
    pub entries: usize,
    pub elapsed: Duration,
}

pub(super) struct Tree {
    pub cost: Cost,
    pub id: String,
    pub bytes: u64,
    pub days: u64,
    pub complete: bool,
    pub generated: bool,
}

struct Reading {
    fingerprint: Option<blake3::Hasher>,
    bytes: u64,
    newest: SystemTime,
    complete: bool,
    generated: bool,
    #[cfg(unix)]
    volume: u64,
}

impl Reading {
    fn tally(&mut self, info: &Metadata) -> Option<SystemTime> {
        let Some(time) = info.modified().ok() else {
            self.complete = false;
            return None;
        };
        self.newest = self.newest.max(time);
        if info.is_file() {
            self.bytes = self.bytes.saturating_add(info.len());
        }
        Some(time)
    }

    fn add(&mut self, name: &Path, info: &Metadata) {
        let Some(time) = self.tally(info) else { return };
        let Some(fingerprint) = &mut self.fingerprint else {
            return;
        };
        fingerprint
            .update(name.as_os_str().as_encoded_bytes())
            .update(&[0]);
        fingerprint.update(&info.len().to_le_bytes());
        fingerprint.update(
            &time
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .to_le_bytes(),
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            fingerprint.update(&info.ino().to_le_bytes());
            fingerprint.update(&info.dev().to_le_bytes());
            if info.is_file() && info.nlink() != 1 {
                self.generated = false;
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            fingerprint.update(&info.creation_time().to_le_bytes());
        }
    }
    fn visit(&mut self, base: &Path, dir: &Path, cache: Cache, depth: usize, budget: &mut Budget) {
        if depth > 36 || budget.time_left().is_zero() {
            self.complete = false;
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            self.complete = false;
            return;
        };
        let mut ordered = Vec::new();
        for (index, entry) in entries.enumerate() {
            if !budget.available() || index >= 32_768 {
                self.complete = false;
                break;
            }
            budget.remaining -= 1;
            let Ok(entry) = entry else {
                self.complete = false;
                continue;
            };
            let name = entry.file_name();
            if name == ".git" || name.to_str().is_none_or(cloud) {
                self.complete = false;
                continue;
            }
            // Reports only need size and newest modification. Stream those entries
            // immediately. Only a cleanup identity requires deterministic ordering.
            if cache == Cache::Report {
                // DirEntry::metadata uses the fields returned by Windows enumeration.
                if let Some(info) = self.valid(entry.metadata()) {
                    self.tally(&info);
                    if info.is_dir() {
                        self.visit(base, &entry.path(), cache, depth + 1, budget);
                    }
                }
            } else {
                ordered.push(name);
            }
        }
        if cache == Cache::Report || budget.time_left().is_zero() {
            return;
        }
        ordered.sort_unstable();
        for name in ordered {
            if budget.time_left().is_zero() {
                self.complete = false;
                break;
            }
            // Recheck by path after sorting all cleanup candidates. A stale
            // Windows directory entry must never authorize removal.
            let path = dir.join(name);
            let Some(info) = self.valid(fs::symlink_metadata(&path)) else {
                continue;
            };
            let relative = path
                .strip_prefix(base)
                .expect("entry belongs to this directory");
            self.add(relative, &info);
            if self.generated && !cache.generated(base, relative, info.is_dir()) {
                self.generated = false;
            }
            if info.is_dir() {
                self.visit(base, &path, cache, depth + 1, budget)
            }
        }
    }

    fn valid(&mut self, metadata: std::io::Result<Metadata>) -> Option<Metadata> {
        let Ok(info) = metadata else {
            self.complete = false;
            return None;
        };
        if platform::linked(&info) {
            self.generated = false;
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if info.dev() != self.volume {
                self.complete = false;
                return None;
            }
        }
        if !info.is_dir() && !info.is_file() {
            self.complete = false;
            return None;
        }
        Some(info)
    }
}

pub(super) fn measure(
    path: &Path,
    identity: &Path,
    cache: Cache,
    budget: &mut Budget,
) -> Option<Tree> {
    let start = Instant::now();
    let entries = budget.remaining;
    if !budget.available() || !plain_dir(path) {
        return None;
    }
    let info = fs::symlink_metadata(path).ok()?;
    let mut reading = Reading {
        fingerprint: (cache != Cache::Report).then(blake3::Hasher::new),
        bytes: 0,
        newest: SystemTime::UNIX_EPOCH,
        complete: true,
        generated: cache != Cache::Report,
        #[cfg(unix)]
        volume: std::os::unix::fs::MetadataExt::dev(&info),
    };
    reading.add(identity, &info);
    reading.visit(path, path, cache, 0, budget);
    Some(Tree {
        cost: Cost {
            entries: entries - budget.remaining,
            elapsed: start.elapsed(),
        },
        id: reading
            .fingerprint
            .map(|h| h.finalize())
            .unwrap_or_else(|| blake3::hash(identity.as_os_str().as_encoded_bytes()))
            .to_hex()
            .to_string(),
        bytes: reading.bytes,
        days: reading.newest.elapsed().unwrap_or_default().as_secs() / 86_400,
        complete: reading.complete && !budget.time_left().is_zero(),
        generated: reading.generated,
    })
}
