# Development and testing

[Back to the README](../README.md)

From PowerShell in the checkout:

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

These checks do not exercise the physical pad. The procedure below changes fan
demand temporarily and verifies restoration. See [hardware notes](hardware.md)
for supported hardware and the limits of controller feedback.

## Reversible physical test

Choose **Quit** from the tray menu before testing. From PowerShell in this
repository:

```powershell
$exe = (Resolve-Path .\target\release\padfan.exe).Path
& $exe test | Out-Host
# Exercise another curve instead:
& $exe test --curve quiet | Out-Host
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

Use Ctrl+C to interrupt, or run this from another PowerShell window in the
repository:

```powershell
$exe = (Resolve-Path .\target\release\padfan.exe).Path
& $exe stop | Out-Host
```

Restoration and its bounded verification still run after the signal. Keep the
pad connected and let the test exit. Closing the terminal or forcibly killing
the process can bypass cleanup. If the device is unavailable during restoration,
the test reports the failure.

## Validation record

Tested on the target laptop on 2026-12-23 with the release executable and an
ordinary user token, while G-Helper and the existing Razer drivers remained
installed. Formatting, Clippy with warnings denied, twelve unit tests and the
release build passed. The compiled release executable also exercised every
command's help, version output, previews and invalid-argument exit codes.
Custom defaults, save/reload across separate executable launches, selected-mode
preservation and invalid-input rejection were checked using an isolated temporary
settings file. Curve-change tests cover retaining the last demand while CPU
temperature is unavailable.

Desktop interaction was checked at 200% display scale: left- and right-click
menus, all four checked mode choices, Ctrl+A, invalid-input rejection, Cancel,
Save selecting Custom, remembered mode and points after quit/restart, and both
Quit and CLI stop closing the app. The mode click-through held the pad interface
read-only to preserve its starting demand. A subsequent live GUI save requested
a constant 2400 RPM, confirmed settled through a fresh handle. Restoration
settled at 2000 RPM after briefly reporting 1750; brightness remained zero and
the preset payloads stayed unchanged. All test processes and isolated settings
were removed before the later user installation.
Semble was used to review the CLI, curve interpolation, HID exchange and demand
hold/reconnect code, and the shared tray/executable icon integration.

The per-user release installation was launched through its actual Startup
shortcut. Its process path pointed to `%LOCALAPPDATA%\Programs\padfan\padfan.exe`,
Windows listed the entry under the current user's Startup commands, and neither
shortcut supplied mode overrides. The installed tray displayed the fan icon and
checked Quiet, with Custom still set to Medium's points. The embedded executable
icon was also extracted and visually checked. Formatting, Clippy, twelve tests,
the release build, `rustdoc-checker src` (zero issues) and rustdoc with warnings
denied passed after the icon change.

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
padfan process remained.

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
