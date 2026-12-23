//! Fixed Performance curve and last-good-demand tracking.

/// Interpolates finite degrees Celsius, clamps, and rounds to 50 RPM.
/// Returns 1000..=2700 RPM.
pub(crate) fn rpm(celsius: f64) -> u16 {
    let raw = if celsius <= 55.0 {
        1000.0 + (celsius.clamp(40.0, 55.0) - 40.0) * 1000.0 / 15.0
    } else {
        2000.0 + (celsius.clamp(55.0, 80.0) - 55.0) * 700.0 / 25.0
    };
    (raw / 50.0).round() as u16 * 50
}

#[derive(Default)]
pub(crate) struct Demand {
    last_good: Option<u16>,
    applied: Option<u16>,
}

impl Demand {
    /// Accepts a valid ASUS reading; unavailable/invalid readings retain demand.
    pub(crate) fn sample(&mut self, celsius: Option<i32>) {
        if let Some(value) = celsius.filter(|value| (1..=125).contains(value)) {
            self.last_good = Some(rpm(f64::from(value)));
        }
    }

    /// Returns changed demand, or retained demand after reconnect/resume.
    pub(crate) fn pending(&self) -> Option<u16> {
        self.last_good.filter(|value| Some(*value) != self.applied)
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
            assert_eq!(rpm(temp), expected, "{temp} C");
        }
        for temp in 1..=125 {
            let value = rpm(f64::from(temp));
            assert!((1000..=2700).contains(&value));
            assert_eq!(value % 50, 0);
        }
    }

    #[test]
    fn missing_temperature_never_becomes_a_cold_demand() {
        let mut demand = Demand::default();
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
}
