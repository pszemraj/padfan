//! One-second temperature control and the short, reversible physical test.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use crate::curve::{Curve, Demand, Point};
use crate::hardware::{Cpu, Pad};
use crate::session::{self, ResumeNotification, Session};
use crate::status::{Fault, Status};

/// The controller's channels to and from the tray.
pub(crate) struct Link {
    /// Profile names and validated curve points. Dropping all senders requests shutdown.
    pub(crate) updates: Receiver<(Curve, Vec<Point>)>,
    /// Receives each sample that differs from the previous one.
    pub(crate) status: Sender<Status>,
}

/// Reads and prints CPU temperature, controller feedback, brightness and saved presets.
/// No fan-demand, brightness or preset-setting commands are sent.
///
/// # Returns
///
/// `Ok(())` after all readings have been printed.
///
/// # Errors
///
/// Returns session-ownership errors, Windows device-access errors, or errors from
/// invalid temperature readings and unexpected HID replies.
pub(crate) fn inspect() -> io::Result<()> {
    let _session = Session::acquire()?;
    let cpu = Cpu::open()?;
    let mut pad = Pad::open()?;
    println!("ASUS CPU: {} C", cpu.temperature()?);
    println!("Controller feedback: {} RPM", pad.speed()?);
    println!("Brightness: {}", pad.brightness()?);
    println!("Saved presets: {:02X?}", pad.presets()?);
    Ok(())
}

/// Controls the pad from CPU temperature until a stop is requested.
/// Device loss is retried each second; unavailable temperatures retain demand.
///
/// # Arguments
///
/// * `curve` - Profile name used in status messages.
/// * `points` - Initial curve points meeting [`crate::curve::interpolate`]'s preconditions.
/// * `quiet` - Whether to suppress status and retry-error output.
///
/// # Returns
///
/// `Ok(())` after a stop request, leaving the last fan demand in place.
///
/// # Errors
///
/// Returns session-ownership, resume-registration or stop-event errors, or an
/// error if a known competing controller appears. Sensor and pad-access errors
/// during normal sampling are retried rather than returned.
///
/// # Panics
///
/// Panics if invalid `points` cause interpolation to panic when a valid reading arrives.
pub(crate) fn run(curve: Curve, points: Vec<Point>, quiet: bool) -> io::Result<()> {
    let session = Session::acquire()?;
    control_loop(&session, curve, points, quiet, None, None)
}

/// Runs the tray's controller and receives mode changes within the same process.
///
/// # Arguments
///
/// * `session` - Shared session guard retained by the UI through its cleanup.
/// * `curve` - Initial profile name.
/// * `points` - Initial points meeting [`crate::curve::interpolate`]'s preconditions.
/// * `link` - Channels carrying mode changes in and status out.
///
/// # Returns
///
/// `Ok(())` after a stop request or channel disconnection, retaining the last demand.
///
/// # Errors
///
/// Returns resume-registration or stop-event errors, or an error if a known
/// competing controller appears. Sensor and pad-access errors are retried.
///
/// # Panics
///
/// Panics if initial or received points violate interpolation preconditions when
/// a valid temperature is sampled.
pub(crate) fn run_updates(
    session: Arc<Session>,
    curve: Curve,
    points: Vec<Point>,
    link: Link,
) -> io::Result<()> {
    control_loop(&session, curve, points, true, None, Some(&link))
}

// The physical test uses a deadline and forbids commands below its starting RPM.
fn control_loop(
    session: &Session,
    mut curve: Curve,
    points: Vec<Point>,
    quiet: bool,
    test: Option<(Instant, u16)>,
    link: Option<&Link>,
) -> io::Result<()> {
    let resume = ResumeNotification::listen()?;
    let mut cpu = None;
    let mut pad: Option<Pad> = None;
    let mut demand = Demand::new(points);
    if !quiet {
        println!("Curve: {}", curve.name());
    }
    let mut last_error = String::new();
    let mut last_status = Status::default();
    let mut tested_demand = false;
    while !session.stopped(0)? && test.is_none_or(|(deadline, _)| Instant::now() < deadline) {
        if let Some(link) = link {
            loop {
                match link.updates.try_recv() {
                    Ok((mode, points)) => {
                        curve = mode;
                        demand.set_points(points);
                        if !quiet {
                            println!("Curve: {}", curve.name());
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
        }
        let tick = Instant::now();
        if resume.take_resume() {
            pad = None;
            cpu = None;
            demand.reconnect();
        }
        session::check_controllers()?;
        let temperature = (|| {
            if cpu.is_none() {
                cpu = Some(Cpu::open()?);
            }
            cpu.as_ref().unwrap().temperature()
        })();
        demand.sample(temperature.as_ref().ok().copied());
        if test.is_some()
            && let Err(error) = temperature
        {
            return Err(error);
        }
        if temperature.is_err() {
            cpu = None;
        }
        let result = (|| {
            if pad.is_none() {
                pad = Some(Pad::open()?);
                demand.reconnect();
                if !quiet {
                    println!("Cooling pad connected");
                }
            }
            let device = pad.as_mut().unwrap();
            // Brightness reads detect loss even when rounded demand stays constant.
            device.dark()?;
            if let Some(rpm) = demand.pending() {
                if test.is_some_and(|(_, starting)| rpm < starting) {
                    return Err(io::Error::other(
                        "test curve demand would be below starting RPM",
                    ));
                }
                device.demand(rpm)?;
                demand.acknowledge(rpm);
                tested_demand = true;
                if !quiet {
                    match &temperature {
                        Ok(temp) => println!("CPU {temp} C -> {rpm} RPM"),
                        Err(_) => println!("Temperature unavailable; reapplying {rpm} RPM"),
                    }
                }
            }
            Ok::<_, io::Error>(())
        })();
        let celsius = temperature.as_ref().ok().copied();
        let (error, fault) = match result {
            Err(error) => {
                if test.is_some() {
                    return Err(error);
                }
                pad = None;
                demand.reconnect();
                let fault = if error.kind() == io::ErrorKind::NotFound {
                    Fault::PadMissing
                } else {
                    Fault::Pad
                };
                (error.to_string(), Some((fault, error.to_string())))
            }
            Ok(()) => match temperature {
                Err(error) => (
                    format!("temperature unavailable; holding demand: {error}"),
                    Some((Fault::Sensor, error.to_string())),
                ),
                Ok(_) => (String::new(), None),
            },
        };
        if let Some(link) = link {
            let status = Status {
                temperature: celsius,
                rpm: demand.applied(),
                fault,
            };
            if status != last_status {
                // A closed channel means the tray is exiting and will stop this loop.
                let _ = link.status.send(status.clone());
                last_status = status;
            }
        }
        if !quiet && !error.is_empty() && error != last_error {
            eprintln!("{error}");
        }
        last_error = error;
        let remaining = Duration::from_secs(1).saturating_sub(tick.elapsed());
        if session.stopped(remaining.as_millis() as u32)? {
            break;
        }
    }
    if test.is_some() && !tested_demand {
        return Err(io::Error::other(
            "control-loop test ended without an acknowledged demand",
        ));
    }
    if !quiet {
        println!("Stopped; leaving the last fan demand in place");
    }
    Ok(())
}

fn stable_speed(pad: &mut Pad, session: Option<&Session>) -> io::Result<u16> {
    let mut previous = None;
    let mut equal = 0;
    for _ in 0..20 {
        let rpm = pad.speed()?;
        println!("Feedback: {rpm} RPM");
        equal = if previous == Some(rpm) { equal + 1 } else { 1 };
        if equal >= 4 {
            return Ok(rpm);
        }
        previous = Some(rpm);
        if let Some(session) = session {
            if session.stopped(1000)? {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "test stopped"));
            }
        } else {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "feedback did not settle",
    ))
}

// Arm before writing: even a failed acknowledgement may have changed demand.
struct Restore {
    rpm: u16,
    armed: bool,
}

impl Restore {
    fn apply(&mut self) -> io::Result<Pad> {
        let mut pad = Pad::open()?;
        pad.demand(self.rpm)?;
        self.armed = false;
        Ok(pad)
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        if self.armed {
            match self.apply() {
                Ok(_) => eprintln!("Restoration demand sent: {} RPM", self.rpm),
                Err(error) => eprintln!("RESTORATION FAILED ({} RPM): {error}", self.rpm),
            }
        }
    }
}

/// Briefly increases RPM, exercises the selected curve, then restores starting RPM.
/// Never exceeds 2700 RPM or commands below the stable starting speed.
///
/// # Arguments
///
/// * `curve` - Profile name used for the short control-loop exercise.
/// * `points` - Curve points meeting [`crate::curve::interpolate`]'s preconditions.
///
/// # Returns
///
/// `Ok(())` after the test and reopened-handle verification complete, or when the
/// test is skipped because no reversible increase is available.
///
/// # Errors
///
/// Returns session, device or protocol errors, interruption/settling failures,
/// or an error if the selected curve would command below starting RPM. Also
/// returns errors when restored RPM, zero brightness or unchanged presets cannot
/// be confirmed. Restoration is attempted even if the exercise fails.
///
/// # Panics
///
/// Panics if invalid `points` cause interpolation to panic during the exercise.
pub(crate) fn hardware_test(curve: Curve, points: Vec<Point>) -> io::Result<()> {
    let session = Session::acquire()?;
    let cpu = Cpu::open()?;
    let mut pad = Pad::open()?;
    println!("ASUS CPU: {} C", cpu.temperature()?);
    let brightness = pad.brightness()?;
    let presets = pad.presets()?;
    println!("Starting brightness: {brightness}; presets: {presets:02X?}");
    let starting = stable_speed(&mut pad, Some(&session))?;
    if !(50..2700).contains(&starting) {
        println!("No reversible increase available from {starting} RPM; no demand sent");
        return Ok(());
    }
    let target = (starting + 700).min(2700);
    let mut restore = Restore {
        rpm: starting,
        armed: true,
    };
    let observed = (|| {
        pad.dark()?;
        println!("Requesting {target} RPM from stable {starting} RPM");
        pad.demand(target)?;
        let settled = stable_speed(&mut pad, Some(&session))?;
        if settled != target {
            return Err(io::Error::other(format!(
                "settled at {settled}, expected {target} RPM"
            )));
        }
        println!("Exercising the temperature control loop for three seconds");
        control_loop(
            &session,
            curve,
            points,
            false,
            Some((Instant::now() + Duration::from_secs(3), starting)),
            None,
        )?;
        Ok(())
    })();
    drop(pad);
    println!("Restoring {starting} RPM using a fresh handle");
    let restored = restore.apply()?;
    drop(restored);
    let mut pad = Pad::open()?;
    // Stop/Ctrl+C must not skip the bounded restoration verification.
    let settled = stable_speed(&mut pad, None)?;
    let final_brightness = pad.brightness()?;
    let final_presets = pad.presets()?;
    println!(
        "Reopened: {settled} RPM; brightness {final_brightness}; presets {final_presets:02X?}"
    );
    if settled != starting || final_brightness != 0 || final_presets != presets {
        return Err(io::Error::other(
            "restored state did not match starting state",
        ));
    }
    observed?;
    println!("Reversible fan test passed (controller feedback, not independent tachometry)");
    Ok(())
}
