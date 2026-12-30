//! Runs a command-line client that the user signed in to. The client keeps its own
//! sign-in. Nothing here reads, receives or stores a credential.
use super::paths::Paths;
use anyhow::{Context, Result};
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const REPLY_LIMIT: u64 = 2 * 1024 * 1024;

pub(crate) struct Program {
    path: PathBuf,
    home: PathBuf,
    #[cfg(target_os = "macos")]
    helper: PathBuf,
}

pub(crate) struct Output {
    #[cfg(not(windows))]
    pub ok: bool,
    pub text: String,
    pub problem: String,
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::helper;
#[cfg(target_os = "macos")]
use macos::{candidates, executable, spawn};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::{candidates, executable, spawn};

impl Program {
    /// An isolated home must never fall through to the signed-in desktop user's clients.
    fn system_clients(paths: &Paths) -> bool {
        env::var_os("AGENTSDASH_HOME").is_none()
            && env::var_os("AGENTSDASH_STATE").is_none()
            && Paths::locations()
                .is_ok_and(|(home, _)| home.canonicalize().is_ok_and(|p| p == paths.home))
    }

    pub fn installed(paths: &Paths, name: &str) -> impl Iterator<Item = Self> {
        candidates(paths, name)
            .filter(|path| executable(path))
            .map(|path| Self {
                path,
                home: paths.home.clone(),
                #[cfg(target_os = "macos")]
                helper: paths.helper.clone(),
            })
    }

    /// Only an explicit 'via' invocation uses the calling terminal's search path and environment.
    /// A GUI started by Finder or Explorer need not have any of those directories on PATH.
    pub fn interactive(paths: &Paths, name: &str) -> Result<Command> {
        let file = format!("{name}{}", env::consts::EXE_SUFFIX);
        let path = env::var_os("PATH").unwrap_or_default();
        let file = env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(&file))
            .find(|file| executable(file))
            .or_else(|| {
                Self::installed(paths, name)
                    .next()
                    .map(|client| client.path)
            })
            .with_context(|| {
                format!("Could not find {name}. Install its command-line client first.")
            })?;
        let command = Command::new(&file);
        #[cfg(target_os = "macos")]
        let command = {
            let mut command = command;
            // npm scripts from a version manager may need the adjacent node executable.
            let dirs = env::split_paths(&path)
                .filter(|dir| !dir.as_os_str().is_empty())
                .chain(file.parent().map(Path::to_path_buf));
            command.env("PATH", env::join_paths(dirs)?);
            command
        };
        Ok(command)
    }

    pub fn home(&self) -> &Path {
        &self.home
    }
}

/// Run one client in its own process group, so that a timeout also ends whatever
/// it started. None means the time limit was reached.
pub(crate) fn run(mut cmd: Command, input: &str, limit: Duration) -> Result<Option<Output>> {
    let (mut child, end) = spawn(
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )?;
    let stdout = collect(child.stdout.take().context("No output pipe")?);
    let stderr = collect(child.stderr.take().context("No error pipe")?);
    // The fixed prompts fit in the pipe. A client that already quit reports why on its own.
    let _ = child
        .stdin
        .take()
        .context("No input pipe")?
        .write_all(input.as_bytes());

    let status = ended(&mut child, limit)?;
    if status.is_none() {
        end();
        child.wait()?;
    }
    let (text, problem) = (written(stdout, &end), written(stderr, &end));
    Ok(status.map(|_status| Output {
        #[cfg(not(windows))]
        ok: _status.success(),
        text,
        problem,
    }))
}

/// Ask a client that answers line by line and stays open for more. Ends it after the first line that
/// `last` accepts, and gives every line until then. None means the time limit was reached.
pub(crate) fn converse(
    mut cmd: Command,
    input: &str,
    limit: Duration,
    mut last: impl FnMut(&str) -> bool,
) -> Result<Option<String>> {
    let (mut child, end) = spawn(
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
    )?;
    // It would end without an answer if its input closed now.
    let mut open = child.stdin.take().context("No input pipe")?;
    let _ = open.write_all(input.as_bytes());
    let pipe = child.stdout.take().context("No output pipe")?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(pipe.take(REPLY_LIMIT)).lines() {
            if !line.is_ok_and(|line| tx.send(line).is_ok()) {
                break;
            }
        }
    });
    let deadline = Instant::now() + limit;
    let mut text = String::new();
    let mut answered = false;
    while !answered && let Ok(line) = rx.recv_timeout(deadline - Instant::now().min(deadline)) {
        answered = last(&line);
        text += &line;
        text.push('\n');
    }
    end();
    child.wait()?;
    Ok(answered.then_some(text))
}

fn ended(child: &mut Child, limit: Duration) -> Result<Option<ExitStatus>> {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(25));
    }
}

/// What a program that has ended wrote. A helper that outlives it could keep the pipe open.
fn written(pipe: mpsc::Receiver<String>, end: impl Fn()) -> String {
    let wait = Duration::from_secs(2);
    pipe.recv_timeout(wait)
        .or_else(|_| {
            end();
            pipe.recv_timeout(wait)
        })
        .unwrap_or_default()
}

fn collect(pipe: impl Read + Send + 'static) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = vec![];
        let _ = pipe.take(REPLY_LIMIT).read_to_end(&mut bytes);
        let _ = tx.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    rx
}
