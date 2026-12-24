//! Fan curve presets and last-good-demand tracking.

/// A curve control point containing temperature in degrees Celsius and fan RPM.
pub(crate) type Point = (f64, u16);

/// Names of the selectable fan curve profiles, including the user-defined Custom profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Curve {
    Quiet,
    Medium,
    Aggressive,
    Custom,
}

impl Curve {
    pub(crate) const ALL: [Self; 4] = [Self::Quiet, Self::Medium, Self::Aggressive, Self::Custom];

    /// Names this profile for command-line arguments and settings.
    ///
    /// # Returns
    ///
    /// The lowercase profile name.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Quiet => "quiet",
            Self::Medium => "medium",
            Self::Aggressive => "aggressive",
            Self::Custom => "custom",
        }
    }

    /// Names this profile for the tray, panel and tooltip.
    ///
    /// # Returns
    ///
    /// The capitalized profile name.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Quiet => "Quiet",
            Self::Medium => "Medium",
            Self::Aggressive => "Aggressive",
            Self::Custom => "Custom",
        }
    }

    /// Retrieves the built-in points for this profile.
    ///
    /// # Returns
    ///
    /// The points in ascending temperature order. Custom returns Medium's points
    /// as its initial default, before any user edits.
    pub(crate) fn points(self) -> &'static [Point] {
        match self {
            Self::Quiet => &[
                (40.0, 500),
                (50.0, 500),
                (85.0, 1000),
                (90.0, 1951),
                (100.0, 2569),
            ],
            Self::Medium | Self::Custom => &[(40.0, 1000), (90.0, 2200), (100.0, 2200)],
            Self::Aggressive => &[(40.0, 1000), (55.0, 2000), (80.0, 2700), (100.0, 2700)],
        }
    }

    /// Evaluates the built-in curve at `celsius`, clamping to its endpoint temperatures.
    /// Custom uses the initial Medium curve.
    ///
    /// # Returns
    ///
    /// A demand in `500..=2700` RPM, rounded to the nearest 50 RPM after interpolation.
    ///
    /// # Panics
    ///
    /// Panics if `celsius` is NaN.
    pub(crate) fn rpm(self, celsius: f64) -> u16 {
        interpolate(self.points(), celsius)
    }
}

impl std::str::FromStr for Curve {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|curve| curve.name() == value)
            .ok_or_else(|| {
                format!("unknown curve '{value}'; choose quiet, medium, aggressive or custom")
            })
    }
}

/// Finds the speed on a curve's line before rounding it to a demand the pad accepts.
///
/// # Arguments
///
/// * `points` - At least two points with strictly increasing finite temperatures.
/// * `celsius` - The temperature in degrees Celsius to evaluate.
///
/// # Returns
///
/// The interpolated speed in RPM, clamped to the endpoints outside the curve.
///
/// # Panics
///
/// Panics if the curve has fewer than two points, its endpoint temperatures are
/// invalid clamp bounds, or no interpolation segment matches the temperature
/// (including when `celsius` is NaN).
pub(crate) fn exact(points: &[Point], celsius: f64) -> f64 {
    let celsius = celsius.clamp(points[0].0, points[points.len() - 1].0);
    let segment = points.windows(2).find(|pair| celsius <= pair[1].0).unwrap();
    let (low_temp, low_rpm) = segment[0];
    let (high_temp, high_rpm) = segment[1];
    f64::from(low_rpm)
        + (celsius - low_temp) * (f64::from(high_rpm) - f64::from(low_rpm)) / (high_temp - low_temp)
}

/// Interpolates a validated curve and clamps temperatures outside it to its endpoints.
///
/// # Arguments
///
/// * `points` - At least two points with strictly increasing finite temperatures
///   and RPM values in `500..=2700`.
/// * `celsius` - The temperature in degrees Celsius to evaluate.
///
/// # Returns
///
/// The interpolated demand rounded to the nearest 50 RPM.
///
/// # Panics
///
/// Panics if `points` and `celsius` violate [`exact`]'s preconditions. Unvalidated
/// RPM values can also overflow during rounding in debug builds.
pub(crate) fn interpolate(points: &[Point], celsius: f64) -> u16 {
    (exact(points, celsius) / 50.0).round() as u16 * 50
}

/// Tracks the active curve, last valid fan demand, and last acknowledged demand.
pub(crate) struct Demand {
    points: Vec<Point>,
    last_good: Option<u16>,
    applied: Option<u16>,
}

impl Demand {
    /// Starts tracking `points`, which must meet the preconditions of [`interpolate`].
    ///
    /// # Returns
    ///
    /// A tracker with no valid temperature or acknowledged demand yet.
    pub(crate) fn new(points: Vec<Point>) -> Self {
        Self {
            points,
            last_good: None,
            applied: None,
        }
    }

    /// Replaces the curve with `points`, which must meet the preconditions of
    /// [`interpolate`]. The last good demand is retained until a valid temperature arrives.
    pub(crate) fn set_points(&mut self, points: Vec<Point>) {
        self.points = points;
    }

    /// Updates the demand from `celsius` when it is in `1..=125` degrees Celsius.
    /// Missing and out-of-range ASUS readings retain the previous demand.
    pub(crate) fn sample(&mut self, celsius: Option<i32>) {
        if let Some(value) = celsius.filter(|value| (1..=125).contains(value)) {
            self.last_good = Some(interpolate(&self.points, f64::from(value)));
        }
    }

    /// Checks whether a fan demand still needs to be applied.
    ///
    /// # Returns
    ///
    /// The last good demand in RPM if it differs from the last acknowledged demand,
    /// including after reconnect or resume. Otherwise returns `None`.
    pub(crate) fn pending(&self) -> Option<u16> {
        self.last_good.filter(|value| Some(*value) != self.applied)
    }

    /// Reports the demand the connected pad is holding.
    ///
    /// # Returns
    ///
    /// The last acknowledged demand in RPM, or `None` since the last reconnect.
    pub(crate) fn applied(&self) -> Option<u16> {
        self.applied
    }

    /// Records a successfully acknowledged RPM demand.
    pub(crate) fn acknowledge(&mut self, rpm: u16) {
        self.applied = Some(rpm);
    }

    /// Requests reapplication while retaining the last good demand.
    pub(crate) fn reconnect(&mut self) {
        self.applied = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_interpolation_clamping_and_rounding() {
        for (temp, expected) in [
            (-20.0, 1000),
            (40.0, 1000),
            (55.0, 2000),
            (80.0, 2700),
            (100.0, 2700),
            (150.0, 2700),
            (47.5, 1500),
            (65.0, 2300),
            (40.374, 1000),
            (40.375, 1050),
            (40.376, 1050),
        ] {
            assert_eq!(Curve::Aggressive.rpm(temp), expected, "{temp} C");
        }
        for temp in 1..=125 {
            for curve in Curve::ALL {
                let value = curve.rpm(f64::from(temp));
                assert!((500..=2700).contains(&value));
                assert_eq!(value % 50, 0);
            }
        }
    }

    #[test]
    fn missing_temperature_never_becomes_a_cold_demand() {
        let mut demand = Demand::new(Curve::Aggressive.points().to_vec());
        for sample in [None, Some(0), Some(-1), Some(126), Some(i32::MAX)] {
            demand.sample(sample);
            assert_eq!(demand.pending(), None);
        }
        demand.sample(Some(92));
        assert_eq!(demand.pending(), Some(2700));
        demand.acknowledge(2700);
        for sample in [None, Some(0), Some(126)] {
            demand.sample(sample);
            assert_eq!(demand.pending(), None);
        }
        demand.reconnect();
        assert_eq!(demand.pending(), Some(2700));
        demand.acknowledge(2700);
        demand.sample(Some(91));
        assert_eq!(demand.pending(), None);
        demand.sample(Some(55));
        assert_eq!(demand.pending(), Some(2000));
    }

    #[test]
    fn quiet_delays_final_ramp_until_above_ninety() {
        assert_eq!(Curve::Quiet.rpm(40.0), 500);
        assert_eq!(Curve::Quiet.rpm(50.0), 500);
        assert_eq!(Curve::Quiet.rpm(85.0), 1000);
        assert_eq!(Curve::Quiet.rpm(90.0), 1950);
        assert_eq!(Curve::Quiet.rpm(92.0), 2050);
        assert_eq!(Curve::Quiet.rpm(95.0), 2250);
        assert_eq!(Curve::Quiet.rpm(100.0), 2550);
        for temp in 1..=125 {
            let temp = f64::from(temp);
            if temp <= 90.0 {
                assert!(Curve::Quiet.rpm(temp) <= Curve::Medium.rpm(temp));
            }
            assert!(Curve::Quiet.rpm(temp) <= Curve::Aggressive.rpm(temp));
            assert!(Curve::Medium.rpm(temp) <= Curve::Aggressive.rpm(temp));
        }
    }

    #[test]
    fn selected_curve_survives_missing_samples_and_reconnection() {
        let mut demand = Demand::new(Curve::Quiet.points().to_vec());
        demand.sample(Some(90));
        assert_eq!(demand.pending(), Some(1950));
        demand.acknowledge(1950);
        demand.sample(None);
        demand.reconnect();
        assert_eq!(demand.pending(), Some(1950));
        assert_eq!(Curve::Medium.rpm(90.0), 2200);
        assert_eq!(Curve::Medium.rpm(100.0), 2200);
    }

    #[test]
    fn changing_curve_holds_last_demand_during_temperature_loss() {
        let mut demand = Demand::new(Curve::Quiet.points().to_vec());
        demand.sample(Some(90));
        demand.acknowledge(1950);
        demand.set_points(Curve::Medium.points().to_vec());
        demand.sample(None);
        assert_eq!(demand.pending(), None);
        demand.reconnect();
        assert_eq!(demand.pending(), Some(1950));
        demand.acknowledge(1950);
        demand.sample(Some(90));
        assert_eq!(demand.pending(), Some(2200));
    }
}
