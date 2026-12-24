//! What the controller is doing, in the words shown by the tray.

/// The reason the controller cannot currently follow the CPU temperature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    /// No cooling pad is connected.
    PadMissing,
    /// The connected pad rejected or failed a request.
    Pad,
    /// The CPU temperature could not be read.
    Sensor,
}

impl Fault {
    /// Names this fault in a few words.
    ///
    /// # Returns
    ///
    /// A headline for the panel, which also begins the status line.
    pub(crate) fn headline(self) -> &'static str {
        match self {
            Self::PadMissing => "Cooling pad not found, retrying",
            Self::Pad => "Cooling pad not responding, retrying",
            Self::Sensor => "CPU temperature unavailable",
        }
    }
}

/// The latest controller sample.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Status {
    /// CPU temperature in degrees Celsius, if the last read succeeded.
    pub(crate) temperature: Option<i32>,
    /// Last fan demand acknowledged by the connected pad.
    pub(crate) rpm: Option<u16>,
    /// Current fault and its underlying error message.
    pub(crate) fault: Option<(Fault, String)>,
}

impl Status {
    /// Summarizes this sample in one line.
    ///
    /// # Returns
    ///
    /// The fault if there is one, otherwise the temperature and target speed.
    pub(crate) fn line(&self) -> String {
        let fault = self.fault.as_ref().map(|(fault, _)| *fault);
        match (fault, self.temperature, self.rpm) {
            (Some(fault @ Fault::Sensor), _, Some(rpm)) => {
                format!("{}, holding {rpm} RPM", fault.headline())
            }
            (Some(fault), ..) => fault.headline().into(),
            (None, Some(celsius), Some(rpm)) => format!("CPU {celsius} °C · target {rpm} RPM"),
            (None, ..) => "Starting…".into(),
        }
    }

    /// Builds the notification-area tooltip for the selected `mode` label.
    ///
    /// # Returns
    ///
    /// The mode and status on separate lines.
    pub(crate) fn tooltip(&self, mode: &str) -> String {
        format!("padfan – {mode}\n{}", self.line())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_has_a_distinct_line_that_fits_the_tooltip() {
        let status = |temperature, rpm, fault: Option<Fault>| Status {
            temperature,
            rpm,
            fault: fault.map(|fault| (fault, "detail".into())),
        };
        for (status, expected) in [
            (Status::default(), "Starting…"),
            (
                status(Some(71), Some(2450), None),
                "CPU 71 °C · target 2450 RPM",
            ),
            (
                status(Some(71), None, Some(Fault::PadMissing)),
                "Cooling pad not found, retrying",
            ),
            (
                status(Some(71), None, Some(Fault::Pad)),
                "Cooling pad not responding, retrying",
            ),
            (
                status(None, Some(2450), Some(Fault::Sensor)),
                "CPU temperature unavailable, holding 2450 RPM",
            ),
            (
                status(None, None, Some(Fault::Sensor)),
                "CPU temperature unavailable",
            ),
        ] {
            assert_eq!(status.line(), expected);
            // The shell field holds 128 UTF-16 units including the terminator.
            assert!(status.tooltip("Aggressive").encode_utf16().count() < 128);
        }
    }
}
