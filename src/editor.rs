//! Native, multiline editor for the custom CPU fan curve.

use std::cell::Cell;
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{COLOR_WINDOW, DEFAULT_GUI_FONT, GetStockObject};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::EM_SETSEL;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, SetFocus, VK_A, VK_CONTROL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::curve::Point;
use crate::hardware::wide;
use crate::settings::{format_points, parse_points};

const CLASS: &str = "padfan-custom-curve";
const SAVE: usize = IDOK as usize;
const CANCEL: usize = IDCANCEL as usize;

thread_local! {
    // The window procedure and the tray message loop run on the same thread.
    static SAVE_REQUESTED: Cell<bool> = const { Cell::new(false) };
}

fn set_visible(hwnd: HWND, visible: bool) -> io::Result<()> {
    // ShowWindow's first call can inherit a launcher's hidden window state.
    // SetWindowPos changes visibility explicitly when the user opens or closes the editor.
    let flag = if visible {
        SWP_SHOWWINDOW
    } else {
        SWP_HIDEWINDOW
    };
    // SAFETY: hwnd belongs to the editor, and its position and size are unchanged.
    if unsafe {
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | flag,
        )
    } == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_COMMAND && (wparam >> 16) & 0xffff == BN_CLICKED as usize {
        match wparam & 0xffff {
            SAVE => {
                SAVE_REQUESTED.set(true);
                return 0;
            }
            CANCEL => {
                SAVE_REQUESTED.set(false);
                let _ = set_visible(hwnd, false);
                return 0;
            }
            _ => {}
        }
    }
    if message == WM_CLOSE {
        SAVE_REQUESTED.set(false);
        let _ = set_visible(hwnd, false);
        return 0;
    }
    // SAFETY: pass all unhandled messages through unchanged.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Owns the native custom-curve window and its controls on the tray thread.
pub(crate) struct Editor {
    window: HWND,
    input: HWND,
    instance: HINSTANCE,
}

impl Editor {
    /// Creates the editor and its child controls on the tray thread.
    ///
    /// # Returns
    ///
    /// The editor with its window hidden.
    ///
    /// # Errors
    ///
    /// Returns a Windows error if the executable module cannot be obtained or
    /// the window class, window dimensions or controls cannot be set up.
    pub(crate) fn new() -> io::Result<Self> {
        let class = wide(CLASS);
        // SAFETY: a null module name identifies this executable.
        let instance = unsafe { GetModuleHandleW(null()) };
        if instance.is_null() {
            return Err(io::Error::last_os_error());
        }
        let definition = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            // SAFETY: IDC_ARROW is a predefined shared system cursor.
            hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
            hbrBackground: (COLOR_WINDOW + 1) as _,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        // SAFETY: the class definition and class name are live during registration.
        if unsafe { RegisterClassW(&definition) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let ex_style = WS_EX_TOOLWINDOW;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 450,
            bottom: 330,
        };
        // SAFETY: rect is writable; both style values match the upcoming window.
        if unsafe { AdjustWindowRectEx(&mut rect, style, 0, ex_style) } == 0 {
            let error = io::Error::last_os_error();
            unsafe { UnregisterClassW(class.as_ptr(), instance) };
            return Err(error);
        }
        // SAFETY: the registered class, strings, and instance are valid.
        let window = unsafe {
            CreateWindowExW(
                ex_style,
                class.as_ptr(),
                wide("padfan – Edit custom curve").as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                rect.right - rect.left,
                rect.bottom - rect.top,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if window.is_null() {
            let error = io::Error::last_os_error();
            unsafe { UnregisterClassW(class.as_ptr(), instance) };
            return Err(error);
        }
        let mut editor = Self {
            window,
            input: null_mut(),
            instance,
        };
        editor.child(
            "STATIC",
            "Enter one CPU temperature (°C):RPM point per line.",
            0,
            0,
            [12, 12, 426, 24],
        )?;
        editor.input = editor.child(
            "EDIT",
            "",
            WS_BORDER
                | WS_TABSTOP
                | WS_VSCROLL
                | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
            0,
            [12, 44, 426, 225],
        )?;
        editor.child(
            "BUTTON",
            "Save",
            WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            SAVE,
            [256, 286, 86, 30],
        )?;
        editor.child("BUTTON", "Cancel", WS_TABSTOP, CANCEL, [352, 286, 86, 30])?;
        Ok(editor)
    }

    fn child(
        &self,
        class: &str,
        text: &str,
        style: WINDOW_STYLE,
        id: usize,
        [x, y, width, height]: [i32; 4],
    ) -> io::Result<HWND> {
        // SAFETY: the parent owns this child; the ID is a control identifier.
        let child = unsafe {
            CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                x,
                y,
                width,
                height,
                self.window,
                id as HMENU,
                self.instance,
                null(),
            )
        };
        if child.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the shared stock font remains valid for the child's lifetime.
        unsafe {
            SendMessageW(
                child,
                WM_SETFONT,
                GetStockObject(DEFAULT_GUI_FONT) as usize,
                1,
            );
        }
        Ok(child)
    }

    /// Opens the editor with the saved `points`, preserving edits if already open.
    ///
    /// # Returns
    ///
    /// `Ok(())` once the editor is visible and foreground focus has been requested.
    ///
    /// # Errors
    ///
    /// Returns a Windows error if the edit control cannot be populated or the
    /// window cannot be made visible.
    pub(crate) fn show(&self, points: &[Point]) -> io::Result<()> {
        // SAFETY: both handles are owned by this editor on the current thread.
        unsafe {
            if IsWindowVisible(self.window) == 0 {
                SAVE_REQUESTED.set(false);
                let text = format_points(points)
                    .replace("\r\n", "\n")
                    .replace('\n', "\r\n");
                if SetWindowTextW(self.input, wide(&text).as_ptr()) == 0 {
                    return Err(io::Error::last_os_error());
                }
                set_visible(self.window, true)?;
            }
            SetForegroundWindow(self.window);
            SetFocus(self.input);
        }
        Ok(())
    }

    /// Offers `message` to the visible editor for Ctrl+A selection and keyboard
    /// navigation before normal message dispatch.
    ///
    /// # Returns
    ///
    /// `true` if the editor handled the message, or `false` otherwise.
    pub(crate) fn handle_message(&self, message: &MSG) -> bool {
        // SAFETY: the editor and current message remain valid throughout this call.
        unsafe {
            if IsWindowVisible(self.window) == 0 {
                return false;
            }
            if message.message == WM_KEYDOWN
                && message.wParam == usize::from(VK_A)
                && message.hwnd == self.input
                && GetFocus() == self.input
                && GetKeyState(i32::from(VK_CONTROL)) < 0
            {
                SendMessageW(self.input, EM_SETSEL, 0, -1);
                return true;
            }
            IsDialogMessageW(self.window, message) != 0
        }
    }

    /// Consumes a pending Save request and parses the editor contents.
    ///
    /// # Returns
    ///
    /// `None` if Save was not requested, or `Some` containing the validated points
    /// or an error message from UTF-16 decoding or curve validation.
    ///
    /// # Panics
    ///
    /// Slicing the text buffer relies on Win32 reporting a copied length within
    /// the supplied buffer, which `GetWindowTextW` guarantees for the edit control.
    pub(crate) fn take_points(&self) -> Option<Result<Vec<Point>, String>> {
        if !SAVE_REQUESTED.replace(false) {
            return None;
        }
        // SAFETY: input is a live edit control; reserve its text plus NUL terminator.
        let text = unsafe {
            let len = GetWindowTextLengthW(self.input);
            let mut text = vec![0u16; len as usize + 1];
            let copied = GetWindowTextW(self.input, text.as_mut_ptr(), text.len() as i32);
            String::from_utf16(&text[..copied as usize]).map_err(|error| error.to_string())
        };
        Some(text.and_then(|text| parse_points(&text)))
    }

    /// Hides the editor after a successful save.
    pub(crate) fn hide(&self) {
        let _ = set_visible(self.window, false);
    }

    /// Displays an error and leaves the editor open for corrections.
    pub(crate) fn error(&self, error: &str) {
        // SAFETY: valid parent and NUL-terminated strings.
        unsafe {
            MessageBoxW(
                self.window,
                wide(error).as_ptr(),
                wide("padfan").as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        // SAFETY: destroy the parent and its children before unregistering the class.
        unsafe {
            DestroyWindow(self.window);
            UnregisterClassW(wide(CLASS).as_ptr(), self.instance);
        }
    }
}
