use std::{
    ffi::OsString,
    fs::File,
    io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, LocalFree},
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        GetLengthSid, GetTokenInformation, SECURITY_ATTRIBUTES, SECURITY_MAX_SID_SIZE, TOKEN_QUERY,
        TOKEN_USER, TokenUser,
    },
    Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE},
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

pub(crate) fn token(process: HANDLE) -> io::Result<OwnedHandle> {
    let mut token = ptr::null_mut();
    // SAFETY: the process is borrowed, the result on success is a new handle.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: nobody else has the new handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

/// The SID of the user of a token. An elevated process has the same one as the others.
pub(crate) fn user(token: &OwnedHandle) -> io::Result<Vec<u8>> {
    #[repr(C)]
    struct Owner {
        user: TOKEN_USER,
        storage: [u8; SECURITY_MAX_SID_SIZE as usize],
    }
    let mut owner = Owner {
        user: TOKEN_USER::default(),
        storage: [0; SECURITY_MAX_SID_SIZE as usize],
    };
    let mut used = 0;
    // SAFETY: the output is aligned for its token class and the size is its full capacity.
    let read = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            ptr::from_mut(&mut owner).cast(),
            size_of::<Owner>() as u32,
            &mut used,
        )
    };
    if read == 0 {
        return Err(io::Error::last_os_error());
    }
    // The SID belongs to this buffer. Copy only its bytes, never retain a pointer into the stack.
    let sid = owner.user.User.Sid;
    let copy = || {
        let start = sid.addr().checked_sub(owner.storage.as_ptr().addr())?;
        // SAFETY: a successful query returns a valid SID inside the buffer.
        let length = unsafe { GetLengthSid(sid) } as usize;
        owner.storage.get(start..start.checked_add(length)?)
    };
    copy()
        .filter(|sid| !sid.is_empty())
        .map(<[u8]>::to_vec)
        .ok_or_else(|| io::Error::other("Invalid account"))
}

fn name() -> io::Result<String> {
    // SAFETY: this is the pseudo-handle for the caller, borrowed without closing it.
    let mut sid = user(&token(unsafe { GetCurrentProcess() })?)?;
    let mut text = ptr::null_mut();
    // SAFETY: the SID is valid, and the text ends with a zero until it is freed.
    unsafe {
        if ConvertSidToStringSidW(sid.as_mut_ptr().cast(), &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let length = (0..).take_while(|&n| *text.add(n) != 0).count();
        let name = OsString::from_wide(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        name.into_string()
            .map_err(|_| io::Error::other("Invalid account"))
    }
}

fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Creates a file that the user of this process owns and that nobody else may open. The user is named,
/// because Windows makes Administrators the owner of what an elevated process creates. The app, which
/// is not elevated, could not open such a file.
pub(crate) fn create_private(path: &Path) -> io::Result<File> {
    let user = name()?;
    let rule = wide(format!("O:{user}D:P(A;;FA;;;{user})"));
    let name = wide(path);
    let mut descriptor = ptr::null_mut();
    // SAFETY: both texts end with a zero and live until the calls return. The descriptor is freed once.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            rule.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let handle = CreateFileW(
            name.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_DELETE,
            &attributes,
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            ptr::null_mut(),
        );
        let error = io::Error::last_os_error();
        LocalFree(descriptor);
        if handle == INVALID_HANDLE_VALUE {
            Err(error)
        } else {
            Ok(File::from_raw_handle(handle))
        }
    }
}
