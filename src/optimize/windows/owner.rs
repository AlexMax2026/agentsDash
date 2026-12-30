//! Read arguments only for development tools owned by the current user in this login session.
use super::Process;
use crate::infra::platform;
use std::{
    mem::{size_of, size_of_val},
    os::windows::io::AsRawHandle,
    ptr,
};
use windows_sys::{
    Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation},
    Win32::{
        Foundation::{
            HANDLE, STATUS_BUFFER_OVERFLOW, STATUS_BUFFER_TOO_SMALL, STATUS_INFO_LENGTH_MISMATCH,
            UNICODE_STRING,
        },
        Security::{GetTokenInformation, TokenSessionId},
        System::Threading::GetCurrentProcess,
    },
};

#[derive(PartialEq)]
pub(super) struct Identity {
    session: u32,
    sid: Vec<u8>,
}

impl Identity {
    pub(super) fn current() -> Option<Self> {
        // SAFETY: this is the pseudo-handle for the caller, borrowed without closing it.
        Self::read(unsafe { GetCurrentProcess() })
    }

    pub(super) fn owns(&self, process: HANDLE) -> bool {
        Self::read(process).as_ref() == Some(self)
    }

    fn read(process: HANDLE) -> Option<Self> {
        let token = platform::token(process).ok()?;
        let mut session = 0u32;
        let mut used = 0;
        // SAFETY: the output is aligned for its token class and the size is its full capacity.
        let read = unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenSessionId,
                ptr::from_mut(&mut session).cast(),
                size_of::<u32>() as u32,
                &mut used,
            )
        };
        let sid = platform::user(&token).ok()?;
        (read != 0).then_some(Self { session, sid })
    }
}

pub(super) fn candidate(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(name) = lower.strip_suffix(".exe") else {
        return false;
    };
    matches!(
        name,
        "chrome"
            | "chromium"
            | "msedge"
            | "headless_shell"
            | "chrome-headless-shell"
            | "firefox"
            | "node"
            | "deno"
            | "bun"
            | "dotnet"
            | "uvicorn"
    ) || name.starts_with("python")
}

pub(super) fn describe(p: &mut Process, handle: HANDLE, owner: &Identity) -> bool {
    let Some(identity) = Identity::read(handle) else {
        return false;
    };
    // A verified different login is a normal exclusion, not a partial
    // inventory. Never request its command line or mark the process as ours.
    if &identity != owner {
        return true;
    }
    let Some(args) = command_line(handle) else {
        return false;
    };
    if !args.contains("--type=") {
        p.own = true;
        p.project = project(&args).to_owned();
        p.args = args;
    }
    true
}

fn project(args: &str) -> &str {
    let mut previous = "";
    for component in args.split(['/', '\\']).skip(1) {
        if component.eq_ignore_ascii_case("node_modules") && !previous.contains('"') {
            return previous;
        }
        previous = component;
    }
    ""
}

fn command_line(process: HANDLE) -> Option<String> {
    let mut buffer = vec![0usize; 128];
    for _ in 0..3 {
        let capacity = size_of_val(&buffer[..]);
        let mut used = 0;
        // SAFETY: word-aligned storage holds a UNICODE_STRING and its UTF-16 data.
        let status = unsafe {
            NtQueryInformationProcess(
                process,
                ProcessCommandLineInformation,
                buffer.as_mut_ptr().cast(),
                capacity as u32,
                &mut used,
            )
        };
        let used = used as usize;
        if matches!(
            status,
            STATUS_INFO_LENGTH_MISMATCH | STATUS_BUFFER_TOO_SMALL | STATUS_BUFFER_OVERFLOW
        ) && used > capacity
            && used <= 128 * 1024
        {
            buffer.resize(used.div_ceil(size_of::<usize>()), 0);
            continue;
        }
        if status != 0 || !(size_of::<UNICODE_STRING>()..=capacity).contains(&used) {
            return None;
        }
        // SAFETY: a successful query wrote at least one complete UNICODE_STRING header.
        let header = unsafe { buffer.as_ptr().cast::<UNICODE_STRING>().read() };
        let offset = header.Buffer.addr().checked_sub(buffer.as_ptr().addr())?;
        let len = usize::from(header.Length);
        if offset < size_of::<UNICODE_STRING>()
            || !offset.is_multiple_of(2)
            || len == 0
            || !len.is_multiple_of(2)
            || offset.checked_add(len)? > used
        {
            return None;
        }
        // SAFETY: use the checked offset from our own allocation, not a foreign pointer.
        let text = unsafe {
            std::slice::from_raw_parts(buffer.as_ptr().cast::<u16>().add(offset / 2), len / 2)
        };
        return String::from_utf16(text).ok();
    }
    None
}
