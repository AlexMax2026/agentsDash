//! Which folders and files an app may be read from. The search, the reader and the reports share
//! these rules.
use crate::{activity::adapters::App, infra::paths::Paths};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

impl Paths {
    pub fn root(&self, app: App) -> PathBuf {
        self.home.join(app.root())
    }
    pub fn roots(&self, app: App) -> Vec<PathBuf> {
        let mut roots = vec![self.root(app)];
        match app {
            App::Codex => roots.push(self.home.join(".codex/archived_sessions")),
            // The desktop app keeps the CLI's log format in a folder of its own.
            App::Agy => roots.push(self.home.join(".gemini/antigravity/brain")),
            App::Claude => {}
        }
        roots
    }
    pub fn source<'a>(&self, app: App, path: &'a Path) -> Option<&'a Path> {
        self.roots(app)
            .iter()
            .find_map(|root| path.strip_prefix(root).ok())
    }
    pub fn approved(&self, app: App, path: &Path) -> bool {
        self.plain(path) && self.source(app, path).is_some()
    }
    /// An existing path below the home folder that no symbolic link leads out of.
    pub(crate) fn plain(&self, path: &Path) -> bool {
        self.local_path(path).unwrap_or(false)
    }
    /// Distinguish a client that has never created a folder from one that cannot be read.
    /// Stop at the first link, including a Windows junction.
    fn local_path(&self, path: &Path) -> io::Result<bool> {
        let Ok(relative) = path.strip_prefix(&self.home) else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let mut p = self.home.clone();
        for component in relative.components() {
            if !matches!(component, std::path::Component::Normal(_)) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            p.push(component);
            match fs::symlink_metadata(&p) {
                Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
                Err(err) => return Err(err),
                Ok(m) if crate::infra::platform::linked(&m) => {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                Ok(_) => {}
            }
        }
        Ok(true)
    }
    /// Only open the approved directories. File counts and read failures come from the index.
    pub(crate) fn source_access(&self, app: App) -> &'static str {
        let (mut readable, mut blocked) = (false, false);
        for root in self.roots(app) {
            match self.local_path(&root) {
                Ok(false) => {}
                Ok(true) if fs::read_dir(root).is_ok() => readable = true,
                _ => blocked = true,
            }
        }
        match (readable, blocked) {
            (true, true) => "partial",
            (true, false) => "readable",
            (false, true) => "inaccessible",
            (false, false) => "notFound",
        }
    }
    /// A transcript of this app inside its approved folder, reached without symbolic links.
    pub(crate) fn readable(&self, app: App, path: &Path) -> bool {
        self.approved(app, path) && self.source(app, path).is_some_and(|p| app.accepts(p))
    }
}
