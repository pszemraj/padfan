//! Notification-area mode menu and the controller worker's lifetime.

use std::io;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::controller;
use crate::curve::{Curve, Point};
use crate::editor::Editor;
use crate::hardware::wide;
use crate::session::Session;
use crate::settings::Settings;

fn label(mode: Curve) -> &'static str {
    match mode {
        Curve::Quiet => "Quiet",
        Curve::Medium => "Medium",
        Curve::Aggressive => "Aggressive",
        Curve::Custom => "Custom",
    }
}

fn tooltip(mode: Curve) -> String {
    format!("padfan – {}", label(mode))
}

fn icon() -> io::Result<Icon> {
    const SIZE: u32 = 32;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let x = f64::from(x) - 15.5;
            let y = f64::from(y) - 15.5;
            let radius = x.hypot(y);
            let angle = (y.atan2(x) + 0.07 * radius).rem_euclid(std::f64::consts::TAU / 3.0);
            let color = if radius > 15.0 {
                [0, 0, 0, 0]
            } else if radius >= 13.5 {
                [85, 170, 196, 255]
            } else if radius < 3.5 || (radius < 12.0 && angle < 0.9) {
                [225, 250, 250, 255]
            } else {
                [26, 66, 90, 255]
            };
            rgba.extend_from_slice(&color);
        }
    }
    Icon::from_rgba(rgba, SIZE, SIZE).map_err(|error| io::Error::other(error.to_string()))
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

fn refresh(tray: &TrayIcon, items: &[CheckMenuItem; 4], mode: Curve) -> io::Result<()> {
    for (item, candidate) in items.iter().zip(Curve::ALL) {
        item.set_checked(candidate == mode);
    }
    tray.set_tooltip(Some(tooltip(mode)))
        .map_err(|error| io::Error::other(error.to_string()))
}

/// Runs the tray and native editor on the current thread with one controller worker.
///
/// # Arguments
///
/// * `session` - Shared controller ownership guard kept alive through UI cleanup
///   and worker shutdown.
/// * `settings` - Initial mode and validated Custom curve points.
/// * `path` - Settings file where mode changes and edited custom curves are saved.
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
pub(crate) fn run(session: Arc<Session>, mut settings: Settings, path: PathBuf) -> io::Result<()> {
    let editor = Editor::new()?;
    let items =
        Curve::ALL.map(|mode| CheckMenuItem::new(label(mode), true, mode == settings.mode, None));
    let edit = MenuItem::new("Edit custom curve…", true, None);
    let quit = MenuItem::new("Quit", true, None);
    let menu = Menu::new();
    menu.append_items(&[
        &items[0],
        &items[1],
        &items[2],
        &items[3],
        &PredefinedMenuItem::separator(),
        &edit,
        &quit,
    ])
    .map_err(|error| io::Error::other(error.to_string()))?;
    let tray = TrayIconBuilder::new()
        .with_id("padfan")
        .with_menu(Box::new(menu))
        .with_tooltip(tooltip(settings.mode))
        .with_menu_on_left_click(true)
        .with_menu_on_right_click(true)
        .with_icon(icon()?)
        .build()
        .map_err(|error| io::Error::other(error.to_string()))?;
    let _timer = PollTimer::new()?;

    // All GUI creation completed before the only thread allowed to write the pad starts.
    let (updates, receiver) = mpsc::channel();
    let mode = settings.mode;
    let points = settings.points(mode);
    let worker_session = Arc::clone(&session);
    let worker = thread::Builder::new()
        .name("padfan-controller".into())
        .spawn(move || controller::run_updates(worker_session, mode, points, receiver))?;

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

            for event in MenuEvent::receiver().try_iter() {
                if event.id() == quit.id() {
                    break 'ui;
                }
                if event.id() == edit.id() {
                    if let Err(error) = editor.show(&settings.custom) {
                        show_error(&error.to_string());
                    }
                    continue;
                }
                for (item, mode) in items.iter().zip(Curve::ALL) {
                    if event.id() == item.id() {
                        if settings.mode != mode {
                            let mut next = settings.clone();
                            next.mode = mode;
                            if let Err(error) = apply(&mut settings, next, &path, &updates) {
                                show_error(&error.to_string());
                            }
                        }
                        // CheckMenuItem can toggle itself even on the already selected mode.
                        refresh(&tray, &items, settings.mode)?;
                        break;
                    }
                }
            }

            if let Some(points) = editor.take_points() {
                match points {
                    Err(error) => editor.error(&error),
                    Ok(points) => {
                        let mut next = settings.clone();
                        next.mode = Curve::Custom;
                        next.custom = points;
                        match apply(&mut settings, next, &path, &updates) {
                            Ok(()) => {
                                editor.hide();
                                refresh(&tray, &items, settings.mode)?;
                            }
                            Err(error) => editor.error(&error.to_string()),
                        }
                    }
                }
            }
        }
        Ok(())
    })();

    drop(updates);
    editor.hide();
    let worker_result = worker
        .join()
        .unwrap_or_else(|_| Err(io::Error::other("controller worker panicked")));
    if let Err(error) = worker_result {
        let _ = tray.set_tooltip(Some("padfan – controller error"));
        return Err(error);
    }
    loop_result
}
