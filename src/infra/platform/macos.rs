use std::{
    fs::{File, Metadata},
    io,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
};

pub(crate) use crate::infra::parent::exit;
pub(crate) const HOME: &str = "HOME";

pub(super) fn system_hostname() -> io::Result<String> {
    let mut bytes = [0u8; 256];
    // SAFETY: the full buffer is writable. Check the terminator before decoding.
    if unsafe { libc::gethostname(bytes.as_mut_ptr().cast(), bytes.len()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let raw = std::ffi::CStr::from_bytes_until_nul(&bytes).map_err(io::Error::other)?;
    Ok(raw.to_str().map_err(io::Error::other)?.to_owned())
}

pub(crate) fn state(home: &Path) -> PathBuf {
    home.join("Library/Application Support/agentsDash")
}

pub(crate) fn linked(metadata: &Metadata) -> bool {
    metadata.is_symlink()
}

pub(crate) fn stream(file: &File) -> io::Result<File> {
    file.try_clone()
}

pub(crate) fn read_at(file: &File, data: &mut [u8], offset: u64) -> io::Result<usize> {
    file.read_at(data, offset)
}

pub(crate) fn read_exact_at(file: &File, data: &mut [u8], offset: u64) -> io::Result<()> {
    file.read_exact_at(data, offset)
}

pub(crate) fn path_key(path: &Path) -> std::borrow::Cow<'_, [u8]> {
    let bytes = path.as_os_str().as_encoded_bytes();
    bytes.into()
}
