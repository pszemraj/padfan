//! Entry point for the Windows tray app and command-line cooling pad controller.

#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(any(windows, test))]
mod cli;
#[cfg(windows)]
mod controller;
#[cfg(any(windows, test))]
mod curve;
#[cfg(windows)]
mod editor;
#[cfg(windows)]
mod graph;
#[cfg(windows)]
mod hardware;
#[cfg(windows)]
mod paint;
#[cfg(windows)]
mod panel;
#[cfg(any(windows, test))]
mod protocol;
#[cfg(windows)]
mod session;
#[cfg(any(windows, test))]
mod settings;
#[cfg(windows)]
mod startup;
#[cfg(any(windows, test))]
mod status;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod tray;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match cli::parse(&args) {
        Ok(options) => options,
        Err(error) => {
            session::console(false);
            eprintln!("padfan: {error}\nUse padfan --help for usage.");
            return std::process::ExitCode::from(2);
        }
    };
    let quiet = matches!(options.command, cli::Command::Run { quiet: true, .. });
    let gui = matches!(options.command, cli::Command::Tray { .. });
    if !gui {
        session::console(quiet);
    }
    let result = execute(options);
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            if gui {
                // SAFETY: both strings are NUL-terminated and the dialog has no owner.
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                        std::ptr::null_mut(),
                        hardware::wide(&error.to_string()).as_ptr(),
                        hardware::wide("padfan").as_ptr(),
                        windows_sys::Win32::UI::WindowsAndMessaging::MB_OK
                            | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
                    )
                };
            } else if !quiet {
                eprintln!("padfan: {error}");
            }
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn execute(options: cli::Options) -> std::io::Result<()> {
    let path = || {
        options
            .config
            .clone()
            .map_or_else(settings::default_path, Ok)
    };
    match options.command {
        cli::Command::Tray { curve } => {
            let path = path()?;
            let session = std::sync::Arc::new(session::Session::acquire()?);
            let mut settings = settings::Settings::load(&path)?;
            if let Some(curve) = curve {
                settings.mode = curve;
            }
            tray::run(session, settings, &path, options.config.as_deref())
        }
        cli::Command::Run { curve, quiet } => {
            let settings = settings::Settings::load(&path()?)?;
            controller::run(curve, settings.points(curve), quiet)
        }
        cli::Command::Inspect => controller::inspect(),
        cli::Command::Test { curve } => {
            let settings = settings::Settings::load(&path()?)?;
            controller::hardware_test(curve, settings.points(curve))
        }
        cli::Command::Stop => session::stop(),
        cli::Command::Help(help) => {
            println!("{help}");
            Ok(())
        }
        cli::Command::Version => {
            println!("padfan {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        cli::Command::Curves { temperature } => {
            let settings = settings::Settings::load(&path()?)?;
            cli::print_curves(temperature, &settings.custom);
            Ok(())
        }
        cli::Command::Custom { points } => {
            let path = path()?;
            let _session = points
                .as_ref()
                .map(|_| session::Session::acquire())
                .transpose()?;
            let mut settings = settings::Settings::load(&path)?;
            if let Some(points) = points {
                settings.custom = points;
                settings.save(&path)?;
            }
            println!("{}", settings::format_points(&settings.custom));
            Ok(())
        }
    }
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("padfan requires Windows and the ASUS/Razer device interfaces");
    std::process::ExitCode::FAILURE
}
