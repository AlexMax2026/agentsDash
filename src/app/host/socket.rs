//! Private line protocol between the resident process and its clients. The socket lives in
//! the user's own 0700 folder and accepts only the same user.
use super::Host;
use crate::infra::paths::Paths;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{FileTypeExt, MetadataExt, PermissionsExt},
            net::UnixListener,
            net::UnixStream,
        },
    },
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

// Settings with every rule filled in stay well below this.
const LINE: u64 = 1024 * 1024;

pub(super) fn path(state: &Path) -> Result<PathBuf> {
    let normal = state.join("host.sock");
    // Darwin reserves 104 bytes including the terminator. The system's per-user directory
    // works even when the window and helper inherit different TMPDIR values.
    if normal.as_os_str().len() < 104 {
        return Ok(normal);
    }
    let mut buffer = [0_u8; libc::PATH_MAX as usize];
    // SAFETY: confstr receives the full length of the writable buffer. geteuid has no arguments.
    let (len, uid) = unsafe {
        (
            libc::confstr(
                libc::_CS_DARWIN_USER_TEMP_DIR,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
            ),
            libc::geteuid(),
        )
    };
    ensure!(
        (2..=buffer.len()).contains(&len),
        "No private temporary folder"
    );
    let dir = Path::new(std::ffi::OsStr::from_bytes(&buffer[..len - 1]));
    let owner = fs::symlink_metadata(dir)?;
    ensure!(
        dir.is_absolute() && owner.is_dir() && owner.uid() == uid && owner.mode() & 0o077 == 0,
        "Expected a private temporary folder"
    );
    // Different profiles, including isolated test homes, must never share a host.
    let info = fs::metadata(state)?;
    Ok(dir.join(format!("agentsdash-{:x}-{:x}.sock", info.dev(), info.ino())))
}

fn same_user(stream: &UnixStream) -> bool {
    let (mut user, mut group) = (0, 0);
    // SAFETY: the descriptor is open and both pointers are valid for the call.
    unsafe {
        libc::getpeereid(stream.as_raw_fd(), &mut user, &mut group) == 0 && user == libc::geteuid()
    }
}

/// The caller holds the writer lock, so an existing socket has no owner.
pub(super) fn listen(host: &Arc<Host>) -> Result<()> {
    let path = path(&host.paths().state)?;
    remove(host.paths());
    let listener = UnixListener::bind(&path).context(
        "Could not open the local connection. The state folder path may be longer than macOS allows.",
    )?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let host = host.clone();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if same_user(&stream) {
                let host = host.clone();
                thread::spawn(move || {
                    let _ = serve(&host, stream);
                });
            }
        }
    });
    Ok(())
}

pub(super) fn remove(paths: &Paths) {
    if let Ok(path) = path(&paths.state)
        && fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_socket())
    {
        let _ = fs::remove_file(path);
    }
}

fn serve(host: &Arc<Host>, stream: UnixStream) -> Result<()> {
    let mut out = stream.try_clone()?;
    let client = host.attach(move |line| writeln!(out, "{line}").is_ok());
    let mut reader = BufReader::new(stream);
    while let Ok(Some(line)) = read(&mut reader) {
        host.receive(&client, &line);
    }
    host.detach(&client);
    Ok(())
}

fn read(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    reader.by_ref().take(LINE).read_line(&mut line)?;
    Ok(line.ends_with('\n').then_some(line))
}

fn connect(paths: &Paths) -> Result<Option<BufReader<UnixStream>>> {
    let Ok(stream) = UnixStream::connect(path(&paths.state)?) else {
        return Ok(None);
    };
    ensure!(same_user(&stream), "Another user owns this connection.");
    Ok(Some(BufReader::new(stream)))
}

const ABSENT: &str = "agentsDash is not running.";

fn receive(reader: &mut impl BufRead) -> Result<Option<Value>> {
    read(reader)?
        .map(|line| serde_json::from_str(&line).map_err(Into::into))
        .transpose()
}

pub(in crate::app) fn status(paths: &Paths) -> Result<Value> {
    let mut reader = connect(paths)?.context(ABSENT)?;
    let mut first = receive(&mut reader)?.context("agentsDash closed the connection.")?;
    Ok(first["state"].take())
}

/// Send one request and wait for its answer, or for the process to end if it asked for that.
pub(in crate::app) fn ask(paths: &Paths, op: &str, data: Value) -> Result<Value> {
    ask_running(paths, op, data)?.context(ABSENT)
}

/// Like `ask`, for a page that would rather show less than wait.
pub(super) fn ask_soon(paths: &Paths, op: &str, data: Value) -> Option<Value> {
    const LIMIT: Duration = Duration::from_millis(200);
    let mut reader = connect(paths).ok()??;
    reader.get_ref().set_read_timeout(Some(LIMIT)).ok()?;
    reader.get_ref().set_write_timeout(Some(LIMIT)).ok()?;
    exchange(&mut reader, op, data, None).ok()?
}

/// The same, and None when no resident process listens.
pub(super) fn ask_running(paths: &Paths, op: &str, data: Value) -> Result<Option<Value>> {
    let Some(mut reader) = connect(paths)? else {
        return Ok(None);
    };
    let answer = exchange(&mut reader, op, data, None)?;
    ensure!(
        answer.is_some() || matches!(op, "quit" | "yield"),
        "agentsDash closed the connection."
    );
    Ok(Some(answer.unwrap_or_else(|| json!({}))))
}

/// The answer to a question that nobody waits for longer than `limit`. None when no resident process
/// listens.
pub(super) fn ask_within(paths: &Paths, op: &str, limit: Duration) -> Option<Result<Value>> {
    let reader = connect(paths).transpose()?;
    let end = Instant::now() + limit;
    Some(reader.and_then(|mut reader| {
        exchange(&mut reader, op, Value::Null, Some(end))?
            .context("agentsDash closed the connection.")
    }))
}

/// None when the process ends without an answer. It is an error when there is none before `end`.
fn exchange(
    reader: &mut BufReader<UnixStream>,
    op: &str,
    data: Value,
    end: Option<Instant>,
) -> Result<Option<Value>> {
    writeln!(reader.get_mut(), "{}", json!({"id":1,"op":op,"data":data}))?;
    let ends = matches!(op, "quit" | "yield");
    loop {
        if let Some(end) = end {
            let left = end.saturating_duration_since(Instant::now());
            ensure!(!left.is_zero(), "agentsDash is busy.");
            reader.get_ref().set_read_timeout(Some(left))?;
        }
        let Some(mut message) = receive(reader)? else {
            return Ok(None);
        };
        if message["id"] != 1 {
            continue;
        }
        if let Some(error) = message["error"].as_str() {
            bail!("{error}");
        }
        if !ends {
            return Ok(Some(message["result"].take()));
        }
    }
}
