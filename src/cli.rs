//! Command-line parsing and hardware-free curve previews.

use crate::curve::Curve;

#[derive(Debug, PartialEq)]
pub(crate) enum Command {
    Run { curve: Curve, quiet: bool },
    Inspect,
    Test { curve: Curve },
    Stop,
    Curves { temperature: Option<f64> },
    Help(&'static str),
    Version,
}

const HELP: &str = "padfan — ASUS CPU temperature control for the Razer Laptop Cooling Pad

Usage: padfan [COMMAND] [OPTIONS]

Commands:
  run       Control the pad (default command)
  inspect   Read temperature, feedback, brightness and saved fan presets
  curves    Preview fan curves without accessing hardware
  test      Brief reversible fan test, then restore starting RPM
  stop      Stop this session's controller; leave last demand in place

Options:
  -h, --help       Show help; use COMMAND --help for details
  -V, --version    Show package version

Examples:
  padfan run --curve quiet
  padfan run --curve aggressive --quiet
  padfan curves --temperature 92";

const RUN_HELP: &str = "Usage: padfan run [--curve NAME] [-q|--quiet]

  --curve NAME   quiet, medium or aggressive (default: aggressive)
  -q, --quiet    Suppress output and launch without attaching a console
  -h, --help     Show this help

The quiet curve reproduces the saved custom Synapse CPU Quiet profile:
500 RPM through 50 C, 1000 at 85 C, 1950 at 90 C, and 2550 at 100 C.
--quiet controls output, independently of --curve.
Stop with Ctrl+C or padfan stop. Stopping retains the last fan demand.";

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

/// Parses arguments excluding the executable name. Returns an error message
/// for unknown commands/options, missing values or invalid curve/temperature values.
pub(crate) fn parse(args: &[String]) -> Result<Command, String> {
    if args.len() == 1 {
        match args[0].as_str() {
            "-h" | "--help" => return Ok(Command::Help(HELP)),
            "-V" | "--version" => return Ok(Command::Version),
            _ => {}
        }
    }
    let (name, tail) = match args.first() {
        Some(first) if !first.starts_with('-') => (first.as_str(), &args[1..]),
        _ => ("run", args),
    };
    let help = match name {
        "run" => RUN_HELP,
        "test" => TEST_HELP,
        "curves" => CURVES_HELP,
        "inspect" => "Usage: padfan inspect\n\nRead device state without changing settings.",
        "stop" => {
            "Usage: padfan stop\n\nSignal this session's controller; leave last demand in place."
        }
        _ => return Err(format!("unknown command '{name}'")),
    };
    let mut curve = Curve::Aggressive;
    let mut quiet = false;
    let mut temperature = None;
    let mut args = tail.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        let (option, inline) = arg
            .split_once('=')
            .map_or((arg, None), |(key, value)| (key, Some(value)));
        match option {
            "-h" | "--help" if inline.is_none() => return Ok(Command::Help(help)),
            "-q" | "--quiet" if name == "run" && inline.is_none() => quiet = true,
            "--curve" if name == "run" || name == "test" => {
                let value = inline
                    .or_else(|| args.next())
                    .ok_or("--curve requires a preset name")?;
                curve = value.parse()?;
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
            _ => return Err(format!("unexpected argument '{arg}' for {name}")),
        }
    }
    Ok(match name {
        "run" => Command::Run { curve, quiet },
        "test" => Command::Test { curve },
        "curves" => Command::Curves { temperature },
        "inspect" => Command::Inspect,
        "stop" => Command::Stop,
        _ => unreachable!(),
    })
}

/// Prints all presets at `temperature`, or a comparison table when None.
/// This function performs no device access.
pub(crate) fn print_curves(temperature: Option<f64>) {
    println!("CPU C     quiet    medium  aggressive (RPM)");
    let temperatures = temperature.map_or_else(
        || vec![40.0, 50.0, 55.0, 65.0, 80.0, 85.0, 90.0, 95.0, 100.0],
        |value| vec![value],
    );
    for temp in temperatures {
        println!(
            "{temp:5.1}     {:4}      {:4}        {:4}",
            Curve::Quiet.rpm(temp),
            Curve::Medium.rpm(temp),
            Curve::Aggressive.rpm(temp)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Command, String> {
        parse(&args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn default_and_explicit_curve_selection() {
        assert_eq!(
            parsed(&[]).unwrap(),
            Command::Run {
                curve: Curve::Aggressive,
                quiet: false
            }
        );
        assert_eq!(
            parsed(&["run", "--quiet", "--curve", "quiet"]).unwrap(),
            Command::Run {
                curve: Curve::Quiet,
                quiet: true
            }
        );
        assert_eq!(
            parsed(&["--curve=aggressive", "-q"]).unwrap(),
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
}
