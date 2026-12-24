//! The panel that opens beside the notification area when the icon is clicked.

use std::cell::RefCell;
use std::io;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_DOWN, VK_ESCAPE, VK_LBUTTON,
    VK_LEFT, VK_MBUTTON, VK_RBUTTON, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::curve::{Curve, Point};
use crate::graph::{Graph, Mark};
use crate::hardware::wide;
use crate::paint::{Align, Area, Canvas, Style, repaint};
use crate::status::{Fault, Status};
use crate::theme;

const CLASS: &str = "padfan-panel";
const WIDTH: f32 = 348.0;
const HEIGHT: f32 = 428.0;
const HEADLINE: Area = Area::new(44.0, 11.0, WIDTH - 60.0, 20.0);
const DETAIL: Area = Area::new(18.0, 33.0, WIDTH - 34.0, 53.0);
const GRAPH: Area = Area::new(16.0, 88.0, WIDTH - 32.0, 164.0);
const MODES_TOP: f32 = 264.0;
const ROWS_TOP: f32 = 316.0;
const ROW: f32 = 34.0;
const LEAVE_TIMER: usize = 1;

/// Something the user can choose from the panel or the tray menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Switch to a fan curve.
    Mode(Curve),
    /// Open the custom curve editor.
    Edit,
    /// Turn launch at sign-in on or off.
    SignIn,
    /// Stop controlling the pad and exit.
    Quit,
}

const ITEMS: [Action; 7] = [
    Action::Mode(Curve::Quiet),
    Action::Mode(Curve::Medium),
    Action::Mode(Curve::Aggressive),
    Action::Mode(Curve::Custom),
    Action::Edit,
    Action::SignIn,
    Action::Quit,
];

fn item_area(index: usize) -> Area {
    if index < 4 {
        let width = (WIDTH - 32.0 - 3.0 * 4.0) / 4.0;
        Area::new(16.0 + index as f32 * (width + 4.0), MODES_TOP, width, 36.0)
    } else {
        Area::new(8.0, ROWS_TOP + (index - 4) as f32 * ROW, WIDTH - 16.0, ROW)
    }
}

/// What the panel displays.
#[derive(Clone, PartialEq)]
pub(crate) struct View {
    pub(crate) mode: Curve,
    pub(crate) points: Vec<Point>,
    pub(crate) status: Status,
    pub(crate) sign_in: bool,
}

struct State {
    view: Option<View>,
    scale: f32,
    hovered: Option<usize>,
    focused: Option<usize>,
    hidden_at: Option<Instant>,
    action: Option<Action>,
}

thread_local! {
    // The window procedure and tray loop share one thread. Never hold this borrow
    // across a Win32 call that can send this window another message.
    static STATE: RefCell<State> = const {
        RefCell::new(State {
            view: None,
            scale: 1.0,
            hovered: None,
            focused: None,
            hidden_at: None,
            action: None,
        })
    };
}

fn with<T>(change: impl FnOnce(&mut State) -> T) -> T {
    STATE.with_borrow_mut(change)
}

fn hide(window: HWND) {
    with(|state| state.hidden_at = Some(Instant::now()));
    // The first ShowWindow call can apply the launcher's window state instead.
    let flags = SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: the panel window belongs to this thread; its timer may not be running.
    unsafe {
        KillTimer(window, LEAVE_TIMER);
        SetWindowPos(window, null_mut(), 0, 0, 0, 0, flags);
    }
}

/// Closes the panel after it loses focus, unless a screen-capture overlay took over.
///
/// Capture tools cover the screen with a topmost window, then look for the windows
/// beneath it. They need the panel to stay open until their overlay is gone.
fn leave(window: HWND) {
    // SAFETY: the panel belongs to this thread, the rectangles are writable, and
    // Windows tolerates a foreground window that closes during these calls.
    let covered = unsafe {
        let front = GetForegroundWindow();
        if front == window {
            KillTimer(window, LEAVE_TIMER);
            return;
        }
        let (mut panel, mut cover) = (RECT::default(), RECT::default());
        GetWindowRect(window, &mut panel);
        GetWindowRect(front, &mut cover);
        GetWindowLongW(front, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
            && cover.left <= panel.left
            && cover.top <= panel.top
            && cover.right >= panel.right
            && cover.bottom >= panel.bottom
    };
    if !covered {
        hide(window);
    }
}

/// Finds the panel's top-left corner, beside the icon and inside the work area.
///
/// The icon may be in the taskbar on any edge, or in the overflow area well above it.
/// A panel larger than the work area keeps its top left visible, where the status is.
fn place(icon: RECT, work: RECT, (width, height): (i32, i32), margin: i32) -> (i32, i32) {
    let x = i32::midpoint(icon.left, icon.right) - width / 2;
    let lower_half = i32::midpoint(icon.top, icon.bottom) > i32::midpoint(work.top, work.bottom);
    let y = if lower_half {
        icon.top - height - margin
    } else {
        icon.bottom + margin
    };
    (
        x.min(work.right - width - margin).max(work.left + margin),
        y.min(work.bottom - height - margin).max(work.top + margin),
    )
}

fn mouse_pressed() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
        .into_iter()
        // SAFETY: this reads the current state of a valid key code.
        .any(|button| unsafe { GetAsyncKeyState(i32::from(button)) } < 0)
}

fn choose(window: HWND, index: usize) {
    let action = ITEMS[index];
    with(|state| state.action = Some(action));
    // Leave the panel open where its display shows the result of the choice.
    if matches!(action, Action::Edit | Action::Quit) {
        hide(window);
    }
}

fn paint(window: HWND) {
    let mut client = RECT::default();
    // SAFETY: the output rectangle is writable.
    unsafe { GetClientRect(window, &mut client) };
    let palette = theme::palette();
    let frame = with(|state| {
        let view = state.view.as_ref()?;
        let mut canvas = Canvas::new(client.right, client.bottom, state.scale, palette.window)?;
        draw(&mut canvas, palette, view, state.hovered, state.focused);
        Some(canvas)
    });
    match frame {
        Some(canvas) => canvas.present(window),
        // SAFETY: a null rectangle marks the whole client area as painted.
        None => unsafe {
            windows_sys::Win32::Graphics::Gdi::ValidateRect(window, null());
        },
    }
}

/// Describes what a fault means for the fan and what caused it.
fn explain(fault: Fault, cause: &str, rpm: Option<u16>) -> String {
    match (fault, rpm) {
        // The headline already gives the cause.
        (Fault::PadMissing, _) => "Check its USB connection.".into(),
        (Fault::Sensor, Some(rpm)) => format!("Holding {rpm} RPM\n{cause}"),
        (Fault::Pad | Fault::Sensor, _) => cause.into(),
    }
}

fn draw(
    canvas: &mut Canvas,
    palette: &theme::Palette,
    view: &View,
    hovered: Option<usize>,
    focused: Option<usize>,
) {
    let style = |size, bold, color, align| Style {
        size,
        bold,
        color,
        align,
    };
    if let Some((fault, detail)) = &view.status.fault {
        canvas.circle(28.0, 21.0, 9.0, palette.warning);
        canvas.text(
            "!",
            Area::new(19.0, 11.0, 18.0, 20.0),
            style(14.0, true, palette.window, Align::Center),
        );
        canvas.text(
            fault.headline(),
            HEADLINE,
            style(14.0, true, palette.warning, Align::Left),
        );
        canvas.paragraph(
            explain(*fault, detail, view.status.rpm),
            DETAIL,
            style(12.0, false, palette.muted, Align::Left),
        );
    } else {
        let temperature = view.status.temperature;
        let temperature = temperature.map_or("–".into(), |celsius| format!("{celsius} °C"));
        let speed = view
            .status
            .rpm
            .map_or("–".into(), |rpm| format!("{rpm} RPM"));
        let half = (WIDTH - 32.0) / 2.0;
        for (x, label, value) in [
            (18.0, "CPU", temperature),
            (18.0 + half, "Fan target", speed),
        ] {
            canvas.text(
                label,
                Area::new(x, 14.0, half, 18.0),
                style(12.0, false, palette.muted, Align::Left),
            );
            canvas.text(
                value,
                Area::new(x, 32.0, half, 40.0),
                style(28.0, true, palette.text, Align::Left),
            );
        }
    }

    canvas.round_rect(GRAPH, 8.0, palette.card);
    Graph::new(GRAPH, &view.points).draw(
        canvas,
        palette,
        &view.points,
        Mark::Reading(view.status.temperature),
    );

    canvas.line(
        &[(16.0, ROWS_TOP - 8.0), (WIDTH - 16.0, ROWS_TOP - 8.0)],
        1.0,
        palette.grid,
        255,
    );
    for (index, action) in ITEMS.into_iter().enumerate() {
        let area = item_area(index);
        let active = hovered == Some(index);
        let selected = action == Action::Mode(view.mode);
        if selected {
            canvas.round_rect(area, 6.0, palette.accent);
        } else if active {
            canvas.round_rect(area, 6.0, palette.hover);
        } else if index < 4 {
            canvas.round_rect(area, 6.0, palette.card);
        }
        if focused == Some(index) {
            let ring = Area::new(
                area.x + 1.0,
                area.y + 1.0,
                area.width - 2.0,
                area.height - 2.0,
            );
            canvas.round_outline(ring, 5.0, 2.0, palette.text);
        }
        let row = Area::new(area.x + 10.0, area.y, area.width - 20.0, area.height);
        let row_style = style(14.0, false, palette.text, Align::Left);
        match action {
            Action::Mode(mode) => {
                let color = if selected {
                    palette.on_accent
                } else {
                    palette.text
                };
                canvas.text(
                    mode.label(),
                    area,
                    style(12.5, selected, color, Align::Center),
                );
            }
            Action::Edit => canvas.text("Edit custom curve…", row, row_style),
            Action::SignIn => {
                canvas.text("Start at sign-in", row, row_style);
                let switch = Area::new(area.x + area.width - 48.0, area.y + 8.0, 36.0, 18.0);
                let (track, knob, x) = if view.sign_in {
                    (palette.accent, palette.on_accent, switch.x + 27.0)
                } else {
                    (palette.grid, palette.text, switch.x + 9.0)
                };
                canvas.round_rect(switch, 9.0, track);
                canvas.circle(x, switch.y + 9.0, 5.5, knob);
            }
            Action::Quit => canvas.text("Quit", row, row_style),
        }
    }
}

fn item_at(lparam: LPARAM) -> Option<usize> {
    let scale = with(|state| state.scale);
    let x = f32::from(lparam as i16) / scale;
    let y = f32::from((lparam >> 16) as i16) / scale;
    (0..ITEMS.len()).find(|&index| item_area(index).contains(x, y))
}

fn key(window: HWND, key: u16) {
    let current = with(|state| state.focused);
    let step = |offset: usize| {
        let next = current.map_or(0, |index| (index + offset) % ITEMS.len());
        with(|state| state.focused = Some(next));
        repaint(window);
    };
    match key {
        VK_ESCAPE => hide(window),
        VK_RIGHT | VK_DOWN | VK_TAB => step(1),
        VK_LEFT | VK_UP => step(ITEMS.len() - 1),
        VK_RETURN | VK_SPACE => {
            if let Some(index) = current {
                choose(window, index);
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_PAINT => paint(window),
        WM_ERASEBKGND => return 1,
        WM_ACTIVATE if wparam & 0xffff == WA_INACTIVE as usize => {
            // A click elsewhere closes the panel at once. Otherwise wait for the next
            // window to settle: capture overlays start tiny and then grow.
            // SAFETY: the timer belongs to this live window and needs no callback.
            if mouse_pressed() || unsafe { SetTimer(window, LEAVE_TIMER, 200, None) } == 0 {
                hide(window);
            }
        }
        WM_TIMER if wparam == LEAVE_TIMER => leave(window),
        // Placement already chose the size for the destination monitor.
        WM_DPICHANGED => {}
        WM_MOUSEMOVE => {
            let hovered = item_at(lparam);
            if with(|state| std::mem::replace(&mut state.hovered, hovered)) != hovered {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: window,
                    dwHoverTime: 0,
                };
                // SAFETY: the request is initialized and names this live window.
                unsafe { TrackMouseEvent(&mut track) };
                repaint(window);
            }
        }
        WM_MOUSELEAVE => {
            with(|state| state.hovered = None);
            repaint(window);
        }
        WM_LBUTTONUP => {
            if let Some(index) = item_at(lparam) {
                choose(window, index);
            }
        }
        WM_KEYDOWN => key(window, wparam as u16),
        WM_CLOSE => hide(window),
        WM_SETTINGCHANGE => repaint(window),
        // SAFETY: pass all unhandled messages through unchanged.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

/// Owns the panel window on the tray thread.
pub(crate) struct Panel {
    window: HWND,
    instance: HINSTANCE,
}

impl Panel {
    /// Creates the panel.
    ///
    /// # Returns
    ///
    /// The panel with its window hidden.
    ///
    /// # Errors
    ///
    /// Returns a Windows error if the window class or window cannot be created.
    pub(crate) fn new() -> io::Result<Self> {
        let class = wide(CLASS);
        // SAFETY: a null module name identifies this executable. The class name and
        // definition are live during registration, and window arguments are valid.
        unsafe {
            let instance = GetModuleHandleW(null());
            let definition = WNDCLASSW {
                style: CS_DROPSHADOW,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            if RegisterClassW(&definition) == 0 {
                return Err(io::Error::last_os_error());
            }
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class.as_ptr(),
                wide("padfan").as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if window.is_null() {
                let error = io::Error::last_os_error();
                UnregisterClassW(class.as_ptr(), instance);
                return Err(error);
            }
            // Windows 10 ignores this and keeps square corners.
            let corners = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                window,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corners).cast(),
                size_of_val(&corners) as u32,
            );
            Ok(Self { window, instance })
        }
    }

    /// Closes an open panel when the mouse button is pressed on the tray icon.
    ///
    /// The press usually deactivates and hides the panel before the tray receives
    /// it, so a panel hidden moments ago also counts as closed by this press.
    ///
    /// # Returns
    ///
    /// `true` if this press closed the panel, so its release should not reopen it.
    pub(crate) fn dismiss(&self) -> bool {
        // SAFETY: the panel window is live.
        if unsafe { IsWindowVisible(self.window) } != 0 {
            hide(self.window);
        }
        let hidden = with(|state| state.hidden_at);
        hidden.is_some_and(|at| at.elapsed() < Duration::from_millis(250))
    }

    /// Opens the panel on the monitor containing the tray icon.
    ///
    /// `icon` is the icon's rectangle in physical screen coordinates.
    ///
    /// # Panics
    ///
    /// The only divisor is a nonzero constant, so scaling cannot panic.
    pub(crate) fn show(&self, icon: RECT) {
        // SAFETY: outputs are writable, structures carry their size, and the panel
        // window belongs to this thread.
        unsafe {
            let monitor = MonitorFromRect(&icon, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(monitor, &mut info);
            let (mut dpi, mut dpi_y) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
            let scale = dpi as f32 / 96.0;
            with(|state| {
                state.scale = scale;
                state.hovered = None;
                state.focused = None;
            });
            let pixels = |value: f32| (value * scale).round() as i32;
            let (width, height) = (pixels(WIDTH), pixels(HEIGHT));
            let (x, y) = place(icon, info.rcWork, (width, height), pixels(12.0));
            theme::style_frame(self.window, theme::palette());
            SetWindowPos(
                self.window,
                HWND_TOPMOST,
                x,
                y,
                width,
                height,
                SWP_SHOWWINDOW,
            );
            SetForegroundWindow(self.window);
        }
        repaint(self.window);
    }

    /// Updates the displayed values, repainting only when they change.
    pub(crate) fn update(&self, view: &View) {
        let changed = with(|state| {
            let changed = state.view.as_ref() != Some(view);
            if changed {
                state.view = Some(view.clone());
            }
            changed
        });
        if changed {
            repaint(self.window);
        }
    }

    /// Consumes the user's latest choice.
    ///
    /// # Returns
    ///
    /// The chosen action, or `None` if nothing was chosen since the last call.
    pub(crate) fn take_action(&self) -> Option<Action> {
        with(|state| state.action.take())
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        // SAFETY: destroy the window before unregistering its class.
        unsafe {
            DestroyWindow(self.window);
            UnregisterClassW(wide(CLASS).as_ptr(), self.instance);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::wrapped_height;

    #[test]
    fn opens_beside_the_icon_and_inside_the_work_area() {
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let at = |x, y| rect(x, y, x + 24, y + 24);
        // At 150% scaling, a 1024 x 768 screen leaves 696 pixels above the taskbar.
        let (size, margin) = ((522, 642), 18);
        let short = rect(0, 0, 1024, 696);
        let tall = rect(0, 0, 2560, 1528);
        for (icon, work, expected) in [
            (at(2300, 1540), tall, (2020, 868)), // taskbar at the bottom
            (at(1200, 1300), tall, (951, 640)),  // overflow area above it
            (at(2300, 12), rect(0, 48, 2560, 1600), (2020, 66)), // taskbar at the top
            (at(12, 1500), rect(72, 0, 2560, 1600), (90, 840)), // and at the left
            (at(700, 720), short, (451, 36)),
            (at(700, 570), short, (451, 18)), // no room above the overflow area
            (at(700, 300), short, (451, 36)), // or below an icon in the upper half
            (at(300, 460), rect(0, 0, 500, 480), (18, 18)), // larger than the screen
        ] {
            assert_eq!(place(icon, work, size, margin), expected);
        }
    }

    #[test]
    fn warnings_fit_the_panel_at_every_scale() {
        // The longest causes padfan reports, with Windows' English text.
        let causes = [
            "ASUS System Control Interface driver unavailable: The system cannot find the \
             file specified. (os error 2)",
            "The process cannot access the file because it is being used by another process. \
             (os error 32)",
        ];
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0, 3.5] {
            for fault in [Fault::PadMissing, Fault::Pad, Fault::Sensor] {
                let height = wrapped_height(fault.headline(), 14.0, true, HEADLINE.width, scale);
                assert!(height <= HEADLINE.height, "{fault:?} at {scale}: {height}");
                for cause in causes {
                    let text = explain(fault, cause, Some(2700));
                    let height = wrapped_height(&text, 12.0, false, DETAIL.width, scale);
                    assert!(height <= DETAIL.height, "{text} at {scale}: {height}");
                }
            }
        }
    }

    #[test]
    fn items_fit_the_panel_without_overlapping() {
        for index in 0..ITEMS.len() {
            let area = item_area(index);
            assert!(area.x >= 0.0 && area.x + area.width <= WIDTH);
            assert!(area.y + area.height <= HEIGHT);
            let center = (area.x + area.width / 2.0, area.y + area.height / 2.0);
            let hits: Vec<_> = (0..ITEMS.len())
                .filter(|&other| item_area(other).contains(center.0, center.1))
                .collect();
            assert_eq!(hits, [index]);
        }
    }
}
