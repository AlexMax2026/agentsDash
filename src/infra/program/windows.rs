use super::Program;
use crate::infra::paths::Paths;
use anyhow::{Result, ensure};
use std::{
    env,
    ffi::OsString,
    io,
    mem::size_of,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
    Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily},
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject,
        },
        Threading::CREATE_NO_WINDOW,
    },
};

pub(super) fn executable(path: &Path) -> bool {
    // A Store execution alias can be a zero-length reparse point. Never invoke a shell wrapper.
    path.is_file()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

pub(super) fn candidates(paths: &Paths, name: &str) -> impl Iterator<Item = PathBuf> {
    let system = Program::system_clients(paths);
    let data = |key: &str, fallback: &str| {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|dir| system && dir.is_absolute())
            .unwrap_or_else(|| paths.home.join(fallback))
    };
    let roaming = data("APPDATA", "AppData/Roaming");
    let local = data("LOCALAPPDATA", "AppData/Local");
    let mut dirs = [".local/bin", ".volta/bin", ".bun/bin", "bin", "scoop/shims"]
        .map(|dir| paths.home.join(dir))
        .to_vec();
    dirs.extend([
        roaming.join("npm"),
        local.join("Microsoft/WindowsApps"),
        local.join("pnpm"),
        local.join("Volta/bin"),
    ]);
    // npm normally places only .cmd and .ps1 wrappers on PATH. Use the native package instead.
    let modules = [
        roaming.join("npm/node_modules"),
        paths.home.join(".npm-global/node_modules"),
    ];
    match name {
        "claude" => {
            dirs.push(paths.home.join(".claude/local"));
            dirs.extend(modules.map(|dir| dir.join("@anthropic-ai/claude-code/bin")));
        }
        "codex" => {
            let vendor = "vendor/x86_64-pc-windows-msvc/codex";
            for dir in modules {
                let package = dir.join("@openai/codex");
                dirs.extend([
                    package
                        .join("node_modules/@openai/codex-win32-x64")
                        .join(vendor),
                    dir.join("@openai/codex-win32-x64").join(vendor),
                    package.join(vendor),
                ]);
            }
            if system && let Some(dir) = package("OpenAI.Codex_2p2nqsd0c76g0") {
                dirs.push(dir.join("app/resources"));
            }
        }
        "agy" => dirs.push(local.join("agy/bin")),
        _ => {}
    }
    let file = format!("{name}.exe");
    dirs.into_iter().map(move |dir| dir.join(&file))
}

impl Program {
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.path);
        command
            .env_clear()
            .env("USERPROFILE", &self.home)
            .env("HOME", &self.home);
        for key in [
            "SystemRoot",
            "APPDATA",
            "LOCALAPPDATA",
            "TEMP",
            "TMP",
            "PATH",
            "USERNAME",
            "COMSPEC",
            "PATHEXT",
        ] {
            if let Some(value) = env::var_os(key) {
                command.env(key, value);
            }
        }
        command
    }

    pub fn command_without(&self, hidden: &[PathBuf]) -> Result<Command> {
        for file in hidden {
            ensure!(
                !file.try_exists()?,
                "This evaluation requires file isolation unavailable on Windows"
            );
        }
        Ok(self.command())
    }
}

/// The folder of an app from the Store. Nobody can list the folder that it is in, so Windows has to
/// say where it is.
fn package(family: &str) -> Option<PathBuf> {
    let family: Vec<u16> = family.encode_utf16().chain([0]).collect();
    let (mut count, mut length) = (0, 0);
    let none = ptr::null_mut();
    // SAFETY: without buffers, the call only reports how large they have to be.
    let found = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            none,
            &mut length,
            ptr::null_mut(),
        )
    };
    if found != ERROR_INSUFFICIENT_BUFFER {
        return None;
    }
    let mut names = vec![ptr::null_mut(); count as usize];
    let mut text = vec![0; length as usize];
    // SAFETY: both buffers have the reported sizes. The names point into the text.
    let found = unsafe {
        let (names, text) = (names.as_mut_ptr(), text.as_mut_ptr());
        GetPackagesByPackageFamily(family.as_ptr(), &mut count, names, &mut length, text)
    };
    if found != ERROR_SUCCESS || count == 0 {
        return None;
    }
    let mut path = vec![0; 32_768];
    let mut length = path.len() as u32;
    // SAFETY: the call above wrote the first name, and the length is that of the buffer.
    let found = unsafe { GetPackagePathByFullName(names[0], &mut length, path.as_mut_ptr()) };
    // The length counts the zero at the end.
    (found == ERROR_SUCCESS).then(|| OsString::from_wide(&path[..length as usize - 1]).into())
}

/// Each client has a private, non-inheritable job. Closing our handle ends all remaining helpers.
pub(super) fn spawn(cmd: &mut Command) -> Result<(Child, impl Fn())> {
    // SAFETY: no security descriptor or name is supplied. A non-null result belongs to us.
    let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error().into());
    }
    let job = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: the information class matches the structure and its size, and the job stays open.
    if unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            ptr::from_ref(&info).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    let mut child = cmd.creation_flags(CREATE_NO_WINDOW).spawn()?;
    // SAFETY: both handles stay live until the call returns.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
        let error = io::Error::last_os_error();
        let _ = child.kill();
        let _ = child.wait();
        return Err(error.into());
    }
    let end = move || {
        // SAFETY: this closure owns the sole handle to this client's private job.
        unsafe {
            TerminateJobObject(job.as_raw_handle(), 1);
        }
    };
    Ok((child, end))
}
