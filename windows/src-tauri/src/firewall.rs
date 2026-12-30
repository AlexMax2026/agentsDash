//! Lets other computers connect through Windows Firewall. One confirmation by Windows covers both steps: the rules
//! that the firewall keeps for this program go, because a blocking one wins over any other, and one narrow rule
//! takes their place. Only the netsh of Windows runs with administrator rights.

use std::path::Path;

const RULE: &str = "agentsDash";
/// The ports of src/app/link/serve.rs, for the local network and the addresses of Tailscale. Home networks are often
/// marked as public, so the rule holds on every kind of network.
const SCOPE: &str =
    "protocol=TCP localport=17460-17475 remoteip=LocalSubnet,100.64.0.0/10 profile=any";
const ELSEWHERE: &str =
    "Allow agentsDash in Windows Security under Firewall & network protection instead.";

/// One netsh command per line. A single run of netsh takes either one command or a file with several.
fn script(program: &Path) -> Result<String, String> {
    // A Windows path has neither quotes nor line breaks, but the firewall replaces %variables%, and it is not
    // documented which characters netsh reads from a file.
    let path = program
        .to_str()
        .filter(|path| {
            path.chars()
                .all(|c| matches!(c, ' '..='~') && !matches!(c, '"' | '%'))
        })
        .ok_or_else(|| {
            format!("The installation path has characters that cannot be passed on. {ELSEWHERE}")
        })?;
    Ok(format!(
        "advfirewall firewall delete rule name=all program=\"{path}\"\r\n\
         advfirewall firewall add rule name={RULE} dir=in action=allow program=\"{path}\" {SCOPE}\r\n"
    ))
}

fn arguments(script: &Path) -> String {
    format!("-f \"{}\"", script.display())
}

/// Returns false when the user declines the request of Windows. Nothing has changed then.
pub fn allow(owner: isize) -> Result<bool, String> {
    #[cfg(windows)]
    {
        win::allow(owner)
    }
    #[cfg(not(windows))]
    {
        let _ = owner;
        Err("Only Windows has this firewall.".into())
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::{
        env,
        ffi::{OsStr, OsString},
        fs::OpenOptions,
        io::{self, Read, Write},
        os::windows::{
            ffi::{OsStrExt, OsStringExt},
            fs::OpenOptionsExt,
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
            process::CommandExt,
        },
        path::PathBuf,
        process::Command,
        ptr,
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_CANCELLED, WAIT_OBJECT_0},
        Storage::FileSystem::FILE_SHARE_READ,
        System::{
            Com::{
                COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
            },
            SystemInformation::GetSystemDirectoryW,
            Threading::{CREATE_NO_WINDOW, WaitForSingleObject},
        },
        UI::{
            Shell::{
                SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_HIDE,
        },
    };

    const PATIENCE_MS: u32 = 30_000;

    fn wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain(Some(0)).collect()
    }

    /// Not from PATH, where another program could take its place.
    fn netsh() -> Result<PathBuf, String> {
        let mut folder = [0u16; 260];
        // SAFETY: the size is that of the buffer.
        let length = unsafe { GetSystemDirectoryW(folder.as_mut_ptr(), folder.len() as u32) };
        folder
            .get(..length as usize)
            .filter(|name| !name.is_empty())
            .map(|name| PathBuf::from(OsString::from_wide(name)).join("netsh.exe"))
            .ok_or_else(|| "Could not find the Windows system folder.".into())
    }

    pub fn allow(owner: isize) -> Result<bool, String> {
        let text = script(&env::current_exe().map_err(|e| e.to_string())?)?;
        let netsh = netsh()?;
        let mut file = tempfile::Builder::new()
            .prefix("agentsdash-firewall-")
            .tempfile()
            .map_err(|e| e.to_string())?;
        file.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        let path = file.into_temp_path();
        // While this is open, no other program can change or replace what is about to run as administrator.
        let mut held = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .map_err(|e| e.to_string())?;
        let mut kept = String::new();
        held.read_to_string(&mut kept).map_err(|e| e.to_string())?;
        if kept != text {
            return Err("Another program changed the request to Windows Firewall.".into());
        }
        if !run_as_administrator(&netsh, &arguments(&path), owner)? {
            return Ok(false);
        }
        // netsh does not say which line of a file failed. Reading a rule needs no rights.
        let found = Command::new(&netsh)
            .args(["advfirewall", "firewall", "show", "rule"])
            .arg(format!("name={RULE}"))
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| e.to_string())?;
        if found.status.success() {
            Ok(true)
        } else {
            Err(format!(
                "Windows Firewall did not take the change. {ELSEWHERE}"
            ))
        }
    }

    fn run_as_administrator(program: &Path, arguments: &str, owner: isize) -> Result<bool, String> {
        struct Com(bool);
        impl Drop for Com {
            fn drop(&mut self) {
                if self.0 {
                    // SAFETY: balances the successful call on this thread.
                    unsafe { CoUninitialize() }
                }
            }
        }
        // SAFETY: the shell needs COM on the calling thread. A thread that already has another kind keeps it.
        let _com = Com(unsafe {
            CoInitializeEx(
                ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        } >= 0);
        let (verb, file, parameters) = (
            wide(OsStr::new("runas")),
            wide(program.as_os_str()),
            wide(OsStr::new(arguments)),
        );
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            hwnd: owner as _,
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            lpParameters: parameters.as_ptr(),
            nShow: SW_HIDE,
            ..Default::default()
        };
        // SAFETY: the strings are terminated and outlive the call, and the size is that of the structure.
        if unsafe { ShellExecuteExW(&mut info) } == 0 {
            let error = io::Error::last_os_error();
            return match error.raw_os_error() {
                Some(code) if code as u32 == ERROR_CANCELLED => Ok(false),
                _ => Err(format!("Windows could not start netsh: {error}")),
            };
        }
        if info.hProcess.is_null() {
            return Err("Windows did not start netsh.".into());
        }
        // SAFETY: the mask above asks for a process handle that the caller closes.
        let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess) };
        // SAFETY: the handle stays open for the call.
        if unsafe { WaitForSingleObject(process.as_raw_handle(), PATIENCE_MS) } != WAIT_OBJECT_0 {
            return Err("Windows Firewall did not answer in time.".into());
        }
        Ok(true)
    }
}
