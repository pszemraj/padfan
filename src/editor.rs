//! Custom CPU fan curve editor: a draggable graph beside a table of its points.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{
    DC_BRUSH, DeleteObject, GetStockObject, HDC, SetBkColor, SetDCBrushColor, SetTextColor,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    CDIS_DISABLED, CDIS_FOCUS, CDIS_HOT, CDRF_SKIPDEFAULT, EM_EMPTYUNDOBUFFER, EM_LIMITTEXT,
    EM_SETSEL, NM_CUSTOMDRAW, NMCUSTOMDRAW, NMHDR,
};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_A, VK_CONTROL,
    VK_DELETE, VK_DOWN, VK_SHIFT, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::curve::Point;
use crate::graph::{Graph, Mark};
use crate::hardware::wide;
use crate::paint::{self, Align, Area, Canvas, Style, repaint};
use crate::settings::{ORDER, out_of_order, parse_rpm, parse_temperature};
use crate::theme;

const CLASS: &str = "padfan-custom-curve";
const SAVE: i32 = IDOK;
const CANCEL: i32 = IDCANCEL;
const ADD: i32 = 99;
/// ID of the first table control; the rest follow by row, then column.
const CELLS: i32 = 100;

/// Rows of controls. Longer curves scroll through them.
const ROWS: usize = 9;
const COLUMNS: usize = 3;
const TEMPERATURE: usize = 0;
const SPEED: usize = 1;
const REMOVE: usize = 2;

const STYLE: WINDOW_STYLE = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
const WIDTH: f32 = 684.0;
const HEIGHT: f32 = 412.0;
const GRAPH: Area = Area::new(16.0, 16.0, 484.0, 332.0);
const TABLE: Area = Area::new(512.0, 16.0, 156.0, 332.0);
const ADD_AREA: Area = Area::new(TABLE.x + 4.0, 311.0, 148.0, 32.0);
const MESSAGE: Area = Area::new(18.0, 364.0, 440.0, 32.0);

/// What is typed in one table row: a temperature and a speed.
type Row = [String; 2];

struct Invalid {
    row: usize,
    column: usize,
    message: &'static str,
}

struct State {
    /// A valid curve, which is the table's own unless the table is invalid.
    points: Vec<Point>,
    /// The table's text, with one row for each point.
    rows: Vec<Row>,
    error: Option<Invalid>,
    graph: Graph,
    selected: Option<usize>,
    /// The point shown in the first row of controls.
    first: usize,
    /// Mouse-wheel movement smaller than one row.
    wheel: i32,
    dragging: bool,
    saving: bool,
}

thread_local! {
    // The window procedure and tray loop share one thread. Never hold this borrow
    // across a Win32 call that can send this window another message.
    static STATE: RefCell<State> = const {
        RefCell::new(State {
            points: Vec::new(),
            rows: Vec::new(),
            error: None,
            graph: Graph::empty(),
            selected: None,
            first: 0,
            wheel: 0,
            dragging: false,
            saving: false,
        })
    };
}

fn with<T>(change: impl FnOnce(&mut State) -> T) -> T {
    STATE.with_borrow_mut(change)
}

impl State {
    /// Validates the table and updates the curve from it.
    fn check(&mut self) {
        match validate(&self.rows) {
            Ok(points) => {
                self.points = points;
                self.error = None;
            }
            Err(error) => {
                // Speeds don't depend on other values, so valid ones still apply.
                for (point, row) in self.points.iter_mut().zip(&self.rows) {
                    if let Ok(rpm) = parse_rpm(&row[SPEED]) {
                        point.1 = rpm;
                    }
                }
                self.error = Some(error);
            }
        }
        // Rescaling during a drag would move the point away from the mouse.
        if !self.dragging {
            self.graph = Graph::new(GRAPH, &self.points);
        }
    }

    /// Changes the curve without typing, keeping any input the table has yet to accept.
    fn edit(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.points.clone();
        change(self);
        if self.points != before {
            carry(&mut self.rows, &before, &self.points);
            self.check();
        }
        if let Some(selected) = self.selected {
            self.first = self
                .first
                .clamp((selected + 1).saturating_sub(ROWS), selected);
        }
        self.first = self.first.min(self.rows.len().saturating_sub(ROWS));
    }

    /// Steps one field's value, or leaves it alone while its text is not accepted.
    fn nudge(&mut self, index: usize, column: usize, up: bool) {
        let ([celsius, rpm], point) = (&self.rows[index], self.points[index]);
        if column == TEMPERATURE && parse_temperature(celsius) == Ok(point.0) {
            Graph::nudge_temperature(&mut self.points, index, up);
        } else if column == SPEED && parse_rpm(rpm) == Ok(point.1) {
            Graph::nudge_speed(&mut self.points, index, up);
        }
    }

    fn remove(&mut self, index: usize) {
        if self.points.len() > 2 {
            self.points.remove(index);
            self.selected = None;
        }
    }
}

fn row((celsius, rpm): Point) -> Row {
    [celsius.to_string(), rpm.to_string()]
}

/// Repeats in the table a curve edit that moved, added or removed one point.
fn carry(rows: &mut Vec<Row>, before: &[Point], after: &[Point]) {
    let Some(index) = (0..before.len().max(after.len())).find(|&i| before.get(i) != after.get(i))
    else {
        return;
    };
    match after.len().cmp(&before.len()) {
        Ordering::Greater => rows.insert(index, row(after[index])),
        Ordering::Less => {
            rows.remove(index);
        }
        Ordering::Equal => {
            // The other value in this row may be input that is not accepted yet.
            let [celsius, rpm] = row(after[index]);
            if after[index].0 != before[index].0 {
                rows[index][TEMPERATURE] = celsius;
            }
            if after[index].1 != before[index].1 {
                rows[index][SPEED] = rpm;
            }
        }
    }
}

fn scale(window: HWND) -> f32 {
    // SAFETY: the window belongs to the calling thread.
    unsafe { GetDpiForWindow(window) as f32 / 96.0 }
}

fn item(window: HWND, id: i32) -> HWND {
    // SAFETY: the window belongs to the calling thread.
    unsafe { GetDlgItem(window, id) }
}

const fn cell_id(row: usize, column: usize) -> i32 {
    CELLS + (row * COLUMNS + column) as i32
}

/// Finds the row and column of a table control from its ID.
fn cell(id: i32) -> Option<(usize, usize)> {
    let index = usize::try_from(id - CELLS).ok()?;
    (index < ROWS * COLUMNS).then_some((index / COLUMNS, index % COLUMNS))
}

fn row_area(row: usize) -> Area {
    Area::new(TABLE.x + 4.0, 44.0 + row as f32 * 29.0, 144.0, 28.0)
}

fn cell_area(row: usize, column: usize) -> Area {
    let (x, width) = [(4.0, 46.0), (54.0, 58.0), (116.0, 24.0)][column];
    let area = row_area(row);
    Area::new(area.x + x, area.y + 2.0, width, 24.0)
}

/// Every child control with its bounds, in tab order.
fn controls() -> impl Iterator<Item = (i32, Area)> {
    (0..ROWS * COLUMNS)
        .map(|index| {
            let (row, column) = (index / COLUMNS, index % COLUMNS);
            let Area {
                x,
                y,
                width,
                height,
            } = cell_area(row, column);
            let area = if column == REMOVE {
                Area::new(x, y, width, height)
            } else {
                // The field's drawn box surrounds its borderless edit control.
                Area::new(x + 4.0, y + 2.5, width - 8.0, height - 5.0)
            };
            (cell_id(row, column), area)
        })
        .chain([
            (ADD, ADD_AREA),
            (SAVE, Area::new(476.0, 364.0, 92.0, 32.0)),
            (CANCEL, Area::new(576.0, 364.0, 92.0, 32.0)),
        ])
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
        let previous = SendMessageW(item(window, CELLS), WM_GETFONT, 0, 0);
        for (id, area) in controls() {
            let control = item(window, id);
            SendMessageW(control, WM_SETFONT, font as usize, 1);
            MoveWindow(
                control,
                pixels(area.x),
                pixels(area.y),
                pixels(area.width),
                pixels(area.height),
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
    for (id, _) in controls() {
        theme::style_control(item(window, id), palette);
        repaint(item(window, id));
    }
    repaint(window);
}

/// Repaints the window and the buttons drawn to match its selected row.
fn refresh(window: HWND) {
    repaint(window);
    for row in 0..ROWS {
        repaint(item(window, cell_id(row, REMOVE)));
    }
}

fn draw(window: HWND) {
    let mut client = RECT::default();
    // SAFETY: the output rectangle is writable.
    unsafe { GetClientRect(window, &mut client) };
    let palette = theme::palette();
    // SAFETY: the focused window, if any, belongs to this thread.
    let focus = cell(unsafe { GetDlgCtrlID(GetFocus()) });
    let frame = with(|state| {
        let scale = scale(window);
        let mut canvas = Canvas::new(client.right, client.bottom, scale, palette.window)?;
        canvas.round_rect(GRAPH, 8.0, palette.card);
        canvas.round_rect(TABLE, 8.0, palette.card);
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
        for (column, heading) in [(TEMPERATURE, "°C"), (SPEED, "RPM")] {
            let field = cell_area(0, column);
            canvas.text(
                heading,
                Area::new(field.x, 22.0, field.width - 6.0, 20.0),
                Style {
                    align: Align::Right,
                    ..style
                },
            );
        }
        for row in 0..ROWS.min(state.rows.len()) {
            let point = state.first + row;
            if state.selected == Some(point) {
                canvas.round_rect(row_area(row), 6.0, palette.hover);
            }
            for column in [TEMPERATURE, SPEED] {
                let field = cell_area(row, column);
                canvas.round_rect(field, 4.0, palette.window);
                let invalid = state
                    .error
                    .as_ref()
                    .is_some_and(|error| (error.row, error.column) == (point, column));
                let outline = if invalid {
                    palette.warning
                } else if focus == Some((row, column)) {
                    palette.accent
                } else {
                    continue;
                };
                canvas.round_outline(field, 4.0, 1.5, outline);
            }
        }
        if state.rows.len() > ROWS {
            let (top, height) = (row_area(0).y, 29.0 * ROWS as f32 - 1.0);
            let unit = height / state.rows.len() as f32;
            let thumb = Area::new(
                TABLE.x + TABLE.width - 6.0,
                top + state.first as f32 * unit,
                3.0,
                ROWS as f32 * unit,
            );
            canvas.round_rect(thumb, 1.5, palette.muted);
        }
        match &state.error {
            Some(error) => {
                // The command line shows the same messages after a "padfan:" prefix.
                let (initial, rest) = error.message.split_at(1);
                canvas.text(
                    initial.to_uppercase() + rest,
                    MESSAGE,
                    Style {
                        color: palette.warning,
                        bold: true,
                        ..style
                    },
                );
            }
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

/// Draws the table's flat buttons, which Windows would otherwise give borders.
fn draw_button(window: HWND, draw: &NMCUSTOMDRAW) {
    let palette = theme::palette();
    let id = draw.hdr.idFrom as i32;
    let has = |flag| draw.uItemState & flag != 0;
    let on_selected_row =
        cell(id).is_some_and(|(row, _)| with(|state| state.selected == Some(state.first + row)));
    let background = if on_selected_row {
        palette.hover
    } else {
        palette.card
    };
    let (width, height) = (draw.rc.right - draw.rc.left, draw.rc.bottom - draw.rc.top);
    let scale = scale(window);
    let Some(mut canvas) = Canvas::new(width, height, scale, background) else {
        return;
    };
    let (width, height) = (width as f32 / scale, height as f32 / scale);
    let area = Area::new(1.0, 1.0, width - 2.0, height - 2.0);
    if has(CDIS_HOT) {
        let highlight = if on_selected_row {
            palette.grid
        } else {
            palette.hover
        };
        canvas.round_rect(area, 5.0, highlight);
    }
    if has(CDIS_FOCUS) {
        canvas.round_outline(area, 5.0, 1.5, palette.accent);
    }
    if id == ADD {
        canvas.text(
            "+  Add point",
            area,
            Style {
                size: 13.0,
                bold: true,
                color: if has(CDIS_DISABLED) {
                    palette.muted
                } else if has(CDIS_HOT) {
                    palette.text
                } else {
                    palette.accent
                },
                align: Align::Center,
            },
        );
    } else {
        let (x, y) = (width / 2.0, height / 2.0);
        let color = if has(CDIS_DISABLED) {
            palette.grid
        } else if has(CDIS_HOT) {
            palette.text
        } else {
            palette.muted
        };
        for slope in [-4.0, 4.0] {
            canvas.line(
                &[(x - 4.0, y - slope), (x + 4.0, y + slope)],
                1.5,
                color,
                255,
            );
        }
    }
    canvas.copy_to(draw.hdc, draw.rc.left, draw.rc.top);
}

fn text(control: HWND) -> String {
    // SAFETY: the control belongs to this thread; the buffer includes the NUL terminator.
    unsafe {
        let mut text = vec![0u16; GetWindowTextLengthW(control) as usize + 1];
        let copied = GetWindowTextW(control, text.as_mut_ptr(), text.len() as i32);
        String::from_utf16_lossy(&text[..copied as usize])
    }
}

/// Validates the whole table, locating the first value that needs correcting.
fn validate(rows: &[Row]) -> Result<Vec<Point>, Invalid> {
    let mut points = Vec::with_capacity(rows.len());
    for (row, [celsius, rpm]) in rows.iter().enumerate() {
        let invalid = |column| {
            move |message| Invalid {
                row,
                column,
                message,
            }
        };
        points.push((
            parse_temperature(celsius).map_err(invalid(TEMPERATURE))?,
            parse_rpm(rpm).map_err(invalid(SPEED))?,
        ));
    }
    match out_of_order(&points) {
        Some(row) => Err(Invalid {
            row,
            column: TEMPERATURE,
            message: ORDER,
        }),
        None => Ok(points),
    }
}

/// Reads a field the user typed in and shows the curve if the table is valid.
fn read_field(window: HWND, row: usize, column: usize) {
    let text = text(item(window, cell_id(row, column)));
    let valid = with(|state| {
        let point = state.first + row;
        let field = state.rows.get_mut(point)?.get_mut(column)?;
        // Writing the table also reports a change, but leaves nothing new to read.
        if *field == text {
            return None;
        }
        *field = text;
        state.selected = Some(point);
        state.check();
        Some(state.error.is_none())
    });
    if let Some(valid) = valid {
        enable(window, valid);
        refresh(window);
    }
}

/// Enables the buttons that need a valid table: one saves it, the other splits it.
fn enable(window: HWND, valid: bool) {
    for id in [SAVE, ADD] {
        // SAFETY: the buttons belong to this window.
        unsafe { EnableWindow(item(window, id), i32::from(valid)) };
    }
}

/// Updates the table's controls to show the rows at the current scroll position.
fn write_table(window: HWND) {
    let (rows, first, valid) = with(|state| {
        let valid = state.error.is_none();
        (state.rows.clone(), state.first, valid)
    });
    enable(window, valid);
    for row in 0..ROWS {
        let values = rows.get(first + row);
        for column in 0..COLUMNS {
            let control = item(window, cell_id(row, column));
            let usable = values.is_some() && (column != REMOVE || rows.len() > 2);
            // SAFETY: the controls belong to this window and the text is NUL-terminated.
            unsafe {
                // A hidden or disabled control would swallow the keyboard focus.
                if !usable && GetFocus() == control {
                    SetFocus(if valid { item(window, ADD) } else { window });
                }
                if let Some(value) = values.and_then(|values| values.get(column))
                    && text(control) != *value
                {
                    SetWindowTextW(control, wide(value).as_ptr());
                }
                if column != REMOVE {
                    // The field may now show another point, which Ctrl+Z must not change.
                    SendMessageW(control, EM_EMPTYUNDOBUFFER, 0, 0);
                }
                EnableWindow(control, i32::from(usable));
            }
            let _ = set_visible(control, values.is_some());
        }
    }
    refresh(window);
}

/// Applies an edit made without typing, then updates the table to match.
fn edit(window: HWND, change: impl FnOnce(&mut State)) {
    with(|state| state.edit(change));
    write_table(window);
}

/// Focuses a table control and selects its text, as the Tab key does.
fn focus(window: HWND, row: usize, column: usize) {
    let control = item(window, cell_id(row, column));
    // SAFETY: the control belongs to this window; buttons ignore the edit message.
    unsafe {
        SetFocus(control);
        SendMessageW(control, EM_SETSEL, 0, -1);
    }
}

/// Selects the point in a row whose control received the focus.
fn select(window: HWND, row: usize) {
    with(|state| state.selected = Some(state.first + row));
    refresh(window);
}

fn add(window: HWND) {
    edit(window, |state| {
        // While the table is invalid, the curve to split isn't the one it shows.
        if state.error.is_none()
            && let Some(index) = Graph::split(&mut state.points)
        {
            state.selected = Some(index);
        }
    });
    if let Some(row) = with(|state| state.selected?.checked_sub(state.first)) {
        focus(window, row, TEMPERATURE);
    }
}

/// Scrolls the table by whole rows, returning whether it moved.
fn scroll(window: HWND, by: i32) -> bool {
    let moved = with(|state| {
        let last = state.rows.len().saturating_sub(ROWS);
        let first = state.first.saturating_add_signed(by as isize).min(last);
        std::mem::replace(&mut state.first, first) != first
    });
    if moved {
        write_table(window);
    }
    moved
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
        WM_LBUTTONUP => stop_dragging(),
        WM_RBUTTONUP => edit(window, |state| {
            if let Some(index) = state.graph.hit(&state.points, x, y) {
                state.remove(index);
            }
        }),
        _ => {}
    }
}

fn stop_dragging() {
    if with(|state| std::mem::take(&mut state.dragging)) {
        // SAFETY: this thread captured the mouse when dragging began.
        unsafe { ReleaseCapture() };
    }
}

fn close(window: HWND) {
    // Esc can close the editor while the mouse button is still down.
    stop_dragging();
    with(|state| state.saving = false);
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
                (ADD, BN_CLICKED) => add(window),
                _ => match (cell(id), notice) {
                    // With BS_NOTIFY, a quick second click arrives as a double-click.
                    (Some((row, REMOVE)), BN_CLICKED | BN_DBLCLK) => {
                        edit(window, |state| state.remove(state.first + row));
                    }
                    (Some((row, REMOVE)), BN_SETFOCUS) => select(window, row),
                    (Some((_, REMOVE)), _) => {}
                    (Some((row, column)), EN_CHANGE) => read_field(window, row, column),
                    (Some((row, _)), EN_SETFOCUS) => select(window, row),
                    (Some(_), EN_KILLFOCUS) => refresh(window),
                    _ => {}
                },
            }
        }
        WM_NOTIFY => {
            // SAFETY: lparam points to a notification header for this message, and to
            // the larger custom-draw structure when the code says so.
            unsafe {
                let header = &*(lparam as *const NMHDR);
                let id = header.idFrom as i32;
                if header.code == NM_CUSTOMDRAW && (id == ADD || cell(id).is_some()) {
                    draw_button(window, &*(lparam as *const NMCUSTOMDRAW));
                    return CDRF_SKIPDEFAULT as LRESULT;
                }
            }
        }
        WM_MOUSEWHEEL => {
            // Touchpads send many movements smaller than a row.
            let step = i32::from((wparam >> 16) as i16);
            let rows = with(|state| {
                let total = state.wheel + step;
                state.wheel = total % WHEEL_DELTA as i32;
                total / WHEEL_DELTA as i32
            });
            if rows != 0 && scroll(window, -rows) {
                // The focused field now shows a different point, so stop editing it.
                // SAFETY: the window belongs to this thread.
                unsafe { SetFocus(window) };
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
            let dc = wparam as HDC;
            // SAFETY: Windows supplies the control's DC; the stock brush is never deleted.
            return unsafe {
                SetTextColor(dc, paint::colorref(palette.text));
                SetBkColor(dc, paint::colorref(palette.window));
                SetDCBrushColor(dc, paint::colorref(palette.window));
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
        let field = (ES_RIGHT | ES_AUTOHSCROLL) as u32;
        for row in 0..ROWS {
            for (column, style) in [(TEMPERATURE, field), (SPEED, field | ES_NUMBER as u32)] {
                let id = cell_id(row, column);
                editor.child("EDIT", "", style, id)?;
                // SAFETY: the new edit control belongs to this window.
                unsafe { SendMessageW(item(window, id), EM_LIMITTEXT, 8, 0) };
            }
            let id = cell_id(row, REMOVE);
            editor.child("BUTTON", "Remove point", BS_NOTIFY as u32, id)?;
        }
        editor.child("BUTTON", "Add point", 0, ADD)?;
        editor.child("BUTTON", "Save", BS_DEFPUSHBUTTON as u32, SAVE)?;
        editor.child("BUTTON", "Cancel", 0, CANCEL)?;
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
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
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
    /// Returns a Windows error if the window cannot be made visible.
    pub(crate) fn show(&self, points: &[Point]) -> io::Result<()> {
        // SAFETY: the window belongs to this editor and thread.
        let opening = unsafe { IsWindowVisible(self.window) } == 0;
        if opening {
            with(|state| {
                state.points = points.to_vec();
                state.rows = points.iter().copied().map(row).collect();
                state.error = None;
                state.graph = Graph::new(GRAPH, points);
                state.selected = None;
                state.first = 0;
                state.saving = false;
            });
            write_table(self.window);
            set_visible(self.window, true)?;
        }
        // SAFETY: the window belongs to this editor and thread.
        unsafe { SetForegroundWindow(self.window) };
        if opening {
            focus(self.window, 0, TEMPERATURE);
        }
        Ok(())
    }

    /// Offers `message` to the visible editor before normal message dispatch.
    ///
    /// Handles Ctrl+A and the Up and Down arrows in a field, Delete for a point
    /// selected on the graph, and keyboard navigation between controls.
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
                let held = |key| GetKeyState(i32::from(key)) < 0;
                match (message.wParam as u16, cell(GetDlgCtrlID(message.hwnd))) {
                    (VK_A, Some((row, column))) if held(VK_CONTROL) => {
                        focus(self.window, row, column);
                        return true;
                    }
                    (key @ (VK_UP | VK_DOWN), Some((row, column))) if column != REMOVE => {
                        edit(self.window, |state| {
                            state.nudge(state.first + row, column, key == VK_UP);
                        });
                        focus(self.window, row, column);
                        return true;
                    }
                    // Tab continues into rows that are scrolled out of view.
                    (VK_TAB, Some((0, TEMPERATURE)))
                        if held(VK_SHIFT) && scroll(self.window, -1) =>
                    {
                        focus(self.window, 0, REMOVE);
                        return true;
                    }
                    (VK_TAB, Some((row, REMOVE)))
                        if row == ROWS - 1 && !held(VK_SHIFT) && scroll(self.window, 1) =>
                    {
                        focus(self.window, row, TEMPERATURE);
                        return true;
                    }
                    (VK_DELETE, None) if message.hwnd == self.window => {
                        edit(self.window, |state| {
                            if let Some(index) = state.selected {
                                state.remove(index);
                            }
                        });
                        return true;
                    }
                    _ => {}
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
            let font = SendMessageW(item(self.window, CELLS), WM_GETFONT, 0, 0);
            DestroyWindow(self.window);
            if font != 0 {
                DeleteObject(font as _);
            }
            UnregisterClassW(wide(CLASS).as_ptr(), self.instance);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Controls::{EM_REPLACESEL, EM_UNDO};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture;

    #[test]
    fn hidden_window_follows_its_points() {
        // This is the only test that creates the window, whose class is per process.
        let editor = Editor::new().unwrap();
        let window = editor.window;
        // Ten points, so the table scrolls by one row. The first two share a speed.
        let points: Vec<Point> = (0..10)
            .map(|index| (30.0 + f64::from(index) * 5.0, 1500 + index / 2 * 100))
            .collect();
        with(|state| *state = opened(&points));
        write_table(window);

        // Undoing after the field moved on to another point must not change that point.
        let speed = item(window, cell_id(0, SPEED));
        // SAFETY: the control is live and the text is NUL-terminated.
        unsafe {
            SendMessageW(speed, EM_SETSEL, 0, -1);
            SendMessageW(speed, EM_REPLACESEL, 1, wide("1600").as_ptr() as isize);
            SendMessageW(speed, EM_SETSEL, 0, -1);
            SendMessageW(speed, EM_REPLACESEL, 1, wide("1500").as_ptr() as isize);
        }
        assert!(scroll(window, 1));
        // SAFETY: the control is live.
        unsafe { SendMessageW(speed, EM_UNDO, 0, 0) };
        assert_eq!(text(speed), "1500");
        with(|state| assert_eq!(state.points, points));

        // Every control in a row selects its point, including the Remove button.
        for (row, column) in [(0, TEMPERATURE), (3, REMOVE), (2, SPEED), (1, REMOVE)] {
            focus(window, row, column);
            with(|state| assert_eq!(state.selected, Some(state.first + row)));
        }

        // Closing during a drag must give the mouse back.
        let (x, y) = with(|state| {
            let mut places =
                (0..WIDTH as i16).flat_map(|x| (0..HEIGHT as i16).map(move |y| (x, y)));
            let on_point = |&(x, y): &(i16, i16)| {
                let hit = state.graph.hit(&state.points, f32::from(x), f32::from(y));
                hit == Some(0)
            };
            places.find(on_point).unwrap()
        });
        let pixels = |value| (f32::from(value) * scale(window)) as isize;
        let position = pixels(y) << 16 | pixels(x);
        // SAFETY: the window is live, and reading the capture needs no arguments.
        unsafe {
            SendMessageW(window, WM_LBUTTONDOWN, 0, position);
            assert_eq!(GetCapture(), window);
            SendMessageW(window, WM_CLOSE, 0, 0);
            assert!(GetCapture().is_null());
        }
    }

    fn opened(points: &[Point]) -> State {
        State {
            points: points.to_vec(),
            rows: points.iter().copied().map(row).collect(),
            error: None,
            graph: Graph::new(GRAPH, points),
            selected: None,
            first: 0,
            wheel: 0,
            dragging: false,
            saving: false,
        }
    }

    fn enter(state: &mut State, row: usize, column: usize, text: &str) {
        // Each keystroke is validated, so "9" is briefly accepted on the way to "95".
        for end in 0..=text.len() {
            state.rows[row][column] = text[..end].into();
            state.check();
        }
    }

    #[test]
    fn edits_elsewhere_keep_input_the_table_has_not_accepted() {
        let start = [(40.0, 1000), (90.0, 2200), (100.0, 2200)];
        let pending = || {
            let mut state = opened(&start);
            enter(&mut state, 0, TEMPERATURE, "95");
            enter(&mut state, 0, SPEED, "1400");
            assert_eq!(state.error.as_ref().map(|error| error.message), Some(ORDER));
            assert_eq!(state.points[0].1, 1400);
            state
        };

        // Moving, adding or nudging another point changes only that point's row.
        let mut state = pending();
        state.edit(|state| state.points[1].1 = 2000);
        state.edit(|state| state.points.insert(2, (95.0, 2100)));
        state.edit(|state| state.nudge(3, SPEED, false));
        let expected = [
            ["95", "1400"],
            ["90", "2000"],
            ["95", "2100"],
            ["100", "2150"],
        ];
        assert_eq!(state.rows, expected);
        assert!(state.error.is_some());

        // The table takes effect as soon as every value in it is valid.
        let mut state = pending();
        state.edit(|state| state.points[1].0 = 97.0);
        assert!(state.error.is_none());
        assert_eq!(state.points, [(95.0, 1400), (97.0, 2200), (100.0, 2200)]);
        let mut state = pending();
        state.edit(|state| state.remove(1));
        assert!(state.error.is_none());
        assert_eq!(state.points, [(95.0, 1400), (100.0, 2200)]);

        // Arrow keys skip a value that is not accepted, but not its neighbour.
        let mut state = pending();
        state.edit(|state| state.nudge(0, TEMPERATURE, true));
        state.edit(|state| state.nudge(0, SPEED, true));
        assert_eq!(state.rows[0], ["95", "1450"]);
        enter(&mut state, 1, SPEED, "");
        state.edit(|state| state.nudge(1, SPEED, true));
        assert_eq!(state.rows[1], ["90", ""]);
    }
}
