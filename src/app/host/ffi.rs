//! The menu bar app runs the host inside its own process. It exchanges the same lines as
//! a socket client.
use super::run_desktop;
use crate::infra::paths::Paths;
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::json;
use std::{
    ffi::{CStr, CString, c_char},
    path::PathBuf,
    sync::{OnceLock, mpsc},
    thread,
};

#[derive(Deserialize)]
struct Options {
    helper: PathBuf,
    build: String,
}

type Receive = extern "C" fn(*const c_char);

static REQUESTS: OnceLock<mpsc::Sender<String>> = OnceLock::new();

/// The Swift window and the helper must agree even when the normal socket path is too long.
#[unsafe(no_mangle)]
pub extern "C" fn agentsdash_host_socket() -> *mut c_char {
    Paths::locations()
        .and_then(|(_, state)| super::socket::path(&state))
        .ok()
        .and_then(|path| CString::new(path.as_os_str().as_encoded_bytes()).ok())
        .map_or(std::ptr::null_mut(), CString::into_raw)
}

fn text(value: *const c_char) -> Option<String> {
    // SAFETY: callers pass null or a string that stays valid for the call.
    (!value.is_null())
        .then(|| unsafe { CStr::from_ptr(value) })
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

fn deliver(receive: Receive, line: &str) -> bool {
    CString::new(line).is_ok_and(|line| {
        receive(line.as_ptr());
        true
    })
}

fn open(options: *const c_char) -> Result<(Paths, String, mpsc::Receiver<String>)> {
    let options: Options = serde_json::from_str(&text(options).context("Missing options")?)?;
    let mut paths = Paths::from_env()?;
    paths.helper = options.helper;
    let (requests, inbox) = mpsc::channel();
    REQUESTS.set(requests).ok().context("Already started")?;
    Ok((paths, options.build, inbox))
}

/// Start monitoring. `receive` is called from a background thread with one JSON message at
/// a time: {"state"}, {"live"} while the island is on, {"id","result"}, {"id","error"} or, if
/// monitoring cannot run, {"fatal"}.
/// The process exits on its own once a quit request is complete.
#[unsafe(no_mangle)]
pub extern "C" fn agentsdash_host_start(options: *const c_char, receive: Receive) {
    // A Swift process does not get the handler that Rust's own runtime installs.
    // SAFETY: ignoring a signal has no other preconditions.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
    let host = open(options);
    thread::spawn(move || {
        match host.and_then(|(paths, build, inbox)| {
            run_desktop(paths, build, inbox, move |line| deliver(receive, line))
        }) {
            Ok(()) => crate::infra::platform::exit(),
            Err(err) => deliver(receive, &json!({"fatal":err.to_string()}).to_string()),
        };
    });
}

/// Send one request line, in the form that `Host::receive` reads.
#[unsafe(no_mangle)]
pub extern "C" fn agentsdash_host_send(request: *const c_char) {
    if let (Some(requests), Some(line)) = (REQUESTS.get(), text(request)) {
        let _ = requests.send(line);
    }
}
