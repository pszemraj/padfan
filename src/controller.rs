//! One-second temperature control and the short, reversible physical test.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crate::curve::{Curve, Demand, Point};
use crate::hardware::{Cpu, Pad};
use crate::session::{self, ResumeNotification, Session};

/// Reads CPU, feedback, brightness and presets without writes. Returns device errors.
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

/// Controls with `curve`'s validated `points` until stopped; `quiet` suppresses output.
/// Device loss is retried each second; unavailable temperatures retain demand.
/// Returns process ownership, stop-event or competing-controller errors.
pub(crate) fn run(curve: Curve, points: Vec<Point>, quiet: bool) -> io::Result<()> {
    let session = Session::acquire()?;
    control_loop(&session, curve, points, quiet, None, None)
}

/// Runs the tray's controller with validated `points` and receives mode/point
/// updates in this process. Shares `session` with the UI; exits when the sender closes or stop
/// is signalled. Returns the same device/ownership errors as normal control.
pub(crate) fn run_updates(
    session: Arc<Session>,
    curve: Curve,
    points: Vec<Point>,
    updates: Receiver<(Curve, Vec<Point>)>,
) -> io::Result<()> {
    control_loop(&session, curve, points, true, None, Some(&updates))
}

// The physical test uses a deadline and forbids commands below its starting RPM.
fn control_loop(
    session: &Session,
    mut curve: Curve,
    points: Vec<Point>,
    quiet: bool,
    test: Option<(Instant, u16)>,
    updates: Option<&Receiver<(Curve, Vec<Point>)>>,
) -> io::Result<()> {
    let resume = ResumeNotification::listen()?;
    let mut cpu = None;
    let mut pad: Option<Pad> = None;
    let mut demand = Demand::new(points);
    if !quiet {
        println!("Curve: {}", curve.name());
    }
    let mut last_error = String::new();
    let mut tested_demand = false;
    while !session.stopped(0)? && test.is_none_or(|(deadline, _)| Instant::now() < deadline) {
        if let Some(updates) = updates {
            loop {
                match updates.try_recv() {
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
        let error = match result {
            Err(error) => {
                if test.is_some() {
                    return Err(error);
                }
                pad = None;
                demand.reconnect();
                error.to_string()
            }
            Ok(()) => temperature
                .err()
                .map(|error| format!("temperature unavailable; holding demand: {error}"))
                .unwrap_or_default(),
        };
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

/// Briefly increases RPM, exercises `curve` with validated `points`, then restores.
/// Never exceeds 2700 or commands below the start. Returns device/protocol errors,
/// settling/restore failures, or an error if saved presets/brightness changed.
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
