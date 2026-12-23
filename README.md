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
& $exe curves | Out-Host
& $exe run --curve quiet | Out-Host
```

`inspect` reads temperature, controller RPM feedback, brightness and both saved
fan presets without changing them. `run` samples temperature about once per second
and keeps brightness at zero. Ctrl+C stops it. The pipe makes PowerShell wait for
this windowless executable and display its output.

For quiet background use, or to stop it from another PowerShell window:

```powershell
$exe = (Resolve-Path .\target\release\padfan.exe).Path
Start-Process -FilePath $exe -ArgumentList 'run','--curve','quiet','--quiet' -WindowStyle Hidden
& $exe stop | Out-Host
Get-Process padfan -ErrorAction SilentlyContinue
```

Stopping leaves the last fan demand in place. It never commands fan-off.
Inspection and tests refuse to run while another padfan instance owns the pad.
Known Synapse, FanControl, OpenBlade and R-Helper processes are also refused;
the running controller exits if one appears. This is process-name detection,
not a device ownership lock shared with those applications.

## Command reference

| Command | Behavior |
| --- | --- |
| `run --curve quiet` | Control with the recovered custom CPU Quiet curve. |
| `run --curve medium` | Control with the saved CPU Balanced curve. |
| `run --curve aggressive` | Control with Performance, the original padfan curve. |
| `run --quiet` or `run -q` | Suppress output and avoid attaching a console. |
| `curves` | Print a comparison of all three curves without accessing hardware. |
| `curves --temperature 92` | Calculate each curve's demand at 92°C without hardware. |
| `inspect` | Read CPU temperature, RPM feedback, brightness and saved presets. |
| `test --curve quiet` | Reversible physical test with a short Quiet control-loop exercise. |
| `stop` | Signal the current controller to exit, retaining its last demand. |
| `--help` or `-h` | Show usage; `run --help`, `curves --help`, etc. give command help. |
| `--version` or `-V` | Show the version from package metadata. |

No command means `run`. The default curve is **aggressive**, preserving the
original Performance behavior. Select `--curve quiet` explicitly for the
customized low-noise curve. `--quiet` only controls output; it does not select a
fan curve. For example, `run --curve quiet --quiet` combines both.

Options can appear in either order and accept `--curve=quiet` as well as
`--curve quiet`. Invalid arguments return exit code 2 before hardware access;
fatal runtime errors return 1, and successful commands return 0. Device loss
during normal control is retried as described below. Selecting a curve applies
to that process; stop it and launch again to change the selection.

## Curve and device behavior

These points were recovered read-only from the laptop's saved Synapse CPU
profiles. Synapse was not opened. Quiet preserves the customized values rather
than estimating the graph. The running utility uses its built-in points and
does not read or depend on Synapse's settings files.

| padfan preset | Synapse profile | Control points (°C → RPM, before rounding) |
| --- | --- | --- |
| `quiet` | Customized Quiet | 40 → 500, 50 → 500, 85 → 1000, 90 → 1951, 100 → 2569 |
| `medium` | Balanced | 40 → 1000, 90 → 2200, 100 → 2200 |
| `aggressive` (default) | Performance | 40 → 1000, 55 → 2000, 80 → 2700, 100 → 2700 |

Quiet stays at 500 RPM through 50°C, reaches 1000 at 85°C and about 1950 at
90°C, then makes the final ramp to about 2550 at 100°C. Medium caps at 2200;
the customized Quiet curve can exceed it above roughly 95°C. Aggressive reaches
2700 at 80°C. Use `curves` to compare the actual rounded targets at other
temperatures.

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
# Exercise another curve instead:
& .\target\release\padfan.exe test --curve quiet | Out-Host
```

The test reads brightness and presets and requires four equal feedback samples
one second apart. It requests up to 700 RPM above that starting speed, capped at
2700, and allows up to 20 samples to settle. It keeps brightness at zero, turning
it off first if needed. It then exercises the actual temperature control loop
for three seconds, forbidding any command below the starting RPM. Restoration
uses a fresh handle, then another reopened handle
verifies settled speed, zero brightness and unchanged presets. The loop exercise
must acknowledge a curve demand and fails on temperature or device errors.
No increase is attempted from zero or a starting speed of 2700 RPM or higher.
The loop uses `--curve` (default: aggressive). If that curve would demand less
than the starting RPM at the current temperature, the test reports failure and
restores the starting demand rather than issuing the lower command. Use the
hardware-free `curves --temperature` preview to check a curve beforehand.

Use `padfan stop` or Ctrl+C to interrupt; restoration and its bounded verification
still run after the signal. Keep the pad connected and let the test exit. Closing
the terminal or forcibly killing the process can bypass cleanup. If the device
is unavailable during restoration, the test reports the failure.

## Optional sign-in launch

Nothing is installed automatically. After testing, keep `padfan.exe` at the path
you intend to use (the release build path works until it is cleaned).

1. Press Win+R, enter `shell:startup`, and open the current user's Startup folder.
2. Create a shortcut named **padfan**. Set its target to the full executable path
   in quotes followed by `run --curve quiet --quiet`, for example
   `"C:\path\to\padfan.exe" run --curve quiet --quiet`.
3. The next sign-in launches it without a console window or elevation prompt.

To undo, delete only that **padfan** shortcut and run `padfan stop` to end the
current instance. This does not install a service or alter any Razer task,
service, driver, update policy or audit. Permanent installation and Razer removal
are separate decisions.

## Validation

Tested on the target laptop on 2026-12-23 with the release executable and an
ordinary user token, while G-Helper and the existing Razer drivers remained
installed. Formatting, Clippy with warnings denied, eight unit tests and the
release build passed. The compiled release executable also exercised every
command's help, version output, previews and invalid-argument exit codes.
Semble was used to review the CLI, curve interpolation, HID exchange and demand
hold/reconnect code.

In the initial physical test, ASUS reported 92°C. Stable starting feedback was
2000 RPM, brightness was zero, and the preset payloads were `00 03` and
`01 01 28`. A 2700-RPM demand was
acknowledged; feedback peaked at 2950 before settling at 2700. The shared control
loop then read 92°C and acknowledged 2700 RPM. Restoring 2000 produced a transient
1700-RPM reading before settling at 2000. A fresh handle confirmed 2000, zero
brightness and unchanged presets. These are controller-feedback observations,
not independent tachometer or acoustic measurements.

A duplicate quiet controller exited with failure as intended. A cooperative stop
sent during restoration verification succeeded, verification completed, and no
padfan process remained. No sign-in shortcut was created.

The later preset-selection regression used `test --curve aggressive`. The CPU
started at 71°C and cooled to 57°C during the test; the selected curve
acknowledged 2050 RPM at 57°C. As temperature fell further, its next demand would
have been below the starting 2000 RPM, so the test returned exit code 1 as
required by its restriction. It restored and verified 2000 RPM through a fresh
handle, with zero brightness and unchanged presets. No stress test or rerun was
used to force a particular temperature. The quiet/medium curves were checked by
unit tests and hardware-free previews; their lower RPMs were not commanded
during the physical test.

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
