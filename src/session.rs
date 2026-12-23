//! Process ownership, quiet launch, and a cooperative stop event.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Console::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND,
};

use crate::hardware::wide;

const STOP_EVENT: &str = r"Local\padfan-stop";
static INTERRUPTED: AtomicBool = AtomicBool::new(false);
static RESUMED: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn power_changed(
    _: *const std::ffi::c_void,
    kind: u32,
    _: *const std::ffi::c_void,
) -> u32 {
    if kind == PBT_APMRESUMEAUTOMATIC || kind == PBT_APMRESUMESUSPEND {
        RESUMED.store(true, Ordering::Relaxed);
    }
    0
}

/// Owns a windowless Windows suspend/resume notification subscription.
pub(crate) struct ResumeNotification {
    registration: HPOWERNOTIFY,
    _parameters: Box<DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS>,
}

impl ResumeNotification {
    /// Subscribes for explicit power notifications, returning registration errors.
    pub(crate) fn listen() -> io::Result<Self> {
        let parameters = Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(power_changed),
            Context: std::ptr::null_mut(),
        });
        let mut registration = std::ptr::null_mut();
        // SAFETY: boxed parameters stay at a stable address until unregistration;
        // the callback touches only a static atomic and uses no context pointer.
        let status = unsafe {
            PowerRegisterSuspendResumeNotification(
                DEVICE_NOTIFY_CALLBACK,
                (&*parameters as *const DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS)
                    .cast_mut()
                    .cast(),
                &mut registration,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        Ok(Self {
            registration: registration as HPOWERNOTIFY,
            _parameters: parameters,
        })
    }

    /// Consumes a pending resume so the control loop reopens and reapplies once.
    pub(crate) fn take_resume(&self) -> bool {
        RESUMED.swap(false, Ordering::Relaxed)
    }
}

impl Drop for ResumeNotification {
    fn drop(&mut self) {
        // SAFETY: the registration is owned here and parameters are still alive.
        unsafe { PowerUnregisterSuspendResumeNotification(self.registration) };
    }
}

unsafe extern "system" fn interrupt(kind: u32) -> i32 {
    if kind == CTRL_C_EVENT || kind == CTRL_BREAK_EVENT || kind == CTRL_CLOSE_EVENT {
        INTERRUPTED.store(true, Ordering::Relaxed);
        1
    } else {
        0
    }
}

/// Attaches to the invoking terminal unless quiet; allocates no new window.
pub(crate) fn console(quiet: bool) {
    if !quiet {
        // SAFETY: attaches only this process to its parent's existing console.
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

fn handle(raw: HANDLE) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw == INVALID_HANDLE_VALUE {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: each caller passes a newly created, uniquely owned handle.
        Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
    }
}

/// Holds exclusive padfan ownership for inspection, testing, or control.
pub(crate) struct Session {
    _mutex: OwnedHandle,
    stop: OwnedHandle,
}

impl Session {
    /// Refuses duplicate padfan and known competing pad controllers.
    /// Returns OS errors or AlreadyExists while a controller is active.
    pub(crate) fn acquire() -> io::Result<Self> {
        // SAFETY: NUL-terminated name and default user security.
        let raw = unsafe { CreateMutexW(null(), 0, wide(r"Local\padfan-controller").as_ptr()) };
        let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let mutex = handle(raw)?;
        if exists {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "padfan is already running",
            ));
        }
        check_controllers()?;
        let stop = handle(unsafe { CreateEventW(null(), 1, 0, wide(STOP_EVENT).as_ptr()) })?;
        // SAFETY: callback uses a static atomic and stays valid for process lifetime.
        if unsafe { SetConsoleCtrlHandler(Some(interrupt), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            _mutex: mutex,
            stop,
        })
    }

    /// Waits up to `milliseconds`; true means stop or Ctrl+C. Returns OS errors.
    pub(crate) fn stopped(&self, milliseconds: u32) -> io::Result<bool> {
        if INTERRUPTED.load(Ordering::Relaxed) {
            return Ok(true);
        }
        // SAFETY: self owns the event throughout the wait.
        match unsafe { WaitForSingleObject(self.stop.as_raw_handle(), milliseconds) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(INTERRUPTED.load(Ordering::Relaxed)),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

/// Signals same-session padfan; returns OS errors if absent or inaccessible.
pub(crate) fn stop() -> io::Result<()> {
    // SAFETY: NUL-terminated event name, uniquely owned handle, synchronous signal.
    let event = handle(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, wide(STOP_EVENT).as_ptr()) })?;
    if unsafe { SetEvent(event.as_raw_handle()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Refuses known Synapse/FanControl/OpenBlade/R-Helper processes without stopping them.
/// Returns OS errors when enumeration fails, or AlreadyExists for a competitor.
pub(crate) fn check_controllers() -> io::Result<()> {
    // SAFETY: owned snapshot; structure carries its ABI size.
    let snapshot = handle(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) })?;
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) } == 0 {
        return Err(io::Error::last_os_error());
    }
    loop {
        let length = entry
            .szExeFile
            .iter()
            .position(|&ch| ch == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..length]).to_ascii_lowercase();
        if name.contains("synapse")
            || name == "fancontrol.exe"
            || name.starts_with("openblade")
            || name.starts_with("r-helper")
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("close competing controller: {name}"),
            ));
        }
        if unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) } == 0 {
            if unsafe { GetLastError() } != ERROR_NO_MORE_FILES {
                return Err(io::Error::last_os_error());
            }
            return Ok(());
        }
    }
}
