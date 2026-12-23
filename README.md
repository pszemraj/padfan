# padfan

A small Windows tray app and command-line controller for the Razer Laptop
Cooling Pad (`1532:0F43`) on the ASUS ROG Zephyrus G14 GA403UI / Ryzen 9 8945HS.
It reads the existing ASUS System Control Interface and uses Windows HID from
an ordinary user process. G-Helper can keep running.

Licensed under the [MIT License](LICENSE).

## Build and first use

Prerequisites: Windows, Git, Rust with the MSVC toolchain and C++ build tools, the
existing ASUS System Control Interface driver, and the cooling pad. Close Synapse
and other external pad controllers. Keep the installed Razer drivers for now;
operation after complete Razer removal has not been established.

From PowerShell in the directory where you want the checkout (skip the first two
commands if you are already in this repository). If padfan is already running,
choose **Quit** from its tray menu before inspecting or launching another
controller:

```powershell
git clone https://github.com/pszemraj/padfan.git
cd padfan
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
$exe = (Resolve-Path .\target\release\padfan.exe).Path
& $exe inspect | Out-Host
& $exe curves | Out-Host
Start-Process -FilePath $exe
```

Launching `padfan.exe` normally opens its fan-shaped notification-area icon
without a console or main window. Click or right-click it to select **Quiet**, **Medium**,
**Aggressive**, or **Custom**. The selected mode has a checkmark and is remembered
for the next launch. The first launch uses Aggressive, preserving the original
Performance curve.

Mode changes update the sampler in the same running app, at its next one-second
sample. **Quit** removes the icon and stops the controller. Stopping leaves the
last fan demand in place; it never commands fan-off.

For an optional foreground command-line controller, first choose **Quit** from
the tray menu. From PowerShell in this repository:

```powershell
$exe = (Resolve-Path .\target\release\padfan.exe).Path
& $exe run --curve quiet | Out-Host
```

To stop either interface, open another PowerShell window in this repository:

```powershell
$exe = (Resolve-Path .\target\release\padfan.exe).Path
& $exe stop | Out-Host
Get-Process padfan -ErrorAction SilentlyContinue
```

Control, inspection and tests refuse to start while another padfan instance owns
the pad.
Known Synapse, FanControl, OpenBlade and R-Helper processes are also refused;
the running controller exits if one appears. This is process-name detection,
not a device ownership lock shared with those applications.

## Command reference

| Command | Behavior |
| --- | --- |
| No arguments, or `tray` | Open the tray app using the remembered mode. |
| `tray --curve quiet` | Override the remembered mode for this launch. |
| `run --curve quiet` | Control with the recovered custom CPU Quiet curve. |
| `run --curve medium` | Control with the saved CPU Balanced curve. |
| `run --curve aggressive` | Control with Performance, the original padfan curve. |
| `run --quiet` or `run -q` | Suppress output and avoid attaching a console. |
| `curves` | Print a comparison of all four curves without accessing hardware. |
| `curves --temperature 92` | Calculate each curve's demand at 92°C without hardware. |
| `inspect` | Read CPU temperature, RPM feedback, brightness and saved presets. |
| `test --curve quiet` | Reversible physical test with a short Quiet control-loop exercise. |
| `stop` | Signal the current controller to exit, retaining its last demand. |
| `custom` | Show the saved Custom points. |
| `custom --points "40:1000,90:2200,100:2200"` | Save Custom points while the app is stopped. |
| `--config PATH` | Use an alternate settings file with any command. |
| `--help` or `-h` | Show usage; `run --help`, `curves --help`, etc. give command help. |
| `--version` or `-V` | Show the version from package metadata. |

No command means `tray`. Explicit `run` and `test` commands still default to
**aggressive**. `--quiet` only suppresses command-line output; it does not select
a fan curve. For example, `run --curve quiet --quiet` combines both.

Options can appear in either order and accept `--curve=quiet` as well as
`--curve quiet`. Invalid arguments return exit code 2 before hardware access;
fatal runtime errors return 1, and successful commands return 0. Device loss
during normal control is retried as described below. Use the tray menu to change
mode while running. A headless `run` keeps its launch selection until stopped.

## Custom curve

Custom starts as an independent copy of Medium. Choose **Edit custom curve…**
from the tray menu and enter one `temperature:RPM` point per line, for example:

```text
40:1000
90:2200
100:2200
```

Ctrl+A selects all points in the editor. **Save** stores the points, selects
Custom and applies it in the running app.
**Cancel** or closing the editor discards unsaved changes. Enter at least two
points with increasing temperatures from 1–125°C and RPM from 500–2700.
Interpolation and rounding work the same as the built-in curves. Missing CPU
readings continue to hold the last good demand, including during mode changes.

The remembered mode and Custom points are saved in
`%APPDATA%\padfan\settings.txt`. This is a small editable text file:

```text
mode=custom
custom=40:1000,90:2200,100:2200
```

Stop padfan before editing this file or using `custom --points`; file changes
are loaded at the next launch. The command-line setter changes Custom's points
without changing the remembered mode. `--config PATH` can select a different
file, including for isolated testing. Reading defaults does not create a file.

## Curve and device behavior

The three built-in curves were recovered read-only from the laptop's saved
Synapse CPU profiles. Synapse was not opened. Quiet preserves the customized
values rather than estimating the graph. The running utility uses its built-in points and
does not read or depend on Synapse's settings files.

| padfan preset | Synapse profile | Control points (°C → RPM, before rounding) |
| --- | --- | --- |
| `quiet` | Customized Quiet | 40 → 500, 50 → 500, 85 → 1000, 90 → 1951, 100 → 2569 |
| `medium` | Balanced | 40 → 1000, 90 → 2200, 100 → 2200 |
| `aggressive` | Performance | 40 → 1000, 55 → 2000, 80 → 2700, 100 → 2700 |
| `custom` | User configured | Starts with Medium's points. |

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

## User installation and sign-in launch

After building and testing, choose **Quit** if padfan is running. In PowerShell
from this repository, copy the executable to a stable per-user location and
create Start Menu and Startup shortcuts:

```powershell
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\padfan'
New-Item -ItemType Directory -Path $installDir -Force | Out-Null
$exe = Join-Path $installDir 'padfan.exe'
Copy-Item -LiteralPath .\target\release\padfan.exe -Destination $exe -Force
$wsh = New-Object -ComObject WScript.Shell
foreach ($folder in @([Environment]::GetFolderPath('Programs'),
                      [Environment]::GetFolderPath('Startup'))) {
    $link = $wsh.CreateShortcut((Join-Path $folder 'padfan.lnk'))
    $link.TargetPath = $exe
    $link.WorkingDirectory = $installDir
    $link.IconLocation = "$exe,0"
    $link.Arguments = ''
    $link.Save()
}
Start-Process -FilePath $exe -WindowStyle Hidden
```

The next sign-in, including after reboot, launches the tray app with its
remembered mode. The tray, executable and shortcuts use the same fan artwork.
Look under **Show hidden icons** if Windows puts it in the notification-area
overflow. Select a mode there to remember it. A PATH change is unnecessary;
launch **padfan** from Start, or invoke the installed executable by its full path
for command-line use. To update it, quit, rebuild and repeat the copy command.

To disable sign-in launch, remove just its Startup shortcut:

```powershell
Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath('Startup')) 'padfan.lnk')
```

To uninstall, disable sign-in launch as above, choose **Quit**, then remove the
Start Menu shortcut and executable:

```powershell
Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath('Programs')) 'padfan.lnk')
Remove-Item -LiteralPath (Join-Path $env:LOCALAPPDATA 'Programs\padfan\padfan.exe')
```

Settings remain in `%APPDATA%\padfan\settings.txt` unless you delete them too.
This installation uses
no service and does not change existing Razer tasks, services, drivers, updates
or audits.

## Validation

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

## Protocol references

This implementation uses the supplied hardware observations and independently
written code. Protocol facts were checked against these projects; their source
was not copied:

- [G-Helper ASUS CPU read at the tested revision](https://github.com/seerge/g-helper/blob/f62d584d24d4ea12ff902b873f9127edafbcd742/app/AsusACPI.cs#L490-L497) (GPL-3.0).
- [OpenBlade pad protocol and ownership notes](https://github.com/OpenBladeProject/openblade-core/blob/main/docs/cooling-pad.md) (GPL-3.0).
- [R-Helper pad lighting commands](https://github.com/e-khurmamatov/r-helper-compact/blob/main/librazer/src/cooling_pad/lighting.rs) (MIT).
- [FanControl Razer Cooling Pad plugin](https://github.com/Benson5650/FanControl.RazerCoolingPadPlugin) (no license identified).
