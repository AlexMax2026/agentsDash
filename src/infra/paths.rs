use anyhow::{Context, Result, ensure};
use std::{env, fs, path::PathBuf};

#[derive(Clone)]
pub struct Paths {
    pub home: PathBuf,
    pub state: PathBuf,
    /// The command-line helper of this installation. One-shot work runs in it.
    pub helper: PathBuf,
}
impl Paths {
    pub(crate) fn locations() -> Result<(PathBuf, PathBuf)> {
        let home = env::var_os("AGENTSDASH_HOME")
            .or_else(|| env::var_os(super::platform::HOME).filter(|path| !path.is_empty()))
            .map(PathBuf::from)
            .or_else(env::home_dir)
            .context("No home")?;
        ensure!(home.is_absolute(), "Use an absolute home directory");
        let state = env::var_os("AGENTSDASH_STATE")
            .map(PathBuf::from)
            .unwrap_or_else(|| super::platform::state(&home));
        Ok((home, state))
    }

    pub fn from_env() -> Result<Self> {
        let (home, state) = Self::locations()?;
        Self::new(home, state)
    }

    pub fn new(home: PathBuf, state: PathBuf) -> Result<Self> {
        ensure!(
            home.is_absolute() && state.is_absolute(),
            "Use absolute local paths"
        );
        // FSEvents delivers canonical paths, including /private/var for /var.
        let home = home.canonicalize()?;
        fs::create_dir_all(&state)?;
        ensure!(
            fs::symlink_metadata(&state).is_ok_and(|m| m.is_dir() && !super::platform::linked(&m)),
            "Invalid state directory"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if fs::metadata(&state)?.permissions().mode() & 0o077 != 0 {
                // Only our own dedicated directory may be made private.
                ensure!(
                    state.file_name().is_some_and(|s| s == "agentsDash"),
                    "State directory must be private (0700)"
                );
                fs::set_permissions(&state, fs::Permissions::from_mode(0o700))?;
            }
        }
        Ok(Self {
            home,
            state,
            helper: env::current_exe()?,
        })
    }
}
