//! Selected tray mode and the user-editable Custom curve.

use std::io;
use std::num::IntErrorKind;
use std::path::{Path, PathBuf};

use crate::curve::{Curve, Point};

/// The remembered tray profile and editable Custom curve.
///
/// The default is Aggressive with Custom initialized to Medium's points.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Settings {
    pub(crate) mode: Curve,
    pub(crate) custom: Vec<Point>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Curve::Aggressive,
            custom: Curve::Medium.points().to_vec(),
        }
    }
}

impl Settings {
    /// Loads settings from `path`, applying defaults to keys absent from the file.
    ///
    /// # Returns
    ///
    /// The loaded settings, or the default settings if the file is absent.
    ///
    /// # Errors
    ///
    /// Returns file read errors or [`io::ErrorKind::InvalidData`] for invalid UTF-8,
    /// unrecognized keys, or malformed mode and curve values.
    pub(crate) fn load(path: &Path) -> io::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut settings = Self::default();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            if let Some(value) = line.strip_prefix("mode=") {
                settings.mode = value.parse().map_err(invalid)?;
            } else if let Some(value) = line.strip_prefix("custom=") {
                settings.custom = parse_points(value).map_err(invalid)?;
            } else {
                return Err(invalid("expected mode= or custom="));
            }
        }
        Ok(settings)
    }

    /// Saves mode and Custom points to `path`, creating its parent if needed.
    /// The Custom points must already be validated by the caller.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the settings file has been written.
    ///
    /// # Errors
    ///
    /// Returns filesystem errors encountered creating the directory or writing the file.
    pub(crate) fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            path,
            format!(
                "mode={}\ncustom={}\n",
                self.mode.name(),
                format_points(&self.custom).replace('\n', ",")
            ),
        )
    }

    /// Retrieves the effective curve for `mode`.
    ///
    /// # Returns
    ///
    /// An owned copy of the stored Custom points or the requested built-in curve's points.
    pub(crate) fn points(&self, mode: Curve) -> Vec<Point> {
        if mode == Curve::Custom {
            self.custom.clone()
        } else {
            mode.points().to_vec()
        }
    }
}

/// Resolves the default settings location from the `APPDATA` environment variable.
///
/// # Returns
///
/// The path `%APPDATA%/padfan/settings.txt`.
///
/// # Errors
///
/// Returns [`io::ErrorKind::NotFound`] if `APPDATA` is unset.
pub(crate) fn default_path() -> io::Result<PathBuf> {
    std::env::var_os("APPDATA")
        .map(|root| PathBuf::from(root).join("padfan").join("settings.txt"))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "APPDATA is not set; use --config PATH",
            )
        })
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// Parses comma-separated or newline-separated `temperature:RPM` pairs from `text`,
/// ignoring empty entries and surrounding whitespace.
///
/// # Returns
///
/// At least two points with strictly increasing finite temperatures in `1..=125`
/// degrees Celsius and whole-number RPM values in `500..=2700`.
///
/// # Errors
///
/// Returns an explanation if a pair is malformed, a value is out of range,
/// temperatures fail to increase strictly, or fewer than two points are provided.
pub(crate) fn parse_points(text: &str) -> Result<Vec<Point>, String> {
    let mut points = Vec::new();
    for item in text
        .split([',', '\n'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
    {
        let (temp, rpm) = item
            .split_once(':')
            .ok_or("use temperature:RPM, one point per line")?;
        let temp = temp
            .trim()
            .parse::<f64>()
            .map_err(|_| "temperature must be a number")?;
        const RPM_RANGE: &str = "RPM must be between 500 and 2700; fan-off is not supported";
        let rpm = rpm
            .trim()
            .parse::<u16>()
            .map_err(|error| match error.kind() {
                IntErrorKind::PosOverflow => RPM_RANGE,
                _ => "RPM must be a whole number",
            })?;
        if !temp.is_finite() || !(1.0..=125.0).contains(&temp) {
            return Err("temperatures must be between 1 and 125 °C".into());
        }
        if !(500..=2700).contains(&rpm) {
            return Err(RPM_RANGE.into());
        }
        if points.last().is_some_and(|&(previous, _)| temp <= previous) {
            return Err("temperatures must be in increasing order".into());
        }
        points.push((temp, rpm));
    }
    if points.len() < 2 {
        return Err("enter at least two temperature:RPM points".into());
    }
    Ok(points)
}

/// Formats `points` for the Custom editor.
///
/// # Returns
///
/// A string containing one `temperature:RPM` pair per line with no trailing newline.
pub(crate) fn format_points(points: &[Point]) -> String {
    points
        .iter()
        .map(|(temp, rpm)| format!("{temp}:{rpm}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_custom_is_medium_and_config_survives_reopen() {
        let path = std::env::temp_dir().join(format!(
            "padfan-settings-{}-{}.txt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut settings = Settings::load(&path).unwrap();
        assert_eq!(settings.custom, Curve::Medium.points());
        settings.mode = Curve::Custom;
        settings.custom = parse_points("40:750\n70:1600\n100:2600").unwrap();
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        settings.mode = Curve::Quiet;
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn custom_curve_rejects_invalid_temperatures_and_fan_off() {
        for text in [
            "40:1000",
            "NaN:1000,100:2700",
            "40:0,100:2700",
            "40:1000,40:2000",
            "50:1000,40:2000",
            "0:500,100:2700",
            "40:500,100:2750",
        ] {
            assert!(parse_points(text).is_err(), "{text}");
        }
        let points = parse_points("40:2000,100:1000").unwrap();
        assert_eq!(crate::curve::interpolate(&points, 70.0), 1500);
        for (rpm, expected) in [
            ("2750", "between 500 and 2700"),
            ("99999", "between 500 and 2700"),
            ("1500.5", "whole number"),
        ] {
            let error = parse_points(&format!("40:1000,90:{rpm}")).unwrap_err();
            assert!(error.contains(expected), "{rpm}: {error}");
        }
    }
}
