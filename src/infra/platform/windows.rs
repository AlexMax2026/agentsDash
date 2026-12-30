mod account;
pub(crate) use account::{create_private, token, user};

use std::{
    env,
    fs::{File, Metadata},
    io,
    os::windows::{
        fs::{FileExt, MetadataExt},
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{GENERIC_READ, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        ReOpenFile,
    },
};

pub(crate) const HOME: &str = "USERPROFILE";

pub(super) fn system_hostname() -> io::Result<String> {
    use windows_sys::Win32::System::SystemInformation::{
        ComputerNamePhysicalDnsHostname, GetComputerNameExW,
    };
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    // SAFETY: the buffer size is in UTF-16 units. Success excludes the terminator.
    if unsafe { GetComputerNameExW(ComputerNamePhysicalDnsHostname, buf.as_mut_ptr(), &mut len) }
        == 0
    {
        return Err(io::Error::last_os_error());
    }
    String::from_utf16(&buf[..len as usize]).map_err(io::Error::other)
}

pub(crate) fn state(home: &Path) -> PathBuf {
    let roaming = env::var_os("APPDATA").filter(|_| env::var_os("AGENTSDASH_HOME").is_none());
    roaming
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData/Roaming"))
        .join("agentsDash")
}

pub(crate) fn exit() -> ! {
    std::process::exit(0)
}

pub(crate) fn linked(metadata: &Metadata) -> bool {
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// seek_read moves the file offset on Windows. DuplicateHandle would share that offset.
/// Reopen the same file object so a concurrent rename cannot switch logs on us.
pub(crate) fn stream(file: &File) -> io::Result<File> {
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    // SAFETY: the borrowed handle is live, and a successful reopen gives us a new owned handle.
    let handle = unsafe { ReOpenFile(file.as_raw_handle(), GENERIC_READ, share, 0) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_handle(handle) })
}

pub(crate) fn read_at(file: &File, data: &mut [u8], offset: u64) -> io::Result<usize> {
    file.seek_read(data, offset)
}

pub(crate) fn read_exact_at(file: &File, mut data: &mut [u8], mut offset: u64) -> io::Result<()> {
    while !data.is_empty() {
        match read_at(file, data, offset) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                data = &mut data[n..];
                offset += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub(crate) fn path_key(path: &Path) -> std::borrow::Cow<'_, [u8]> {
    let bytes = path.as_os_str().as_encoded_bytes();
    // Rejoining a stored directory and file name always inserts a backslash. A path
    // received with forward slashes must keep its identity across that round trip.
    if bytes.contains(&b'/') {
        let mut normalized = bytes.to_vec();
        for byte in &mut normalized {
            if *byte == b'/' {
                *byte = b'\\';
            }
        }
        return normalized.into();
    }
    bytes.into()
}
