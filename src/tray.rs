//! Notification-area mode menu and the controller worker's lifetime.

use std::io;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::controller;
use crate::curve::{Curve, Point};
use crate::editor::Editor;
use crate::hardware::wide;
use crate::panel::{Action, Panel, View};
use crate::session::Session;
use crate::settings::Settings;
use crate::startup;
use crate::status::Status;
use crate::theme;

fn other(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

/// Converts the tray library's icon bounds to a Windows rectangle.
fn bounds(rect: &tray_icon::Rect) -> RECT {
    let (left, top) = (rect.position.x as i32, rect.position.y as i32);
    RECT {
        left,
        top,
        right: left + rect.size.width as i32,
        bottom: top + rect.size.height as i32,
    }
}

/// The notification-area icon and its right-click menu.
struct Shell {
    tray: TrayIcon,
    icons: [Icon; 2],
    status: MenuItem,
    modes: [CheckMenuItem; 4],
    edit: MenuItem,
    sign_in: CheckMenuItem,
    quit: MenuItem,
    shown: Option<(String, bool)>,
}

impl Shell {
    fn action(&self, id: &MenuId) -> Option<Action> {
        if id == self.edit.id() {
            Some(Action::Edit)
        } else if id == self.sign_in.id() {
            Some(Action::SignIn)
        } else if id == self.quit.id() {
            Some(Action::Quit)
        } else {
            let mut modes = self.modes.iter().zip(Curve::ALL);
            modes
                .find(|(item, _)| id == item.id())
                .map(|(_, mode)| Action::Mode(mode))
        }
    }

    fn refresh(&mut self, mode: Curve, sign_in: bool, status: &Status) {
        for (item, candidate) in self.modes.iter().zip(Curve::ALL) {
            item.set_checked(candidate == mode);
        }
        self.sign_in.set_checked(sign_in);
        let line = status.line();
        if self.status.text() != line {
            self.status.set_text(line);
        }
        let next = (status.tooltip(mode.label()), status.fault.is_some());
        if self.shown.as_ref() == Some(&next) {
            return;
        }
        // Explorer rejects updates while it starts or restarts. Leave `shown`
        // unchanged then, so the next timer tick tries again.
        let icon = self.icons[usize::from(next.1)].clone();
        if self.tray.set_tooltip(Some(&next.0)).is_ok() && self.tray.set_icon(Some(icon)).is_ok() {
            self.shown = Some(next);
        }
    }
}

fn show_error(error: &str) {
    // SAFETY: these NUL-terminated strings remain live throughout the message box.
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(error).as_ptr(),
            wide("padfan").as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        )
    };
}

// A thread timer wakes GetMessage even if no tray/menu event arrives, so the
// owning UI thread can observe worker termination without busy polling.
struct PollTimer(usize);

impl PollTimer {
    fn new() -> io::Result<Self> {
        // SAFETY: request a thread message timer, with no callback or HWND.
        let timer = unsafe { SetTimer(null_mut(), 0, 100, None) };
        if timer == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(timer))
        }
    }
}

impl Drop for PollTimer {
    fn drop(&mut self) {
        // SAFETY: this is the timer ID returned to this thread by SetTimer.
        unsafe { KillTimer(null_mut(), self.0) };
    }
}

fn apply(
    current: &mut Settings,
    next: Settings,
    path: &Path,
    updates: &Sender<(Curve, Vec<Point>)>,
) -> io::Result<()> {
    next.save(path)?;
    let points = next.points(next.mode);
    *current = next;
    // If the worker exited concurrently, the UI loop joins it and reports its result.
    let _ = updates.send((current.mode, points));
    Ok(())
}

/// Runs the tray and native editor on the current thread with one controller worker.
///
/// # Arguments
///
/// * `session` - Shared controller ownership guard kept alive through UI cleanup
///   and worker shutdown.
/// * `settings` - Initial mode and validated Custom curve points.
/// * `path` - Settings file where mode changes and edited custom curves are saved.
/// * `config` - The same file if it was chosen with `--config`, so that starting at
///   sign-in uses it too.
///
/// # Returns
///
/// `Ok(())` when the message loop and controller worker have both exited normally.
/// Quit and CLI stop both join the worker.
///
/// # Errors
///
/// Returns startup, message-loop or controller worker errors. Settings save and
/// editor errors are shown in the UI.
///
/// # Panics
///
/// The menu indexes refer to the four mode items, an array whose length is fixed
/// at compile time. Worker panics are reported as errors when joining the worker.
pub(crate) fn run(
    session: Arc<Session>,
    mut settings: Settings,
    path: &Path,
    config: Option<&Path>,
) -> io::Result<()> {
    theme::follow_system_menus();
    let editor = Editor::new()?;
    let panel = Panel::new()?;
    // Whether the current left click on the icon is closing the panel.
    let mut closing = false;
    let mut sample = Status::default();
    let status_item = MenuItem::new(sample.line(), false, None);
    let modes =
        Curve::ALL.map(|mode| CheckMenuItem::new(mode.label(), true, mode == settings.mode, None));
    let edit = MenuItem::new("Edit custom curve…", true, None);
    // If this query fails, choosing the item repeats it and shows the error.
    let mut sign_in = startup::enabled().unwrap_or(false);
    let sign_in_item = CheckMenuItem::new("Start at sign-in", true, sign_in, None);
    let quit = MenuItem::new("Quit", true, None);
    let menu = Menu::new();
    menu.append_items(&[
        &status_item,
        &PredefinedMenuItem::separator(),
        &modes[0],
        &modes[1],
        &modes[2],
        &modes[3],
        &PredefinedMenuItem::separator(),
        &edit,
        &sign_in_item,
        &PredefinedMenuItem::separator(),
        &quit,
    ])
    .map_err(other)?;
    // build.rs embeds the normal and warning icons at each notification-area size.
    let icons = [
        Icon::from_resource(1, None).map_err(other)?,
        Icon::from_resource(2, None).map_err(other)?,
    ];
    let tray = TrayIconBuilder::new()
        .with_id("padfan")
        .with_menu(Box::new(menu))
        .with_tooltip(sample.tooltip(settings.mode.label()))
        .with_menu_on_left_click(false)
        .with_menu_on_right_click(true)
        .with_icon(icons[0].clone())
        .build()
        .map_err(other)?;
    let mut shell = Shell {
        tray,
        icons,
        status: status_item,
        modes,
        edit,
        sign_in: sign_in_item,
        quit,
        shown: None,
    };
    let _timer = PollTimer::new()?;

    // All GUI creation completed before the only thread allowed to write the pad starts.
    let (updates, receiver) = mpsc::channel();
    let (sender, statuses) = mpsc::channel();
    let link = controller::Link {
        updates: receiver,
        status: sender,
    };
    let mode = settings.mode;
    let points = settings.points(mode);
    let worker_session = Arc::clone(&session);
    let worker = thread::Builder::new()
        .name("padfan-controller".into())
        .spawn(move || controller::run_updates(worker_session, mode, points, link))?;

    // Keep the sender alive only while the tray is running. Every loop exit below
    // reaches the common drop-and-join path, including a message-loop error.
    let loop_result = (|| {
        'ui: while !worker.is_finished() {
            let mut message = MSG::default();
            // SAFETY: dispatch messages for this thread, including tray and editor windows.
            let status = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
            if status == -1 {
                return Err(io::Error::last_os_error());
            }
            if status == 0 {
                break;
            }
            if !editor.handle_message(&message) {
                // SAFETY: message was received by GetMessage on the owning UI thread.
                unsafe {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }

            for event in TrayIconEvent::receiver().try_iter() {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state,
                    rect,
                    ..
                } = event
                {
                    match button_state {
                        MouseButtonState::Down => closing = panel.dismiss(),
                        MouseButtonState::Up if !closing => panel.show(bounds(&rect)),
                        MouseButtonState::Up => {}
                    }
                }
            }

            let chosen = MenuEvent::receiver()
                .try_iter()
                .filter_map(|event| shell.action(event.id()));
            for action in chosen.chain(panel.take_action()) {
                match action {
                    Action::Quit => break 'ui,
                    Action::Edit => {
                        if let Err(error) = editor.show(&settings.custom) {
                            show_error(&error.to_string());
                        }
                    }
                    Action::SignIn => match startup::set(!sign_in, config) {
                        Ok(()) => sign_in = !sign_in,
                        Err(error) => show_error(&format!("start at sign-in: {error}")),
                    },
                    Action::Mode(mode) if mode != settings.mode => {
                        let mut next = settings.clone();
                        next.mode = mode;
                        if let Err(error) = apply(&mut settings, next, path, &updates) {
                            show_error(&error.to_string());
                        }
                    }
                    Action::Mode(_) => {}
                }
            }

            if let Some(points) = editor.take_points() {
                let next = Settings {
                    mode: Curve::Custom,
                    custom: points,
                };
                match apply(&mut settings, next, path, &updates) {
                    Ok(()) => editor.hide(),
                    Err(error) => editor.error(&error.to_string()),
                }
            }

            if let Some(next) = statuses.try_iter().last() {
                sample = next;
            }
            // Also corrects check marks, which toggle themselves when clicked.
            shell.refresh(settings.mode, sign_in, &sample);
            panel.update(View {
                mode: settings.mode,
                points: settings.points(settings.mode),
                status: sample.clone(),
                sign_in,
            });
        }
        Ok(())
    })();

    drop(updates);
    editor.hide();
    worker
        .join()
        .unwrap_or_else(|_| Err(io::Error::other("controller worker panicked")))?;
    loop_result
}
