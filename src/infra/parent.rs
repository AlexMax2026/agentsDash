//! One-shot commands belong to the process that asked for them. A long report must
//! not outlive a closed window.
use anyhow::{Context, Result, ensure};
use std::{io, mem, process::Command, ptr, thread};

pub fn follow() -> Result<()> {
    watch(exit)
}

/// Run a program that does not follow its parent by itself. The caller puts this process in
/// a group of its own, and the whole group ends with the caller.
pub fn run(command: &[String]) -> Result<i32> {
    let (program, args) = command.split_first().context("Expected a program")?;
    // SAFETY: both calls only read the identity of this process.
    let leads = unsafe { libc::getpgrp() == libc::getpid() };
    ensure!(leads, "Start this command in its own process group.");
    watch(|| {
        // SAFETY: group 0 is this process's own group, checked above.
        unsafe { libc::kill(0, libc::SIGKILL) };
        exit()
    })?;
    Ok(Command::new(program)
        .args(args)
        .status()?
        .code()
        .unwrap_or(1))
}

fn watch(gone: fn() -> !) -> Result<()> {
    let parent = std::os::unix::process::parent_id();
    // launchd adopts a process whose parent is already gone.
    if parent <= 1 {
        return Ok(());
    }
    // SAFETY: kqueue takes no arguments, and the descriptor stays open for the whole process.
    let queue = unsafe { libc::kqueue() };
    ensure!(queue >= 0, io::Error::last_os_error());
    // SAFETY: kevent is plain data, for which all zeroes is valid.
    let mut watch: libc::kevent = unsafe { mem::zeroed() };
    watch.ident = parent as usize;
    watch.filter = libc::EVFILT_PROC;
    watch.flags = libc::EV_ADD | libc::EV_ONESHOT;
    watch.fflags = libc::NOTE_EXIT;
    // SAFETY: one valid change is registered and no event is requested.
    let added = unsafe { libc::kevent(queue, &watch, 1, ptr::null_mut(), 0, ptr::null()) };
    if added < 0 || std::os::unix::process::parent_id() != parent {
        gone();
    }
    thread::spawn(move || {
        // SAFETY: kevent writes at most one event into this buffer.
        let mut event: libc::kevent = unsafe { mem::zeroed() };
        while unsafe { libc::kevent(queue, ptr::null(), 0, &mut event, 1, ptr::null()) } < 1 {}
        gone();
    });
    Ok(())
}

// Skip exit handlers, which can wait for a thread that is still working.
pub(crate) fn exit() -> ! {
    // SAFETY: _exit only ends the process. SQLite recovers an open transaction on the next open.
    unsafe { libc::_exit(0) }
}
