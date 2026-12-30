use super::{
    Cache, Finding, Inventory, Target,
    disk::{Budget, cloud, linked_checkout, plain_dir, plain_file},
};
use crate::activity::adapters::APPS;
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

const NEXT_REVIEW: &str =
    "Check the development server and build status before clearing this cache.";

impl Target {
    pub(super) fn refresh_after_action(&mut self) {
        // Once Webpack has gone, other Next.js caches are still reportable.
        if self.cache == Cache::Webpack && !plain_dir(&self.path) {
            self.path.pop();
            self.cache = Cache::Report;
            self.name = "Next.js cache";
            self.kind = "review";
            self.reason = NEXT_REVIEW;
        }
    }
}

impl Inventory {
    pub(super) fn indexing(&mut self, target: &Target) {
        self.finding(
            "Search indexing",
            if cfg!(windows) { "Windows Search" } else { "Spotlight" },
            &target.path,
            &target.project,
            "Check whether this folder is indexed. Consider excluding generated files with frequent updates. Index settings were not read.",
        );
    }

    fn finding(
        &mut self,
        title: &'static str,
        name: &'static str,
        dir: &Path,
        project: &str,
        advice: &'static str,
    ) {
        let path = dir.display().to_string();
        self.findings.push(Finding {
            id: blake3::hash(format!("{title}/{path}").as_bytes())
                .to_hex()
                .to_string(),
            title,
            name,
            project: project.into(),
            path,
            advice,
        });
    }
}

// Stop at the repository boundary. Neither the user's home nor cloud providers are enumerated.
pub(super) fn projects(
    home: &Path,
    system: bool,
    report: &mut Inventory,
    budget: &Budget,
) -> Vec<Target> {
    discover(home, system, report, budget, 1024)
}

pub(super) fn discover(
    home: &Path,
    system: bool,
    report: &mut Inventory,
    budget: &Budget,
    limit: usize,
) -> Vec<Target> {
    let worktrees = home.join(".codex/worktrees");
    let mut roots = vec![home.join("Code"), worktrees.clone()];
    if system && cfg!(windows) {
        roots.push(PathBuf::from("D:/Code"))
    }
    let mut pending: VecDeque<_> = roots.into_iter().map(|path| (path, 0)).collect();
    let mut targets = Vec::new();
    let mut seen = HashSet::new();
    let mut left = limit;
    let mut limited = false;
    while let Some((dir, depth)) = pending.pop_front() {
        if !budget.available() {
            break;
        }
        if !plain_dir(&dir) {
            continue;
        }
        let Ok(root) = dir.canonicalize() else {
            continue;
        };
        if !seen.insert(root) {
            continue;
        }
        let git = dir.join(".git");
        let in_worktrees = dir.starts_with(&worktrees);
        let linked = linked_checkout(&dir);
        if linked
            || plain_dir(&git)
            || [
                "Cargo.toml",
                "package.json",
                "pyproject.toml",
                "go.mod",
                "pom.xml",
                "CMakeLists.txt",
                "build.gradle",
            ]
            .iter()
            .any(|name| plain_file(&dir.join(name)))
        {
            project(&dir, linked || in_worktrees, &mut targets, report);
            continue;
        }
        if depth == 3 || (in_worktrees && depth == 2) {
            continue;
        }
        // Exhaustion stops discovery, not inspection of projects already queued.
        if left == 0 {
            limited = true;
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            if !budget.available() {
                break;
            }
            if left == 0 {
                limited = true;
                break;
            }
            left -= 1;
            let Ok(entry) = entry else { continue };
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if name.starts_with('.')
                || name
                    .get(..9)
                    .is_some_and(|s| s.eq_ignore_ascii_case("onedrive-"))
                || matches!(
                    name,
                    "target"
                        | "node_modules"
                        | "build"
                        | "dist"
                        | "cache"
                        | "vendor"
                        | "out"
                        | "bin"
                        | "obj"
                        | "DerivedData"
                        | "__pycache__"
                )
            {
                continue;
            }
            if cloud(name) {
                report.finding(
                    "Cloud sync",
                    "Sync folder name",
                    &entry.path(),
                    name,
                    "Check the sync scope before placing generated files here. This folder was skipped.",
                );
                continue;
            }
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                pending.push_back((entry.path(), depth + 1))
            }
        }
    }
    if limited {
        report.warnings.push(format!(
            "Only the first {limit} project entries were checked."
        ));
    }
    targets
}

fn project(dir: &Path, linked: bool, targets: &mut Vec<Target>, report: &mut Inventory) {
    let project = dir.file_name().unwrap_or_default().to_string_lossy();
    // Every non-empty project owns a distinct range of targets in this request.
    let group = targets.len();
    if linked {
        report.finding(
            "Git worktree",
            "Linked checkout",
            dir,
            &project,
            "Check local changes and unpushed work before removing this checkout. Its files are protected.",
        );
    }
    let mut add = |leaf: &str, category, name, kind, reason, cache| {
        let path = dir.join(leaf);
        if !plain_dir(&path) {
            return;
        }
        targets.push(Target {
            project: project.to_string(),
            index_group: matches!(category, "builds" | "packages").then_some(group),
            path,
            category: if linked { "work" } else { category },
            name,
            kind: if linked { "protected" } else { kind },
            reason: if linked {
                "A linked checkout or submodule may have local changes."
            } else {
                reason
            },
            cache: if linked { Cache::Report } else { cache },
        });
    };
    if plain_file(&dir.join("Cargo.toml")) {
        for (leaf, name) in [
            ("target/debug/incremental", "Rust debug cache"),
            ("target/release/incremental", "Rust release cache"),
        ] {
            add(
                leaf,
                "builds",
                name,
                "protected",
                "Cargo incremental cache",
                Cache::Cargo,
            );
        }
        for (leaf, name) in [
            ("target/debug/deps", "Rust debug dependencies"),
            ("target/release/deps", "Rust release dependencies"),
        ] {
            add(
                leaf,
                "builds",
                name,
                "protected",
                "These outputs may be shared by builds. Only incremental compiler files qualify for cleanup.",
                Cache::Report,
            );
        }
    }
    if plain_dir(&dir.join(".next/cache/webpack")) {
        add(
            ".next/cache/webpack",
            "builds",
            "Next.js Webpack cache",
            "protected",
            "Next.js Webpack cache",
            Cache::Webpack,
        );
    } else {
        add(
            ".next/cache",
            "builds",
            "Next.js cache",
            "review",
            NEXT_REVIEW,
            Cache::Report,
        );
    }
    for (leaf, category, name, kind, reason) in [
        (
            "test-results",
            "work",
            "Test results",
            "review",
            "Traces, reports and screenshots may be needed to diagnose failures.",
        ),
        (
            "node_modules",
            "packages",
            "Node dependencies",
            "protected",
            "Running tools may depend on installed packages. Size excludes links.",
        ),
        (
            ".venv",
            "packages",
            "Python environment",
            "protected",
            "The environment may include packages that cannot be recreated.",
        ),
        (
            ".gradle",
            "builds",
            "Gradle cache",
            "review",
            "Use Gradle to manage the cache after builds finish.",
        ),
    ] {
        add(leaf, category, name, kind, reason, Cache::Report);
    }
    #[cfg(windows)]
    add(
        "obj",
        "builds",
        "MSBuild output",
        "review",
        "Check the active build configuration.",
        Cache::Report,
    );
}

pub(super) fn shared(home: &Path, targets: &mut Vec<Target>) {
    let mut add = |leaf: &str, category, name, project: &str, kind, reason| {
        targets.push(Target {
            path: home.join(leaf),
            index_group: None,
            category,
            name,
            project: project.into(),
            kind,
            reason,
            cache: Cache::Report,
        });
    };
    let protected =
        "Local previews and usage checks depend on source logs. No logs can be removed here.";
    for app in APPS {
        add(
            app.root(),
            "logs",
            "Session data",
            app.title(),
            "protected",
            protected,
        );
    }
    add(
        ".codex/archived_sessions",
        "logs",
        "Archived sessions",
        "Codex",
        "protected",
        protected,
    );
    add(
        ".gemini/antigravity/brain",
        "logs",
        "Desktop sessions",
        "Antigravity",
        "protected",
        protected,
    );
    let package =
        "Other projects may use these files. Verify installed versions before removing anything.";
    for (path, label) in [
        (".cargo/registry/cache", "Cargo packages"),
        (".cargo/git", "Cargo Git dependencies"),
        (".gradle/caches", "Gradle dependencies"),
        (
            if cfg!(windows) {
                "AppData/Local/npm-cache"
            } else {
                ".npm/_cacache"
            },
            "npm cache",
        ),
        (
            if cfg!(windows) {
                "AppData/Local/ms-playwright"
            } else {
                "Library/Caches/ms-playwright"
            },
            "Playwright browsers",
        ),
        (".cache/puppeteer", "Puppeteer browsers"),
        (
            if cfg!(windows) {
                "AppData/Local/uv/cache"
            } else {
                ".cache/uv"
            },
            "uv cache",
        ),
    ] {
        add(path, "packages", label, "Shared", "review", package);
    }
    add(
        ".ollama/models",
        "models",
        "Local AI models",
        "Ollama",
        "protected",
        "Manage installed models in the model client.",
    );
    #[cfg(target_os = "macos")]
    add(
        "Library/Developer/Xcode/DerivedData",
        "builds",
        "Xcode DerivedData",
        "Xcode",
        "review",
        "Derived data may include active builds, indexes and test results. Review it in Xcode.",
    );
}
