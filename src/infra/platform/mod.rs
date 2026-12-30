//! OS boundaries shared by the collector, the CLI and the desktop host.
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::*;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::*;

/// Match Builder's first DNS label, preserving the spelling supplied by the host.
pub(crate) fn hostname() -> std::io::Result<String> {
    short_name(&system_hostname()?).map(str::to_owned)
}

fn short_name(raw: &str) -> std::io::Result<&str> {
    raw.split('.')
        .next()
        .filter(|name| !name.trim().is_empty() && !name.contains(char::is_control))
        .ok_or_else(|| std::io::Error::other("Cannot read the system hostname"))
}
