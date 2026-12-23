//! Windows handles and the only device I/O used by padfan.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::thread;
use std::time::Duration;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::DeviceIoControl;

use crate::protocol::{self, Report};

/// Encodes text as a NUL-terminated Windows UTF-16 string.
///
/// # Returns
///
/// The UTF-16 code units followed by a zero terminator.
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Takes ownership of a Win32 handle, returning the last OS error if invalid.
fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: this function receives a newly created, uniquely owned handle.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }
}

fn open(path: &[u16], access: u32) -> io::Result<OwnedHandle> {
    // SAFETY: path is NUL terminated; no security attributes or overlapped I/O.
    owned(unsafe {
        CreateFileW(
            path.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    })
}

/// Read-only connection to the ASUS CPU temperature interface.
pub(crate) struct Cpu(OwnedHandle);

impl Cpu {
    /// Opens the existing ASUS interface for reads.
    ///
    /// # Returns
    ///
    /// A CPU sensor handle opened for shared read access.
    ///
    /// # Errors
    ///
    /// Returns an error naming the ASUS driver and OS cause if it cannot be opened.
    pub(crate) fn open() -> io::Result<Self> {
        open(&wide(r"\\.\ATKACPI"), GENERIC_READ)
            .map(Self)
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("ASUS System Control Interface driver unavailable: {error}"),
                )
            })
    }

    /// Reads ASUS CPU degrees Celsius; rejects missing or implausible readings.
    ///
    /// # Returns
    ///
    /// The reported CPU temperature in whole degrees Celsius, from 1 to 125.
    ///
    /// # Errors
    ///
    /// Returns the OS error if the driver request fails, or `InvalidData` if the
    /// response is too short or the temperature is outside the accepted range.
    ///
    /// # Panics
    ///
    /// The four-byte conversion always succeeds because the output buffer has
    /// exactly 16 bytes. The temperature range check also prevents underflow.
    pub(crate) fn temperature(&self) -> io::Result<i32> {
        let words = [0x53545344u32, 8, 0x00120094, 0];
        let input: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        let mut output = [0u8; 16];
        let mut returned = 0;
        // SAFETY: both buffers have the exact 16-byte lengths passed to the driver.
        if unsafe {
            DeviceIoControl(
                self.0.as_raw_handle(),
                0x0022240c,
                input.as_ptr().cast(),
                16,
                output.as_mut_ptr().cast(),
                16,
                &mut returned,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let value = i32::from_le_bytes(output[..4].try_into().unwrap());
        if returned < 4 || !(65537..=65661).contains(&value) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid ASUS temperature",
            ));
        }
        Ok(value - 65536)
    }
}

/// Connection to the cooling pad's feature-report HID collection.
pub(crate) struct Pad(OwnedHandle);

impl Pad {
    /// Sends a nonzero demand in 50-RPM steps up to 2700 RPM and checks its echo.
    ///
    /// `rpm` specifies the requested speed in revolutions per minute.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the controller acknowledges the requested demand.
    ///
    /// # Errors
    ///
    /// Returns `InvalidInput` if `rpm` is outside 50–2700 or is not a multiple of
    /// 50, or an I/O or protocol error if the exchange or echo validation fails.
    ///
    /// # Panics
    ///
    /// The fixed divisor is nonzero, and the validated demand divided by 50
    /// always fits in the one-byte payload field.
    pub(crate) fn demand(&mut self, rpm: u16) -> io::Result<()> {
        if !(50..=2700).contains(&rpm) || !rpm.is_multiple_of(50) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "demand must be 50..=2700 RPM in steps of 50",
            ));
        }
        let payload = [1, 5, (rpm / 50) as u8];
        if self.exchange(protocol::request(false, 0x0d, 1, payload))? != payload {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected demand echo",
            ));
        }
        Ok(())
    }

    /// Reads brightness, sets zero only if needed using pad-specific command
    /// `0F/04`, then verifies readback.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the pad's reported brightness is zero.
    ///
    /// # Errors
    ///
    /// Returns an I/O or protocol error if a query or command fails, or
    /// `InvalidData` if the controller does not confirm brightness is zero.
    pub(crate) fn dark(&mut self) -> io::Result<()> {
        if self.brightness()? != 0 {
            let payload = self.exchange(protocol::request(true, 0x0f, 4, [1, 0, 0]))?;
            if payload != [1, 0, 0] || self.brightness()? != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "brightness off was not confirmed",
                ));
            }
        }
        Ok(())
    }

    /// Opens only the pad's MI_00 consumer collection with 91 feature bytes.
    ///
    /// # Returns
    ///
    /// A pad handle opened for shared read and write access.
    ///
    /// # Errors
    ///
    /// Returns `NotFound` if no accessible collection with the required
    /// capabilities can be identified, an enumeration error if listing HID
    /// interfaces fails, or an OS error if reopening a matching collection fails.
    pub(crate) fn open() -> io::Result<Self> {
        let mut guid = windows_sys::core::GUID::default();
        let mut length = 0;
        // SAFETY: outputs are valid, and the filter is absent (all present HID paths).
        unsafe { HidD_GetHidGuid(&mut guid) };
        let result = unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &mut length,
                &guid,
                null(),
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if result != CR_SUCCESS {
            return Err(io::Error::other(format!(
                "HID enumeration size: {result:#x}"
            )));
        }
        let mut paths = vec![0u16; length as usize];
        // SAFETY: paths has the length returned by the configuration manager.
        let result = unsafe {
            CM_Get_Device_Interface_ListW(
                &guid,
                null(),
                paths.as_mut_ptr(),
                length,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if result != CR_SUCCESS {
            return Err(io::Error::other(format!("HID enumeration: {result:#x}")));
        }
        for path in paths.split(|&ch| ch == 0).filter(|path| !path.is_empty()) {
            let text = String::from_utf16_lossy(path).to_ascii_lowercase();
            if !text.contains("vid_1532&pid_0f43&mi_00") {
                continue;
            }
            // Query collection capabilities without requesting input-device access.
            let path: Vec<u16> = path.iter().copied().chain(Some(0)).collect();
            let Ok(handle) = open(&path, 0) else { continue };
            let mut data = 0;
            // SAFETY: valid HID handle and out pointer; the preparsed data is freed below.
            if !unsafe { HidD_GetPreparsedData(handle.as_raw_handle(), &mut data) } {
                continue;
            }
            let mut caps = HIDP_CAPS::default();
            // SAFETY: data came from HidD_GetPreparsedData, caps is writable.
            let status = unsafe { HidP_GetCaps(data, &mut caps) };
            unsafe { HidD_FreePreparsedData(data) };
            if status == HIDP_STATUS_SUCCESS
                && caps.UsagePage == 0x0c
                && caps.Usage == 1
                && caps.InputReportByteLength == 0
                && caps.OutputReportByteLength == 0
                && caps.FeatureReportByteLength == 91
            {
                return open(&path, GENERIC_READ | GENERIC_WRITE).map(Self);
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "cooling pad not found; check its USB connection",
        ))
    }

    /// Serializes a SetFeature/GetFeature pair and validates the response envelope.
    fn exchange(&mut self, request: Report) -> io::Result<Vec<u8>> {
        let mut sent = request;
        // SAFETY: HID feature buffers remain live for the synchronous calls.
        if !unsafe { HidD_SetFeature(self.0.as_raw_handle(), sent.as_mut_ptr().cast(), 91) } {
            return Err(io::Error::last_os_error());
        }
        thread::sleep(Duration::from_millis(40));
        let mut received = [0u8; 91];
        if !unsafe { HidD_GetFeature(self.0.as_raw_handle(), received.as_mut_ptr().cast(), 91) } {
            return Err(io::Error::last_os_error());
        }
        protocol::reply(&request, &received).map(<[u8]>::to_vec)
    }

    /// Reads controller ramping feedback.
    ///
    /// # Returns
    ///
    /// The controller's reported speed in RPM, which may differ from the demand
    /// while the fan is settling.
    ///
    /// # Errors
    ///
    /// Returns an I/O or protocol error if the query fails or the speed payload
    /// is malformed.
    pub(crate) fn speed(&mut self) -> io::Result<u16> {
        let payload = self.exchange(protocol::request(false, 0x0d, 0x81, [1, 5, 0]))?;
        match payload.as_slice() {
            [1, 5, raw] => Ok(u16::from(*raw) * 50),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected speed payload",
            )),
        }
    }

    /// Reads current brightness.
    ///
    /// # Returns
    ///
    /// The raw brightness byte reported by the controller, where zero means off.
    ///
    /// # Errors
    ///
    /// Returns an I/O or protocol error if the query fails or the brightness
    /// payload is malformed.
    pub(crate) fn brightness(&mut self) -> io::Result<u8> {
        let payload = self.exchange(protocol::request(true, 0x0f, 0x84, [1, 0, 0]))?;
        match payload.as_slice() {
            [1, 0 | 5, value] => Ok(*value),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected brightness payload",
            )),
        }
    }

    /// Reads saved firmware/software preset records without changing ownership.
    ///
    /// # Returns
    ///
    /// The two raw preset payloads in firmware, then software order.
    ///
    /// # Errors
    ///
    /// Returns an I/O or protocol error if either query fails, or `InvalidData`
    /// if a payload has an unexpected length or preset record index.
    ///
    /// # Panics
    ///
    /// The payload length check precedes indexing its first byte. Record indices
    /// come from the fixed range `0..=1`, so they always fit the two-element array.
    pub(crate) fn presets(&mut self) -> io::Result<[Vec<u8>; 2]> {
        let mut records = [Vec::new(), Vec::new()];
        for index in 0..=1 {
            let payload = self.exchange(protocol::request(false, 0x0d, 0x90, [index, 0, 0]))?;
            if !(2..=3).contains(&payload.len()) || payload[0] != index {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "unexpected preset payload",
                ));
            }
            records[index as usize] = payload;
        }
        Ok(records)
    }
}
