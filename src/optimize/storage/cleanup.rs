use super::{
    Cache, Inspected, Inventory, Row, Target,
    disk::{self, Budget, plain_dir, plain_file},
    webpack,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::Read,
    path::Path,
    time::Instant,
};

pub(super) const MIN_AGE: u64 = 7;

impl Cache {
    pub(super) fn generated(self, root: &Path, relative: &Path, dir: bool) -> bool {
        match self {
            Self::Webpack => return webpack::generated(root, relative, dir),
            Self::Report => return false,
            Self::Cargo => {}
        }
        let mut names = relative.iter().filter_map(|s| s.to_str());
        let Some(unit) = names.next() else {
            return false;
        };
        let valid = |part: &str| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        };
        if !unit
            .rsplit_once('-')
            .is_some_and(|(name, hash)| valid(name) && valid(hash))
        {
            return false;
        }
        let Some(session) = names.next() else {
            return dir;
        };
        if !session.starts_with("s-") {
            return false;
        }
        let Some(file) = names.next() else {
            return dir || session.ends_with(".lock");
        };
        !dir && names.next().is_none()
            && (matches!(
                file,
                "dep-graph.bin" | "query-cache.bin" | "work-products.bin"
            ) || file.ends_with(".o")
                || file.ends_with(".obj")
                || file.ends_with(".pre-lto.bc"))
    }
}

impl Target {
    /// A live build owns this same per-profile lock. Never create a missing lock or tag.
    pub(super) fn build_lock(&self) -> Option<File> {
        if self.cache != Cache::Cargo || !plain_dir(&self.path) {
            return None;
        }
        let profile = self.path.parent()?;
        let target = profile.parent()?;
        let project = target.parent()?;
        if !matches!(
            self.path
                .strip_prefix(project)
                .ok()?
                .to_str()?
                .replace('\\', "/")
                .as_str(),
            "target/debug/incremental" | "target/release/incremental"
        ) || !plain_file(&project.join("Cargo.toml"))
            || disk::linked_checkout(project)
        {
            return None;
        }
        let lock = profile.join(".cargo-lock");
        let marker = target.join("CACHEDIR.TAG");
        if !plain_file(&lock) || !plain_file(&marker) {
            return None;
        }
        let file = File::options().read(true).write(true).open(lock).ok()?;
        file.try_lock().ok()?;
        const SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";
        let mut prefix = [0; SIGNATURE.len()];
        File::open(marker).ok()?.read_exact(&mut prefix).ok()?;
        (prefix == SIGNATURE).then_some(file)
    }

    /// Keep any profile lock until deletion finishes. A new cache at the
    /// original path is never touched. If the staged tree changed, keep it for recovery.
    fn remove(&self, item: &Inspected, budget: &Budget, js: &webpack::Activity) -> Result<u64> {
        let (leaf, _lock) = match self.cache {
            Cache::Cargo => (
                "incremental",
                Some(
                    self.build_lock()
                        .context("Cannot lock the selected build cache")?,
                ),
            ),
            Cache::Webpack => ("webpack", None),
            Cache::Report => anyhow::bail!("Protected cache"),
        };
        let parent = self
            .path
            .parent()
            .context("Missing build directory")?
            .canonicalize()?;
        let original = parent.join(leaf);
        ensure!(
            self.path.canonicalize()? == original && plain_dir(&original),
            "Build cache moved"
        );
        let unchanged = |path: &Path, budget: &mut Budget| {
            disk::measure(path, &self.path, self.cache, budget).filter(|tree| {
                tree.complete && tree.generated && tree.id == item.row.id && tree.days >= MIN_AGE
            })
        };
        let started = Instant::now();
        let mut verify = budget.verification(item.cost, 2)?;
        let before =
            unchanged(&original, &mut verify).context("Cache changed or is still in use")?;
        let quiet = || {
            self.cache != Cache::Webpack
                || (webpack::verified(&self.path) && js.recheck(budget.time_left()))
        };
        ensure!(quiet(), "A JavaScript tool may be running");
        // Include the process probe in the measured cost of a second check.
        let mut staged = budget.verification(
            disk::Cost {
                elapsed: started.elapsed(),
                ..before.cost
            },
            1,
        )?;
        let stage = tempfile::Builder::new()
            .prefix(".agentsDash-cache-")
            .tempdir_in(&parent)?
            .keep();
        ensure!(
            plain_dir(&stage) && stage.canonicalize()?.parent() == Some(parent.as_path()),
            "Invalid staging directory"
        );
        let moved = stage.join(leaf);
        if let Err(e) = fs::rename(&original, &moved) {
            let _ = fs::remove_dir(&stage);
            return Err(e.into());
        }
        if unchanged(&moved, &mut staged).is_none()
            || !quiet()
            || !plain_dir(&moved)
            || moved.canonicalize()? != moved
        {
            if plain_dir(&stage)
                && fs::symlink_metadata(&original)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                && fs::rename(&moved, &original).is_ok()
            {
                let _ = fs::remove_dir(&stage);
                anyhow::bail!("Build cache changed. Files were restored.");
            }
            anyhow::bail!("Build cache changed. Files kept in {}", stage.display());
        }
        fs::remove_dir_all(&moved)
            .with_context(|| format!("Some files remain in {}", stage.display()))?;
        fs::remove_dir(&stage)?;
        Ok(before.bytes)
    }
}

pub(super) struct Selection<'a> {
    wanted: HashSet<&'a str>,
    removed: usize,
    bytes: u64,
    failures: Vec<String>,
}

impl Selection<'_> {
    pub(super) fn wants(&self, row: &Row) -> bool {
        row.kind == "ready" && self.wanted.contains(row.id.as_str())
    }

    pub(super) fn apply(
        &mut self,
        target: &Target,
        item: &Inspected,
        budget: &Budget,
        js: &webpack::Activity,
        report: &mut Inventory,
    ) {
        match target.remove(item, budget, js) {
            Ok(bytes) => {
                self.bytes = self.bytes.saturating_add(bytes);
                self.wanted.remove(item.row.id.as_str());
                self.removed += 1;
            }
            Err(error) => {
                let detail = format!("{} · {}: {error}", target.project, target.name);
                report.warnings.push(detail.clone());
                if self.failures.len() < 3 {
                    self.failures.push(detail);
                }
            }
        }
    }

    fn summary(self) -> String {
        let mut message = format!(
            "Cleaned {} · {} MB of cache files · {} skipped",
            self.removed,
            self.bytes.div_ceil(1_000_000),
            self.wanted.len()
        );
        for failure in self.failures {
            message.push_str(". ");
            message.push_str(&failure);
        }
        message
    }
}

pub(super) fn selected(
    home: &Path,
    system: bool,
    ids: &[String],
    js: &webpack::Activity,
) -> Result<(String, Inventory)> {
    ensure!(
        !ids.is_empty()
            && ids.len() <= 256
            && ids
                .iter()
                .all(|id| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())),
        "Invalid storage selection"
    );
    let mut plan = Selection {
        wanted: ids.iter().map(String::as_str).collect(),
        removed: 0,
        bytes: 0,
        failures: Vec::new(),
    };
    let report = super::inventory(home, system, js, Some(&mut plan));
    Ok((plan.summary(), report))
}
