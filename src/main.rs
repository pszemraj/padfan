#[cfg(windows)]
mod hardware;
mod protocol;

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("inspect") => {
            let cpu = hardware::Cpu::open()?;
            let mut pad = hardware::Pad::open()?;
            println!("ASUS CPU: {} C", cpu.temperature()?);
            println!("Controller feedback: {} RPM", pad.speed()?);
            println!("Brightness: {}", pad.brightness()?);
            println!("Saved presets: {:02X?}", pad.presets()?);
            Ok(())
        }
        _ => {
            println!("padfan inspect — read ASUS CPU and cooling pad state");
            Ok(())
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("padfan requires Windows and the ASUS/Razer device interfaces");
}
