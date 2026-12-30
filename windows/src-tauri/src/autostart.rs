use agentsdash::{app::Paths, history::personal};

#[cfg(windows)]
mod win {
    use std::{env, ffi::OsStr, os::windows::ffi::OsStrExt, path::Path, ptr};
    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
            RegSetKeyValueW,
        },
    };

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE_NAME: &str = "agentsDash";
    const MAX_COMMAND: usize = 260;

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn command(path: &Path) -> Result<Vec<u16>, String> {
        let text = wide(&format!(r#""{}" --minimized"#, path.display()));
        if text.len() > MAX_COMMAND + 1 {
            return Err("Windows startup needs a shorter installation path.".into());
        }
        Ok(text)
    }

    /// This is the registration for this installation. Windows can still disable it in Startup Apps.
    pub fn is_enabled() -> Result<bool, String> {
        let (subkey, name) = (wide(RUN_KEY), wide(VALUE_NAME));
        let mut actual = [0u16; MAX_COMMAND + 1];
        let mut bytes = size_of_val(&actual) as u32;
        // SAFETY: both strings are terminated and the buffer size is given in bytes.
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                ptr::null_mut(),
                actual.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match result {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(false),
            ERROR_SUCCESS => {
                let expected = command(&env::current_exe().map_err(|e| e.to_string())?)?;
                Ok(actual.get(..bytes as usize / 2) == Some(expected.as_slice()))
            }
            _ => Err(format!(
                "Could not read the Windows startup setting (code {result})."
            )),
        }
    }

    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        let (subkey, name) = (wide(RUN_KEY), wide(VALUE_NAME));
        let result = if enabled {
            let data = command(&env::current_exe().map_err(|e| e.to_string())?)?;
            // RegSetKeyValue also creates a missing Run key in a fresh user profile.
            // SAFETY: names and command are terminated and remain alive for the call.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    subkey.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    data.as_ptr().cast(),
                    size_of_val(data.as_slice()) as u32,
                )
            }
        } else {
            // SAFETY: the terminated names refer only to this app's current-user registration.
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, subkey.as_ptr(), name.as_ptr()) }
        };
        match result {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND if !enabled => return Ok(()),
            ERROR_SUCCESS => {}
            _ => return Err(format!("Failed to update Windows startup (code {result}).")),
        }
        if is_enabled()? != enabled {
            return Err("Windows did not keep the requested startup setting.".into());
        }
        Ok(())
    }
}

/// Registers login autostart once on first launch of a non-isolated installed build.
/// Once initialized, disabling autostart in Settings stays disabled across restarts and upgrades.
pub fn ensure_default_on_first_run(paths: &Paths) {
    if cfg!(debug_assertions)
        || std::env::var_os("AGENTSDASH_STATE").is_some()
        || std::env::var_os("AGENTSDASH_HOME").is_some()
    {
        return;
    }
    // Never enable startup again if the user can already have made that choice on this computer.
    if !matches!(personal::startup_known(paths), Ok(false)) {
        return;
    }
    #[cfg(windows)]
    if let Err(error) = win::set_enabled(true).and_then(|_| decided(paths)) {
        eprintln!("Could not enable startup: {error}");
    }
}

#[cfg(windows)]
fn decided(paths: &Paths) -> Result<(), String> {
    personal::startup_decided(paths).map_err(|err| err.to_string())
}

pub fn is_enabled() -> Result<bool, String> {
    #[cfg(windows)]
    {
        win::is_enabled()
    }
    #[cfg(not(windows))]
    {
        Ok(false)
    }
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let paths = Paths::from_env().map_err(|err| err.to_string())?;
        win::set_enabled(enabled)?;
        decided(&paths)
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Ok(())
    }
}
