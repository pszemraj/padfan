//! Custom CPU fan curve editor: a draggable graph beside its exact values.

use std::cell::RefCell;
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{
    DC_BRUSH, DeleteObject, GetStockObject, HDC, SetBkColor, SetDCBrushColor, SetTextColor,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::EM_SETSEL;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_A, VK_CONTROL, VK_DELETE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::curve::Point;
use crate::graph::{Graph, Mark};
use crate::hardware::wide;
use crate::paint::{self, Align, Area, Canvas, Style, repaint};
use crate::settings::{format_points, parse_points};
use crate::theme;

const CLASS: &str = "padfan-custom-curve";
const SAVE: i32 = IDOK;
const CANCEL: i32 = IDCANCEL;
const INPUT: i32 = 100;

const STYLE: WINDOW_STYLE = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
const WIDTH: f32 = 684.0;
const HEIGHT: f32 = 412.0;
const GRAPH: Area = Area::new(16.0, 16.0, 484.0, 332.0);
const VALUES: Area = Area::new(512.0, 44.0, 156.0, 304.0);
const MESSAGE: Area = Area::new(18.0, 364.0, 440.0, 32.0);

struct State {
    /// The last valid curve; the text may currently be invalid.
    points: Vec<Point>,
    error: Option<String>,
    graph: Graph,
    selected: Option<usize>,
    dragging: bool,
    saving: bool,
}

thread_local! {
    // The window procedure and tray loop share one thread. Never hold this borrow
    // across a Win32 call that can send this window another message.
    static STATE: RefCell<State> = const {
        RefCell::new(State {
            points: Vec::new(),
            error: None,
            graph: Graph::empty(),
            selected: None,
            dragging: false,
            saving: false,
        })
    };
}

fn with<T>(change: impl FnOnce(&mut State) -> T) -> T {
    STATE.with_borrow_mut(change)
}

fn scale(window: HWND) -> f32 {
    // SAFETY: the window belongs to the calling thread.
    unsafe { GetDpiForWindow(window) as f32 / 96.0 }
}

fn item(window: HWND, id: i32) -> HWND {
    // SAFETY: the window belongs to the calling thread.
    unsafe { GetDlgItem(window, id) }
}

fn set_visible(window: HWND, visible: bool) -> io::Result<()> {
    // ShowWindow's first call can inherit a launcher's hidden window state.
    // SetWindowPos changes visibility explicitly when the user opens or closes the editor.
    let flag = if visible {
        SWP_SHOWWINDOW
    } else {
        SWP_HIDEWINDOW
    };
    // SAFETY: the window belongs to the editor, and its position and size are unchanged.
    if unsafe {
        SetWindowPos(
            window,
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

/// Sizes the window and its controls for its current monitor's scale.
fn layout(window: HWND) {
    let scale = scale(window);
    let pixels = |value: f32| (value * scale).round() as i32;
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: pixels(WIDTH),
        bottom: pixels(HEIGHT),
    };
    let font = paint::font(14.0, false, scale);
    // SAFETY: the window and controls belong to this thread. The old font is deleted
    // only after every control has switched to the new one.
    unsafe {
        AdjustWindowRectExForDpi(&mut frame, STYLE, 0, 0, GetDpiForWindow(window));
        SetWindowPos(
            window,
            null_mut(),
            0,
            0,
            frame.right - frame.left,
            frame.bottom - frame.top,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let previous = SendMessageW(item(window, INPUT), WM_GETFONT, 0, 0);
        for (id, [x, y, width, height]) in [
            (
                INPUT,
                [
                    VALUES.x + 10.0,
                    VALUES.y + 8.0,
                    VALUES.width - 18.0,
                    VALUES.height - 16.0,
                ],
            ),
            (SAVE, [476.0, 364.0, 92.0, 32.0]),
            (CANCEL, [576.0, 364.0, 92.0, 32.0]),
        ] {
            let control = item(window, id);
            SendMessageW(control, WM_SETFONT, font as usize, 1);
            MoveWindow(
                control,
                pixels(x),
                pixels(y),
                pixels(width),
                pixels(height),
                1,
            );
        }
        if previous != 0 {
            DeleteObject(previous as _);
        }
    }
    repaint(window);
}

fn restyle(window: HWND) {
    let palette = theme::palette();
    theme::style_frame(window, palette);
    for id in [INPUT, SAVE, CANCEL] {
        theme::style_control(item(window, id), palette);
        repaint(item(window, id));
    }
    repaint(window);
}

fn draw(window: HWND) {
    let mut client = RECT::default();
    // SAFETY: the output rectangle is writable.
    unsafe { GetClientRect(window, &mut client) };
    let palette = theme::palette();
    let frame = with(|state| {
        let scale = scale(window);
        let mut canvas = Canvas::new(client.right, client.bottom, scale, palette.window)?;
        canvas.round_rect(GRAPH, 8.0, palette.card);
        canvas.round_rect(VALUES, 8.0, palette.card);
        if !state.points.is_empty() {
            let mark = Mark::Handles(state.selected);
            state.graph.draw(&mut canvas, palette, &state.points, mark);
        }
        let style = Style {
            size: 12.0,
            bold: false,
            color: palette.muted,
            align: Align::Left,
        };
        let heading = Area::new(VALUES.x + 2.0, 16.0, VALUES.width, 22.0);
        canvas.text("Temperature (°C) : RPM", heading, style);
        match &state.error {
            Some(error) => canvas.text(
                error,
                MESSAGE,
                Style {
                    color: palette.warning,
                    bold: true,
                    ..style
                },
            ),
            None => canvas.text(
                "Drag points to adjust. Double-click to add, right-click to remove.",
                MESSAGE,
                style,
            ),
        }
        Some(canvas)
    });
    if let Some(canvas) = frame {
        canvas.present(window);
    } else {
        // SAFETY: a null rectangle marks the whole client area as painted.
        unsafe { windows_sys::Win32::Graphics::Gdi::ValidateRect(window, null()) };
    }
}

/// Validates the typed values and shows them on the graph.
fn read_text(window: HWND) {
    let input = item(window, INPUT);
    // SAFETY: input is a live edit control; the buffer includes the NUL terminator.
    let text = unsafe {
        let mut text = vec![0u16; GetWindowTextLengthW(input) as usize + 1];
        let copied = GetWindowTextW(input, text.as_mut_ptr(), text.len() as i32);
        String::from_utf16_lossy(&text[..copied as usize])
    };
    let valid = with(|state| {
        state.selected = None;
        match parse_points(&text) {
            Ok(points) => {
                state.graph = Graph::new(GRAPH, &points);
                state.points = points;
                state.error = None;
            }
            Err(error) => state.error = Some(error),
        }
        state.error.is_none()
    });
    // SAFETY: the Save button belongs to this window.
    unsafe { EnableWindow(item(window, SAVE), i32::from(valid)) };
    repaint(window);
}

/// Replaces the typed values with the graph's points.
fn write_text(window: HWND) -> io::Result<()> {
    let text = with(|state| {
        state.error = None;
        format_points(&state.points).replace('\n', "\r\n")
    });
    // Multiline edit controls send no EN_CHANGE for this, so it is not read back.
    // SAFETY: the edit control and NUL-terminated text are live for the call.
    let written = unsafe { SetWindowTextW(item(window, INPUT), wide(&text).as_ptr()) };
    let error = io::Error::last_os_error();
    // SAFETY: the Save button belongs to this window.
    unsafe { EnableWindow(item(window, SAVE), 1) };
    repaint(window);
    if written == 0 { Err(error) } else { Ok(()) }
}

/// Applies a graph edit, then updates the text if the edit changed the curve.
fn edit(window: HWND, change: impl FnOnce(&mut State)) {
    let changed = with(|state| {
        let before = state.points.clone();
        change(state);
        state.points != before
    });
    if changed {
        // The graph keeps the edit even if Windows cannot update the text.
        let _ = write_text(window);
    } else {
        repaint(window);
    }
}

fn remove(state: &mut State, index: usize) {
    if state.points.len() > 2 {
        state.points.remove(index);
        state.selected = None;
    }
}

fn mouse(window: HWND, message: u32, lparam: LPARAM) {
    let scale = scale(window);
    let x = f32::from(lparam as i16) / scale;
    let y = f32::from((lparam >> 16) as i16) / scale;
    match message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            // SAFETY: the window belongs to this thread.
            unsafe { SetFocus(window) };
            edit(window, |state| {
                state.selected = state.graph.hit(&state.points, x, y);
                if state.selected.is_none() && message == WM_LBUTTONDBLCLK {
                    state.selected = state.graph.insert(&mut state.points, x, y);
                }
                state.dragging = state.selected.is_some();
            });
            if with(|state| state.dragging) {
                // SAFETY: the window belongs to this thread.
                unsafe { SetCapture(window) };
            }
        }
        WM_MOUSEMOVE if with(|state| state.dragging) => edit(window, |state| {
            if let Some(index) = state.selected {
                state.graph.drag(&mut state.points, index, x, y);
            }
        }),
        WM_LBUTTONUP => {
            if with(|state| std::mem::take(&mut state.dragging)) {
                // SAFETY: this thread captured the mouse when dragging began.
                unsafe { ReleaseCapture() };
            }
        }
        WM_RBUTTONUP => edit(window, |state| {
            if let Some(index) = state.graph.hit(&state.points, x, y) {
                remove(state, index);
            }
        }),
        _ => {}
    }
}

fn close(window: HWND) {
    with(|state| {
        state.saving = false;
        state.dragging = false;
    });
    let _ = set_visible(window, false);
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_COMMAND => {
            let (id, notice) = ((wparam & 0xffff) as i32, (wparam >> 16) as u32);
            match (id, notice) {
                (SAVE, BN_CLICKED) => with(|state| state.saving = state.error.is_none()),
                (CANCEL, BN_CLICKED) => close(window),
                (INPUT, EN_CHANGE) => read_text(window),
                _ => {}
            }
        }
        WM_PAINT => draw(window),
        WM_ERASEBKGND => return 1,
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MOUSEMOVE | WM_LBUTTONUP | WM_RBUTTONUP => {
            mouse(window, message, lparam);
        }
        WM_CAPTURECHANGED => with(|state| state.dragging = false),
        WM_CTLCOLOREDIT | WM_CTLCOLORBTN => {
            let palette = theme::palette();
            let background = if message == WM_CTLCOLOREDIT {
                palette.card
            } else {
                palette.window
            };
            let dc = wparam as HDC;
            // SAFETY: Windows supplies the control's DC; the stock brush is never deleted.
            return unsafe {
                SetTextColor(dc, paint::colorref(palette.text));
                SetBkColor(dc, paint::colorref(background));
                SetDCBrushColor(dc, paint::colorref(background));
                GetStockObject(DC_BRUSH) as LRESULT
            };
        }
        WM_DPICHANGED => {
            // SAFETY: lparam points to the suggested window rectangle for this message.
            unsafe {
                let suggested = &*(lparam as *const RECT);
                SetWindowPos(
                    window,
                    null_mut(),
                    suggested.left,
                    suggested.top,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            layout(window);
        }
        WM_SETTINGCHANGE => {
            // This hidden top-level window also receives theme changes for the tray menu.
            theme::follow_system_menus();
            restyle(window);
        }
        WM_CLOSE => close(window),
        // SAFETY: pass all unhandled messages through unchanged.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

/// Owns the native custom-curve window and its controls on the tray thread.
pub(crate) struct Editor {
    window: HWND,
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
    /// the window class, window or controls cannot be set up.
    pub(crate) fn new() -> io::Result<Self> {
        let class = wide(CLASS);
        // SAFETY: a null module name identifies this executable.
        let instance = unsafe { GetModuleHandleW(null()) };
        if instance.is_null() {
            return Err(io::Error::last_os_error());
        }
        // build.rs embeds the application icon as resource 1.
        let icon = |metric| {
            // SAFETY: the resource belongs to this executable; shared icons are not freed.
            unsafe {
                let size = GetSystemMetrics(metric);
                LoadImageW(instance, 1 as _, IMAGE_ICON, size, size, LR_SHARED)
            }
        };
        let definition = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hIcon: icon(SM_CXICON),
            // SAFETY: IDC_ARROW is a predefined shared system cursor.
            hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        // SAFETY: the class definition and class name are live during registration.
        if unsafe { RegisterClassW(&definition) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the registered class, strings, and instance are valid.
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                wide("padfan – Edit custom curve").as_ptr(),
                STYLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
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
        let editor = Self { window, instance };
        editor.child(
            "EDIT",
            "",
            WS_TABSTOP | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
            INPUT,
        )?;
        editor.child("BUTTON", "Save", WS_TABSTOP | BS_DEFPUSHBUTTON as u32, SAVE)?;
        editor.child("BUTTON", "Cancel", WS_TABSTOP, CANCEL)?;
        // SAFETY: the window is live and the shared icon stays valid.
        unsafe {
            SendMessageW(
                window,
                WM_SETICON,
                ICON_SMALL as usize,
                icon(SM_CXSMICON) as isize,
            )
        };
        layout(window);
        restyle(window);
        Ok(editor)
    }

    fn child(&self, class: &str, text: &str, style: WINDOW_STYLE, id: i32) -> io::Result<()> {
        // SAFETY: the parent owns this child; the ID is a control identifier.
        let child = unsafe {
            CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                self.window,
                id as usize as HMENU,
                self.instance,
                null(),
            )
        };
        if child.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(())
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
        // SAFETY: the window and edit control belong to this editor and thread.
        unsafe {
            if IsWindowVisible(self.window) == 0 {
                with(|state| {
                    state.points = points.to_vec();
                    state.graph = Graph::new(GRAPH, points);
                    state.selected = None;
                    state.saving = false;
                });
                write_text(self.window)?;
                set_visible(self.window, true)?;
            }
            SetForegroundWindow(self.window);
            SetFocus(item(self.window, INPUT));
        }
        Ok(())
    }

    /// Offers `message` to the visible editor for Ctrl+A selection, point deletion
    /// and keyboard navigation before normal message dispatch.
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
            if message.message == WM_KEYDOWN {
                let key = message.wParam as u16;
                let input = item(self.window, INPUT);
                if key == VK_A && message.hwnd == input && GetKeyState(i32::from(VK_CONTROL)) < 0 {
                    SendMessageW(input, EM_SETSEL, 0, -1);
                    return true;
                }
                if key == VK_DELETE && message.hwnd == self.window {
                    edit(self.window, |state| {
                        if let Some(index) = state.selected {
                            remove(state, index);
                        }
                    });
                    return true;
                }
            }
            IsDialogMessageW(self.window, message) != 0
        }
    }

    /// Consumes a pending Save request.
    ///
    /// # Returns
    ///
    /// The validated curve if Save was chosen since the last call, otherwise `None`.
    pub(crate) fn take_points(&self) -> Option<Vec<Point>> {
        with(|state| std::mem::take(&mut state.saving).then(|| state.points.clone()))
    }

    /// Hides the editor after a successful save.
    pub(crate) fn hide(&self) {
        close(self.window);
    }

    /// Displays an error and leaves the editor open.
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
        // SAFETY: the font is deleted after the controls using it. The parent and its
        // children are destroyed before their class is unregistered.
        unsafe {
            let font = SendMessageW(item(self.window, INPUT), WM_GETFONT, 0, 0);
            DestroyWindow(self.window);
            if font != 0 {
                DeleteObject(font as _);
            }
            UnregisterClassW(wide(CLASS).as_ptr(), self.instance);
        }
    }
}
