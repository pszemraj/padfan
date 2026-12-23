//! Command-line parsing and hardware-free curve previews.

use crate::curve::Curve;
use std::path::PathBuf;

/// Parsed command and optional settings file override.
#[derive(Debug, PartialEq)]
pub(crate) struct Options {
    pub(crate) command: Command,
    pub(crate) config: Option<PathBuf>,
}

/// Operations accepted by the command-line interface, with parsed command options.
#[derive(Debug, PartialEq)]
pub(crate) enum Command {
    Tray {
        curve: Option<Curve>,
    },
    Run {
        curve: Curve,
        quiet: bool,
    },
    Inspect,
    Test {
        curve: Curve,
    },
    Stop,
    Curves {
        temperature: Option<f64>,
    },
    Custom {
        points: Option<Vec<crate::curve::Point>>,
    },
    Help(&'static str),
    Version,
}

const HELP: &str = "padfan — ASUS CPU temperature control for the Razer Laptop Cooling Pad

Usage: padfan [COMMAND] [OPTIONS]

Commands:
  tray      Open the tray app (default command)
  run       Control the pad from the command line
  inspect   Read temperature, feedback, brightness and saved fan presets
  curves    Preview fan curves without accessing hardware
  custom    Show or set the user-defined Custom curve
  test      Brief reversible fan test, then restore starting RPM
  stop      Stop this session's controller; leave last demand in place

Options:
  -h, --help       Show help; use COMMAND --help for details
  -V, --version    Show package version
  --config PATH    Use a different settings file

Examples:
  padfan run --curve quiet
  padfan run --curve aggressive --quiet
  padfan curves --temperature 92";

const RUN_HELP: &str = "Usage: padfan run [--curve NAME] [-q|--quiet]

  --curve NAME   quiet, medium, aggressive or custom (default: aggressive)
  -q, --quiet    Suppress output and launch without attaching a console
  -h, --help     Show this help

The quiet curve holds 500 RPM through 50 C, then reaches 1000 at 85 C,
1950 at 90 C, and 2550 at 100 C. Compare all curves with padfan curves.
--quiet controls output, independently of --curve quiet.
Stop with Ctrl+C or padfan stop. Stopping retains the last fan demand.";

const TRAY_HELP: &str = "Usage: padfan tray [--curve NAME]

Click the tray icon for live status and fan modes; right-click it for a menu.
Edit custom curve opens a graph of Custom, which starts as a copy of Medium.
The selected mode and Custom points are remembered in the settings file.

  --curve NAME   Override the remembered mode for this launch
  -h, --help     Show this help";

const TEST_HELP: &str = "Usage: padfan test [--curve NAME]

  --curve NAME   Curve used by the short control-loop exercise (default: aggressive)
  -h, --help     Show this help

The test restores starting RPM and verifies state on a reopened handle.
It refuses curve demands below starting RPM. Stop with padfan stop or
Ctrl+C and allow restoration to finish; do not kill the process.";

const CURVES_HELP: &str = "Usage: padfan curves [--temperature CELSIUS]

  --temperature CELSIUS   Preview all curves at one temperature
  -h, --help              Show this help

Without a temperature, print a comparison table. This command accesses
no hardware and does not start a controller.";

const CUSTOM_HELP: &str = "Usage: padfan custom [--points POINTS]

  --points POINTS   Set Custom as temperature:RPM pairs, separated by commas
  -h, --help        Show this help

Example: padfan custom --points 40:1000,90:2200,100:2200
Without --points, show the saved Custom points. Custom starts as Medium.
Stop the running app before changing its file from the command line.";

/// Parses `args`, which excludes the executable name.
///
/// # Returns
///
/// The selected command and optional settings file path. An empty argument list
/// selects the tray application.
///
/// # Errors
///
/// Returns an error message for unknown commands or options, missing values,
/// invalid preset names, non-finite preview temperatures or invalid Custom points.
pub(crate) fn parse(args: &[String]) -> Result<Options, String> {
    let mut tail = Vec::new();
    let mut config = None;
    let mut input = args.iter();
    while let Some(arg) = input.next() {
        if arg == "--config" {
            let path = input
                .next()
                .filter(|path| !path.is_empty() && !path.starts_with('-'))
                .ok_or("--config requires a path")?;
            config = Some(PathBuf::from(path));
        } else if let Some(path) = arg.strip_prefix("--config=") {
            if path.is_empty() {
                return Err("--config requires a path".into());
            }
            config = Some(PathBuf::from(path));
        } else {
            tail.push(arg.clone());
        }
    }
    let command = parse_command(&tail)?;
    Ok(Options { command, config })
}

fn parse_command(args: &[String]) -> Result<Command, String> {
    if args.len() == 1 {
        match args[0].as_str() {
            "-h" | "--help" => return Ok(Command::Help(HELP)),
            "-V" | "--version" => return Ok(Command::Version),
            _ => {}
        }
    }
    let (name, tail) = match args.first() {
        Some(first) if !first.starts_with('-') => (first.as_str(), &args[1..]),
        _ => ("tray", args),
    };
    let help = match name {
        "run" => RUN_HELP,
        "tray" => TRAY_HELP,
        "test" => TEST_HELP,
        "curves" => CURVES_HELP,
        "custom" => CUSTOM_HELP,
        "inspect" => "Usage: padfan inspect\n\nRead device state without changing settings.",
        "stop" => {
            "Usage: padfan stop\n\nSignal this session's controller; leave last demand in place."
        }
        _ => return Err(format!("unknown command '{name}'")),
    };
    let mut curve = None;
    let mut quiet = false;
    let mut temperature = None;
    let mut points = None;
    let mut args = tail.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        let (option, inline) = arg
            .split_once('=')
            .map_or((arg, None), |(key, value)| (key, Some(value)));
        match option {
            "-h" | "--help" if inline.is_none() => return Ok(Command::Help(help)),
            "-q" | "--quiet" if name == "run" && inline.is_none() => quiet = true,
            "--curve" if name == "run" || name == "test" || name == "tray" => {
                let value = inline
                    .or_else(|| args.next())
                    .ok_or("--curve requires a preset name")?;
                curve = Some(value.parse()?);
            }
            "--temperature" if name == "curves" => {
                let value = inline
                    .or_else(|| args.next())
                    .ok_or("--temperature requires degrees Celsius")?;
                temperature = Some(
                    value
                        .parse::<f64>()
                        .ok()
                        .filter(|value| value.is_finite())
                        .ok_or_else(|| format!("invalid temperature '{value}'"))?,
                );
            }
            "--points" if name == "custom" => {
                let text = inline
                    .or_else(|| args.next())
                    .ok_or("--points requires temperature:RPM pairs")?;
                points = Some(crate::settings::parse_points(text)?);
            }
            _ => return Err(format!("unexpected argument '{arg}' for {name}")),
        }
    }
    Ok(match name {
        "tray" => Command::Tray { curve },
        "run" => Command::Run {
            curve: curve.unwrap_or(Curve::Aggressive),
            quiet,
        },
        "test" => Command::Test {
            curve: curve.unwrap_or(Curve::Aggressive),
        },
        "curves" => Command::Curves { temperature },
        "custom" => Command::Custom { points },
        "inspect" => Command::Inspect,
        "stop" => Command::Stop,
        _ => unreachable!(),
    })
}

/// Prints preset demands in RPM without accessing hardware.
///
/// # Arguments
///
/// * `temperature` - A finite temperature in degrees Celsius, or `None` for a
///   comparison table at several temperatures.
/// * `custom` - At least two validated control points for the user-defined curve,
///   ordered by increasing temperature.
pub(crate) fn print_curves(temperature: Option<f64>, custom: &[crate::curve::Point]) {
    println!("CPU C     quiet    medium  aggressive    custom (RPM)");
    let temperatures = temperature.map_or_else(
        || vec![40.0, 50.0, 55.0, 65.0, 80.0, 85.0, 90.0, 95.0, 100.0],
        |value| vec![value],
    );
    for temp in temperatures {
        println!(
            "{temp:5.1}     {:4}      {:4}        {:4}      {:4}",
            Curve::Quiet.rpm(temp),
            Curve::Medium.rpm(temp),
            Curve::Aggressive.rpm(temp),
            crate::curve::interpolate(custom, temp)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Command, String> {
        parse(&args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>())
            .map(|options| options.command)
    }

    #[test]
    fn default_and_explicit_curve_selection() {
        assert_eq!(parsed(&[]).unwrap(), Command::Tray { curve: None });
        assert_eq!(
            parsed(&["run", "--quiet", "--curve", "quiet"]).unwrap(),
            Command::Run {
                curve: Curve::Quiet,
                quiet: true
            }
        );
        assert_eq!(
            parsed(&["run", "--curve=aggressive", "-q"]).unwrap(),
            Command::Run {
                curve: Curve::Aggressive,
                quiet: true
            }
        );
        assert_eq!(
            parsed(&["test", "--curve", "quiet"]).unwrap(),
            Command::Test {
                curve: Curve::Quiet
            }
        );
        assert_eq!(
            parsed(&["curves", "--temperature", "92.5"]).unwrap(),
            Command::Curves {
                temperature: Some(92.5)
            }
        );
    }

    #[test]
    fn rejects_invalid_commands_and_values_before_hardware_access() {
        for args in [
            &["run", "--curve"][..],
            &["run", "--curve", "fast"],
            &["inspect", "--curve", "quiet"],
            &["stop", "--quiet"],
            &["curves", "--temperature", "NaN"],
            &["curves", "--temperature", "inf"],
            &["curves", "--temperature"],
            &["run", "--wat"],
            &["typo"],
        ] {
            assert!(parsed(args).is_err(), "{args:?}");
        }
        assert!(matches!(
            parsed(&["run", "--help"]).unwrap(),
            Command::Help(_)
        ));
        assert_eq!(parsed(&["--version"]).unwrap(), Command::Version);
    }

    #[test]
    fn tray_custom_and_config_options() {
        assert_eq!(
            parsed(&["tray", "--curve", "custom"]).unwrap(),
            Command::Tray {
                curve: Some(Curve::Custom)
            }
        );
        assert_eq!(
            parsed(&["--curve=quiet"]).unwrap(),
            Command::Tray {
                curve: Some(Curve::Quiet)
            }
        );
        let options = parse(&[
            "--config=custom-test.txt".into(),
            "custom".into(),
            "--points".into(),
            "40:500,100:2700".into(),
        ])
        .unwrap();
        assert_eq!(options.config, Some(PathBuf::from("custom-test.txt")));
        assert_eq!(
            options.command,
            Command::Custom {
                points: Some(vec![(40.0, 500), (100.0, 2700)])
            }
        );
        assert!(parsed(&["--config"]).is_err());
        assert!(parsed(&["--config", "--help"]).is_err());
        assert!(parsed(&["--config", "--version"]).is_err());
        assert!(parsed(&["--config="]).is_err());
    }
}
