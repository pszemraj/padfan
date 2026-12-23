#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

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
    let quiet = args.iter().any(|arg| arg == "--quiet");
    session::console(quiet);
    let result = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] | ["run"] => controller::run(false),
        ["run", "--quiet"] => controller::run(true),
        ["inspect"] => controller::inspect(),
        ["test"] => controller::hardware_test(),
        ["stop"] => session::stop(),
        ["--help"] | ["-h"] => {
            println!(
                "padfan run [--quiet]  Control the external pad from ASUS CPU temperature\npadfan inspect        Read temperature, feedback, brightness and presets\npadfan test           Brief reversible increase, then restore starting RPM\npadfan stop           Stop this session's controller; retain last demand"
            );
            Ok(())
        }
        _ => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "use padfan --help",
        )),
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
