//! Device recognition. The raw system UUID and account name stay local.
use super::{Choice, Folder, Id, Key, choices, claim, raw, settings};
use crate::{
    history::follow::{self, Owner},
    infra::paths::Paths,
};
use anyhow::{Context, Result, ensure};

fn hint(hardware: Id, user: &str) -> Id {
    let mut hash = blake3::Hasher::new();
    hash.update(b"agentsDash computer 1\0");
    hash.update(&hardware);
    hash.update(user.as_bytes());
    hash.finalize().as_bytes()[..16].try_into().unwrap()
}

#[cfg(target_os = "macos")]
pub(super) fn current() -> Result<Id> {
    let mut uuid = [0; 16];
    let timeout = libc::timespec {
        tv_sec: 1,
        tv_nsec: 0,
    };
    // These caller-owned buffers outlive both calls. The returned username
    // points into scratch and is hashed before that allocation is released.
    let mut record = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut scratch = vec![0; 16 * 1024];
    let mut found = std::ptr::null_mut();
    unsafe {
        ensure!(
            libc::gethostuuid(uuid.as_mut_ptr(), &timeout) == 0,
            "Cannot read the local hardware ID"
        );
        ensure!(
            libc::getpwuid_r(
                libc::geteuid(),
                record.as_mut_ptr(),
                scratch.as_mut_ptr(),
                scratch.len(),
                &mut found
            ) == 0
                && !found.is_null()
                && !(*found).pw_name.is_null(),
            "Cannot identify the current user"
        );
        let user = std::ffi::CStr::from_ptr((*found).pw_name).to_str()?;
        ensure!(!user.is_empty(), "Missing user name");
        Ok(hint(uuid, user))
    }
}

// RawSMBIOSData begins with four version bytes and a little-endian
// length. Each record has a fixed part followed by a double-NUL string set.
#[cfg(windows)]
fn system_uuid(raw: &[u8]) -> Result<Option<Id>> {
    let len = u32::from_le_bytes(
        raw.get(4..8)
            .context("Missing firmware header")?
            .try_into()?,
    ) as usize;
    let mut data = raw[8..].get(..len).context("Short firmware table")?;
    while data.len() >= 4 && data[0] != 127 {
        let size = usize::from(data[1]);
        ensure!(
            size >= 4 && size <= data.len(),
            "Invalid firmware record length"
        );
        if data[0] == 1 {
            let uuid: Id = data[..size]
                .get(8..24)
                .context("Missing system UUID")?
                .try_into()?;
            let placeholder = uuid == [0; 16]
                || uuid == [255; 16]
                || uuid == [3, 0, 2, 0, 4, 0, 5, 0, 0, 6, 0, 7, 0, 8, 0, 9];
            return Ok((!placeholder).then_some(uuid));
        }
        let strings = &data[size..];
        let end = strings
            .windows(2)
            .position(|b| b == [0, 0])
            .context("Incomplete firmware strings")?;
        data = &strings[end + 2..];
    }
    anyhow::bail!("Missing system information")
}

#[cfg(windows)]
fn guid() -> Result<Id> {
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegGetValueW,
    };
    let path: Vec<_> = "SOFTWARE\\Microsoft\\Cryptography\0"
        .encode_utf16()
        .collect();
    let name: Vec<_> = "MachineGuid\0".encode_utf16().collect();
    let mut buf = [0u16; 64];
    let mut bytes = std::mem::size_of_val(&buf) as u32;
    // RegGetValueW counts bytes including the terminator.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            path.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    ensure!(
        status == 0 && bytes >= 2 && bytes.is_multiple_of(2),
        "Cannot read the Windows machine ID"
    );
    let text = String::from_utf16(&buf[..bytes as usize / 2 - 1])?.replace('-', "");
    ensure!(
        text.len() == 32 && text.bytes().all(|c| c.is_ascii_hexdigit()),
        "Invalid Windows machine ID"
    );
    Ok(u128::from_str_radix(&text, 16)?.to_be_bytes())
}

#[cfg(windows)]
pub(super) fn current() -> Result<Id> {
    use windows_sys::Win32::System::{
        SystemInformation::{GetSystemFirmwareTable, RSMB},
        WindowsProgramming::GetUserNameW,
    };
    // A size change between the two calls must not change the stored identity.
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    ensure!(
        (8..=16 * 1024 * 1024).contains(&size),
        "Cannot read system information"
    );
    let mut raw = vec![0_u8; size as usize];
    let got = unsafe { GetSystemFirmwareTable(RSMB, 0, raw.as_mut_ptr(), size) };
    ensure!(got == size, "System information changed");
    let uuid = match system_uuid(&raw)? {
        Some(uuid) => uuid,
        None => guid()?,
    };
    let mut name = [0u16; 257];
    let mut len = name.len() as u32;
    let status = unsafe { GetUserNameW(name.as_mut_ptr(), &mut len) };
    ensure!(
        status != 0 && len > 1 && len as usize <= name.len(),
        "Cannot identify the current user"
    );
    let user = String::from_utf16(&name[..len as usize - 1])?;
    Ok(hint(uuid, &user))
}
pub(in crate::app) fn of(_: &Folder) -> Result<Id> {
    current()
}

/// The only reason to ask for a new pairing when the connection cannot start.
#[derive(Debug)]
pub(super) struct Moved;
impl std::fmt::Display for Moved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(settings::AGAIN)
    }
}
impl std::error::Error for Moved {}

/// A key that this machine made for itself may go on, also before it is decided
/// whose book this is.
pub(super) fn check(folder: &Folder, device: Id, key: &Owner) -> Result<()> {
    let view = folder.snapshot()?.context("History is unavailable")?;
    let original = bound(&view.db)?;
    if original.is_none_or(|id| id == device) || claim::unsettled(&view.db, key)? {
        return Ok(());
    }
    Err(Moved.into())
}

pub(in crate::app) fn bound(db: &rusqlite::Connection) -> Result<Option<Id>> {
    Ok(db.query_row("SELECT hint FROM book WHERE id=1", [], |row| row.get(0))?)
}

/// The next pairing needs a new key: this one was removed, belongs to another
/// machine, or is in use twice.
pub(super) fn retired(folder: &Folder, key: Option<&Key>, device: Id) -> Result<bool> {
    let view = folder.snapshot()?.context("History is unavailable")?;
    let db = &view.db;
    let owner: Option<Owner> =
        db.query_row("SELECT owner FROM book WHERE id=1", [], |r| r.get(0))?;
    let Some(key) = key else {
        return Ok(owner.is_some());
    };
    let dropped = match folder.local_snapshot()? {
        Some(local) => local.get::<settings::Dropped>(settings::REMOVED)?,
        None => None,
    };
    let mine = owner == Some(raw(key.public())?);
    Ok(dropped.is_some_and(|d| d.key == key.id())
        || choices::read(db, Choice::Removed, &key.id())?.is_some()
        || mine && (bound(db)?.is_some_and(|id| id != device) || claim::leaving(db)?))
}
/// Permission to contact a computer does not carry over to another key. Every
/// replica stays, also of computers that are not online any more. The pairings
/// go first: a kill in between leaves the old key, which is retired again.
pub(super) fn renew(paths: &Paths) -> Result<Key> {
    Folder::new(&paths.state)?.local()?.disconnect()?;
    Key::replace(&paths.state)
}

/// The answer to `Pair this computer again` without another computer in reach.
/// The old hint is the restart interlock. If the process stops after the key
/// or trust store changes, a retry still requires the same decision.
pub(super) fn replace(paths: &Paths, db: &rusqlite::Connection, device: Id) -> Result<()> {
    let key = moved_key(paths, db, device)?;
    follow::advance_db(db, key, device, None, 0)
}
pub(super) fn separate(paths: &Paths, db: &rusqlite::Connection, device: Id) -> Result<()> {
    let key = moved_key(paths, db, device)?;
    follow::split_db(db, fastrand::u128(..).to_be_bytes(), key)?;
    remember(db, device)
}
fn moved_key(paths: &Paths, db: &rusqlite::Connection, device: Id) -> Result<Owner> {
    ensure!(
        bound(db)?.is_some_and(|id| id != device),
        "No replacement decision pending"
    );
    follow::tables_db(db)?;
    raw(renew(paths)?.public())
}

pub(super) fn remember(db: &rusqlite::Connection, device: Id) -> Result<()> {
    ensure!(
        db.execute(
            "UPDATE book SET hint=?1 WHERE id=1 AND (hint IS NULL OR hint=?1)",
            [device]
        )? == 1,
        settings::AGAIN
    );
    Ok(())
}

