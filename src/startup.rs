//! Launching the tray app when the current user signs in.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_Startup, SHGetKnownFolderPath};

use crate::hardware::wide;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "padfan";

/// Locates the Startup-folder shortcut that padfan 0.1.0's instructions created.
fn shortcut() -> io::Result<PathBuf> {
    let mut path = null_mut();
    // SAFETY: a known folder ID, no access token, and a writable output pointer.
    let status = unsafe { SHGetKnownFolderPath(&FOLDERID_Startup, 0, null_mut(), &mut path) };
    let folder = if status == 0 {
        // SAFETY: on success, path is a NUL-terminated string.
        unsafe {
            let length = (0..).take_while(|&index| *path.add(index) != 0).count();
            Ok(OsString::from_wide(std::slice::from_raw_parts(
                path, length,
            )))
        }
    } else {
        Err(io::Error::from_raw_os_error(status))
    };
    // SAFETY: the caller frees this buffer whether or not the call succeeded.
    unsafe { CoTaskMemFree(path.cast()) };
    Ok(PathBuf::from(folder?).join("padfan.lnk"))
}

fn registered() -> io::Result<bool> {
    // SAFETY: NUL-terminated names; null outputs only query the value's presence.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            wide(VALUE).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    match status {
        ERROR_SUCCESS => Ok(true),
        ERROR_FILE_NOT_FOUND => Ok(false),
        error => Err(io::Error::from_raw_os_error(error as i32)),
    }
}

/// Checks whether padfan is set to launch at sign-in.
///
/// # Returns
///
/// `true` if either the per-user Run entry or the Startup shortcut exists.
///
/// # Errors
///
/// Returns the OS error if the registry or Startup folder cannot be queried.
pub(crate) fn enabled() -> io::Result<bool> {
    Ok(registered()? || shortcut()?.try_exists()?)
}

/// Builds the command that starts this executable with the same settings file.
fn command(executable: &Path, config: Option<&Path>) -> io::Result<Vec<u16>> {
    // Windows paths cannot contain quotation marks.
    let mut command = OsString::from("\"");
    command.push(executable);
    command.push("\"");
    if let Some(config) = config {
        // Sign-in starts programs in another working directory.
        command.push(" --config \"");
        command.push(std::path::absolute(config)?);
        command.push("\"");
    }
    Ok(command.encode_wide().chain(Some(0)).collect())
}

/// Turns launch at sign-in on or off for the current user.
///
/// An existing Startup shortcut already counts as on, so enabling never adds a
/// second launch. Disabling removes both the Run entry and the shortcut.
///
/// # Arguments
///
/// * `enable` - Whether padfan should start at sign-in.
/// * `config` - The settings file chosen with `--config`, if any, which the launch
///   at sign-in then uses too.
///
/// # Returns
///
/// `Ok(())` when the requested state is in place.
///
/// # Errors
///
/// Returns the OS error if the executable or settings path cannot be resolved, or
/// if the registry or Startup shortcut cannot be queried or changed.
pub(crate) fn set(enable: bool, config: Option<&Path>) -> io::Result<()> {
    if enable {
        if enabled()? {
            return Ok(());
        }
        let command = command(&std::env::current_exe()?, config)?;
        // SAFETY: names are NUL-terminated; the data length is its exact byte count.
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(RUN_KEY).as_ptr(),
                wide(VALUE).as_ptr(),
                REG_SZ,
                command.as_ptr().cast(),
                size_of_val(command.as_slice()) as u32,
            )
        };
        return match status {
            ERROR_SUCCESS => Ok(()),
            error => Err(io::Error::from_raw_os_error(error as i32)),
        };
    }
    // SAFETY: both names are NUL-terminated.
    let status = unsafe {
        RegDeleteKeyValueW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            wide(VALUE).as_ptr(),
        )
    };
    if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    match std::fs::remove_file(shortcut()?) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli;
    use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

    /// Splits a command line the way Windows does for the program it starts.
    fn arguments(command: &[u16]) -> Vec<String> {
        let mut count = 0;
        // SAFETY: the command is NUL-terminated. Windows returns `count` NUL-terminated
        // strings, which stay valid here because the block is never freed.
        unsafe {
            let list = CommandLineToArgvW(command.as_ptr(), &mut count);
            (0..count as usize)
                .map(|index| {
                    let argument = *list.add(index);
                    let length = (0..).take_while(|&end| *argument.add(end) != 0).count();
                    String::from_utf16(std::slice::from_raw_parts(argument, length)).unwrap()
                })
                .collect()
        }
    }

    #[test]
    fn sign_in_starts_the_same_program_with_the_same_settings_file() {
        let executable = Path::new(r"C:\Program Files\padfan\padfan.exe");
        let relative = Path::new(r"my settings\fan curve.txt");
        let expected = std::env::current_dir().unwrap().join(relative);
        for (config, expected) in [(None, None), (Some(relative), Some(expected))] {
            let arguments = arguments(&command(executable, config).unwrap());
            assert_eq!(Path::new(&arguments[0]), executable);
            let options = cli::parse(&arguments[1..]).unwrap();
            assert_eq!(options.command, cli::Command::Tray { curve: None });
            assert_eq!(options.config, expected);
        }
    }
}
