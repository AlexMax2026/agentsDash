use super::{Program, run};
use crate::infra::paths::Paths;
use anyhow::{Context, Result, ensure};
use std::{
    ffi::{CString, OsString},
    fs,
    os::unix::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::LazyLock,
    time::Duration,
};

pub(super) fn executable(path: &Path) -> bool {
    path.is_file()
        && CString::new(path.as_os_str().as_bytes()).is_ok_and(|name| {
            // SAFETY: name is a live, NUL-terminated filesystem path.
            unsafe { libc::access(name.as_ptr(), libc::X_OK) == 0 }
        })
}

// Finder does not run the user's shell setup. Look only in version directories under the
// known install roots. Skip aliases and prefer the newest version with this client.
fn versions(root: &Path) -> Vec<PathBuf> {
    let mut versions: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            if !entry.file_type().ok()?.is_dir() {
                return None;
            }
            let name = entry.file_name();
            let mut numbers = name.to_str()?.strip_prefix('v')?.split('.');
            let mut number = || numbers.next()?.parse::<u32>().ok();
            let key = (number()?, number()?, number()?);
            numbers.next().is_none().then(|| (key, entry.path()))
        })
        .collect();
    versions.sort_unstable_by_key(|entry| std::cmp::Reverse(entry.0));
    versions.into_iter().map(|(_, path)| path).collect()
}

pub(super) fn candidates(paths: &Paths, name: &str) -> impl Iterator<Item = PathBuf> {
    let system = Program::system_clients(paths);
    let local = [
        ".local/bin",
        ".npm-global/bin",
        ".bun/bin",
        ".volta/bin",
        "bin",
        "Library/pnpm",
        ".local/share/pnpm",
        ".npm/bin",
    ];
    let shared = ["/opt/homebrew/bin", "/usr/local/bin"]
        .into_iter()
        .filter(move |_| system);
    let own = match name {
        "claude" => vec![paths.home.join(".claude/local")],
        "codex" => {
            let dirs = [
                "Applications/ChatGPT.app/Contents/Resources/codex-cli/bin",
                "Applications/Codex.app/Contents/Resources",
            ];
            let user = dirs.map(|dir| paths.home.join(dir));
            let shared = dirs.map(|dir| Path::new("/").join(dir));
            user.into_iter()
                .chain(shared.into_iter().filter(move |_| system))
                .collect()
        }
        _ => vec![],
    };
    let managed = [
        (".nvm/versions/node", "bin"),
        (".local/share/fnm/node-versions", "installation/bin"),
        (
            "Library/Application Support/fnm/node-versions",
            "installation/bin",
        ),
    ];
    local
        .into_iter()
        .map(|dir| paths.home.join(dir))
        .chain(shared.map(PathBuf::from))
        .chain(own)
        .chain(managed.into_iter().flat_map(|(root, bin)| {
            versions(&paths.home.join(root))
                .into_iter()
                .map(move |dir| dir.join(bin))
        }))
        .map(move |dir| dir.join(name))
}

impl Program {
    pub fn command(&self) -> Command {
        self.build(&[])
    }

    pub fn command_without(&self, hidden: &[PathBuf]) -> Result<Command> {
        Ok(self.build(hidden))
    }

    fn build(&self, hidden: &[PathBuf]) -> Command {
        static USER: LazyLock<String> = LazyLock::new(|| {
            Command::new("/usr/bin/id")
                .arg("-un")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                .unwrap_or_default()
        });
        let path = self
            .path
            .parent()
            .into_iter()
            .chain(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(Path::new))
            .map(|dir| dir.to_string_lossy())
            .collect::<Vec<_>>()
            .join(":");
        // A client must not outlive the process that asked.
        let mut cmd = Command::new(&self.helper);
        cmd.arg("follow");
        // Sandbox rules match real paths. A file that does not exist needs no rule.
        let hidden: Vec<PathBuf> = hidden
            .iter()
            .filter_map(|file| file.canonicalize().ok())
            .collect();
        if !hidden.is_empty() {
            let rules: String = (0..hidden.len())
                .map(|n| format!("(literal (param \"FILE{n}\"))"))
                .collect();
            cmd.args(["/usr/bin/sandbox-exec", "-p"]).arg(format!(
                "(version 1)(allow default)(deny file-read-data {rules})"
            ));
            for (n, file) in hidden.iter().enumerate() {
                let mut value = OsString::from(format!("FILE{n}="));
                value.push(file);
                cmd.arg("-D").arg(value);
            }
        }
        cmd.arg(&self.path)
            .env_clear()
            .env("HOME", &self.home)
            // Claude Code looks up its own sign-in by user name.
            .env("USER", USER.as_str())
            .env("PATH", path)
            .env("TMPDIR", std::env::temp_dir());
        cmd
    }
}

pub(super) fn spawn(cmd: &mut Command) -> Result<(Child, impl Fn() + use<>)> {
    let child = cmd.process_group(0).spawn()?;
    let group = format!("-{}", child.id());
    let end = move || {
        let _ = Command::new("/bin/kill")
            .args(["-KILL", "--", &group])
            .stderr(Stdio::null())
            .status();
    };
    Ok((child, end))
}

pub(crate) fn helper(paths: &Paths, args: &[&str], limit: Duration) -> Result<String> {
    let mut cmd = Command::new(&paths.helper);
    cmd.args(args)
        .env("AGENTSDASH_HOME", &paths.home)
        .env("AGENTSDASH_STATE", &paths.state);
    let output = run(cmd, "", limit)?
        .with_context(|| format!("`{}` did not answer within {limit:?}", args[0]))?;
    ensure!(output.ok, "{}", output.problem.trim());
    Ok(output.text)
}
