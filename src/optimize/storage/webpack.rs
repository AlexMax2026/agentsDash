//! Next.js does not guarantee an exclusive build lock for every version.
//! Require both a quiet JavaScript runtime and an unambiguous Webpack pack layout.
use super::disk::{linked_checkout, plain_dir, plain_file};
use flate2::read::GzDecoder;
use std::{
    cell::Cell,
    fs::{self, File},
    io::{BufReader, ErrorKind, Read},
    path::Path,
    time::Duration,
};

pub(super) struct Activity {
    sample: fn(Duration) -> bool,
    idle: Cell<Option<bool>>,
}

impl Activity {
    pub(super) fn new(sample: fn(Duration) -> bool) -> Self {
        Self {
            sample,
            idle: Cell::new(None),
        }
    }

    pub(super) fn local(system: bool) -> Self {
        // An isolated home is not allowed to inspect host processes.
        Self::new(if system { idle } else { |_| false })
    }

    pub(super) fn idle(&self, remaining: Duration) -> bool {
        self.idle.get().unwrap_or_else(|| self.recheck(remaining))
    }

    pub(super) fn recheck(&self, remaining: Duration) -> bool {
        let idle = !remaining.is_zero() && (self.sample)(remaining);
        self.idle.set(Some(idle));
        idle
    }
}

#[cfg(target_os = "macos")]
fn idle(remaining: Duration) -> bool {
    let mut cmd = std::process::Command::new("/bin/ps");
    cmd.args(["-ax", "-o", "ucomm="]).env("LC_ALL", "C");
    let timeout = remaining.min(Duration::from_secs(2));
    let Ok(Some(output)) = crate::infra::program::run(cmd, "", timeout) else {
        return false;
    };
    output.ok && idle_snapshot(output.text.lines())
}

#[cfg(windows)]
fn idle(_: Duration) -> bool {
    super::super::os::process_names()
        .is_ok_and(|names| idle_snapshot(names.iter().map(String::as_str)))
}

// A process name alone cannot reliably be attributed to one checkout.
fn idle_snapshot<'a>(names: impl Iterator<Item = &'a str>) -> bool {
    let mut count = 0;
    for line in names {
        let name = line.trim().to_ascii_lowercase();
        let name = name.trim_end_matches(".exe");
        if matches!(
            name,
            "node" | "nodejs" | "bun" | "deno" | "next" | "webpack"
        ) || name.starts_with("next-server")
        {
            return false;
        }
        count += 1;
    }
    count > 1
}

fn missing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|e| e.kind() == ErrorKind::NotFound)
}

pub(super) fn verified(path: &Path) -> bool {
    let Some(project) = path.ancestors().nth(3) else {
        return false;
    };
    if path != project.join(".next/cache/webpack")
        || !plain_dir(&project.join(".next/cache"))
        || linked_checkout(project)
    {
        return false;
    }
    let next = project.join(".next");
    let dev = next.join("dev");
    if !missing(&next.join("lock"))
        || !(missing(&dev) || (plain_dir(&dev) && missing(&dev.join("lock"))))
    {
        return false;
    }
    let package = project.join("package.json");
    if !plain_file(&package) {
        return false;
    }
    let Ok(file) = File::open(package) else {
        return false;
    };
    let package: Result<serde_json::Value, _> =
        serde_json::from_reader(BufReader::new(file.take(512 * 1024)));
    package.is_ok_and(|p| {
        ["dependencies", "devDependencies"]
            .iter()
            .any(|key| p[key]["next"].as_str().is_some_and(|v| !v.is_empty()))
    })
}

pub(super) fn generated(root: &Path, relative: &Path, dir: bool) -> bool {
    let mut parts = relative.iter().filter_map(|s| s.to_str());
    let Some(
        "client-development"
        | "client-production"
        | "server-development"
        | "server-production"
        | "edge-server-development"
        | "edge-server-production",
    ) = parts.next()
    else {
        return false;
    };
    let path = root.join(relative);
    if dir {
        return parts.next().is_none()
            && (plain_file(&path.join("index.pack")) || plain_file(&path.join("index.pack.gz")));
    }
    let Some(name) = parts.next() else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    let name = name.strip_suffix(".old").unwrap_or(name);
    let compressed = name.ends_with(".gz");
    let Some(stem) = name
        .strip_suffix(".gz")
        .unwrap_or(name)
        .strip_suffix(".pack")
    else {
        return false;
    };
    if stem != "index" && (stem.is_empty() || !stem.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    let Ok(file) = File::open(path) else {
        return false;
    };
    // Read only the version field of Webpack's serialized pack, including gzip archives.
    let mut prefix = [0u8; 4];
    let mut input = file.take(64 * 1024);
    let read = if compressed {
        GzDecoder::new(input).read_exact(&mut prefix)
    } else {
        input.read_exact(&mut prefix)
    };
    read.is_ok() && prefix == *b"wpc\x01"
}
