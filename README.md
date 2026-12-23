# padfan

A small, headless Windows controller for the Razer Laptop Cooling Pad
(`1532:0F43`) on the ASUS ROG Zephyrus G14 GA403UI / Ryzen 9 8945HS.
It reads the existing ASUS System Control Interface and uses Windows HID from
an ordinary user process. G-Helper can keep running.

## Build and first use

Prerequisites: Windows, Rust with the MSVC toolchain and C++ build tools, the
existing ASUS System Control Interface driver, and the cooling pad. Close Synapse
and other external pad controllers. Keep the installed Razer drivers for now;
operation after complete Razer removal has not been established.

From PowerShell in this repository:

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
$exe = (Resolve-Path .\target\release\padfan.exe).Path
& $exe inspect | Out-Host
& $exe run | Out-Host
```

`inspect` reads temperature, controller RPM feedback, brightness and both saved
fan presets without changing them. `run` samples temperature about once per second
and keeps brightness at zero. Ctrl+C stops it. The pipe makes PowerShell wait for
this windowless executable and display its output.

For quiet background use, or to stop it from another PowerShell window:

```powershell
$exe = (Resolve-Path .\target\release\padfan.exe).Path
Start-Process -FilePath $exe -ArgumentList 'run','--quiet' -WindowStyle Hidden
& $exe stop | Out-Host
Get-Process padfan -ErrorAction SilentlyContinue
```

Stopping leaves the last fan demand in place. It never commands fan-off.
Inspection and tests refuse to run while another padfan instance owns the pad.
Known Synapse, FanControl, OpenBlade and R-Helper processes are also refused;
the running controller exits if one appears. This is process-name detection,
not a device ownership lock shared with those applications.

## Curve and device behavior

| ASUS CPU temperature (°C) | Demand (RPM) |
| ---: | ---: |
| 40 | 1000 |
| 55 | 2000 |
| 80 | 2700 |
| 100 | 2700 |

Demand is linearly interpolated, clamped outside the curve and rounded to the
nearest 50 RPM (halfway values round upward). The ASUS CPU sensor can differ
from AMD Tctl/Tdie. Missing readings, failed driver calls and readings outside
1–125°C retain the last good demand. Before the first good reading, existing pad
demand is left alone.

RPM is sent once on connection, when the rounded target changes, and again after
reconnect or a Windows resume notification. Failed device access is retried at
the next one-second sample. Brightness is read before any lighting write; zero
is left alone. A nonzero reading uses the pad-specific `0F/04` command, followed
by a readback. Brightness reads also detect disconnection while RPM is unchanged.

Controller speed feedback is not used to adjust demand: it can overshoot and
undershoot during settling. Neither saved fan preset is changed. ASUS access is
limited to the CPU-temperature read. Internal fans, G-Helper settings, power
limits and GPU settings are untouched.

## Reversible physical test

```powershell
& .\target\release\padfan.exe test | Out-Host
```

The test reads brightness and presets and requires four equal feedback samples
one second apart. It requests up to 700 RPM above that starting speed, capped at
2700, and allows up to 20 samples to settle. It keeps brightness at zero, turning
it off first if needed. It then exercises the actual temperature control loop
for three seconds, forbidding any command below the
starting RPM. Restoration uses a fresh handle, then another reopened handle
verifies settled speed, zero brightness and unchanged presets. The loop exercise
must acknowledge a curve demand and fails on temperature or device errors.
No increase is attempted from zero or a starting speed of 2700 RPM or higher.

Use `padfan stop` or Ctrl+C to interrupt; restoration and its bounded verification
still run after the signal. Keep the pad connected and let the test exit. Closing
the terminal or forcibly killing the process can bypass cleanup. If the device
is unavailable during restoration, the test reports the failure.

## Optional sign-in launch

Nothing is installed automatically. After testing, keep `padfan.exe` at the path
you intend to use (the release build path works until it is cleaned).

1. Press Win+R, enter `shell:startup`, and open the current user's Startup folder.
2. Create a shortcut named **padfan**. Set its target to the full executable path
   in quotes followed by `run --quiet`, for example
   `"C:\path\to\padfan.exe" run --quiet`.
3. The next sign-in launches it without a console window or elevation prompt.

To undo, delete only that **padfan** shortcut and run `padfan stop` to end the
current instance. This does not install a service or alter any Razer task,
service, driver, update policy or audit. Permanent installation and Razer removal
are separate decisions.

## Hardware validation

Tested on the target laptop on 2026-12-23 with the release executable and an
ordinary user token, while G-Helper and the existing Razer drivers remained
installed. Formatting, Clippy with warnings denied, four unit tests and the
release build passed. Semble was used to review the HID exchange and demand
hold/reconnect code.

ASUS reported 92°C. Stable starting feedback was 2000 RPM, brightness was zero,
and the preset payloads were `00 03` and `01 01 28`. A 2700-RPM demand was
acknowledged; feedback peaked at 2950 before settling at 2700. The shared control
loop then read 92°C and acknowledged 2700 RPM. Restoring 2000 produced a transient
1700-RPM reading before settling at 2000. A fresh handle confirmed 2000, zero
brightness and unchanged presets. These are controller-feedback observations,
not independent tachometer or acoustic measurements.

A duplicate quiet controller exited with failure as intended. A cooperative stop
sent during restoration verification succeeded, verification completed, and no
padfan process remained. No sign-in shortcut was created.

Real unplug/replug, sleep/resume, sign-in launch, turning off initially nonzero
brightness, and operation after complete Razer driver removal remain unverified.

## Protocol references

This implementation uses the supplied hardware observations and independently
written code. Protocol facts were checked against these projects; their source
was not copied:

- [G-Helper ASUS CPU read at the tested revision](https://github.com/seerge/g-helper/blob/f62d584d24d4ea12ff902b873f9127edafbcd742/app/AsusACPI.cs#L490-L497) (GPL-3.0).
- [OpenBlade pad protocol and ownership notes](https://github.com/OpenBladeProject/openblade-core/blob/main/docs/cooling-pad.md) (GPL-3.0).
- [R-Helper pad lighting commands](https://github.com/e-khurmamatov/r-helper-compact/blob/main/librazer/src/cooling_pad/lighting.rs) (MIT).
- [FanControl Razer Cooling Pad plugin](https://github.com/Benson5650/FanControl.RazerCoolingPadPlugin) (no license identified).
