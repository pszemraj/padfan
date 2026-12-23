#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(any(windows, test))]
mod cli;
#[cfg(windows)]
mod controller;
#[cfg(any(windows, test))]
mod curve;
#[cfg(windows)]
mod hardware;
#[cfg(any(windows, test))]
mod protocol;
#[cfg(windows)]
mod session;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match cli::parse(&args) {
        Ok(command) => command,
        Err(error) => {
            session::console(false);
            eprintln!("padfan: {error}\nUse padfan --help for usage.");
            return std::process::ExitCode::from(2);
        }
    };
    let quiet = matches!(command, cli::Command::Run { quiet: true, .. });
    session::console(quiet);
    let result = match command {
        cli::Command::Run { curve, quiet } => controller::run(curve, quiet),
        cli::Command::Inspect => controller::inspect(),
        cli::Command::Test { curve } => controller::hardware_test(curve),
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
            cli::print_curves(temperature);
            Ok(())
        }
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            if !quiet {
                eprintln!("padfan: {error}");
            }
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("padfan requires Windows and the ASUS/Razer device interfaces");
    std::process::ExitCode::FAILURE
}
