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

The build draws every executable and tray icon size from
[`docs/assets/icon.svg`](assets/icon.svg), including the warning badge, and links
the C runtime statically through `.cargo/config.toml`.

## Reversible physical test

Choose **Quit** from the tray panel or menu before testing. From PowerShell in
this repository:

```powershell
$exe = (Resolve-Path .\target\release\padfan.exe).Path
& $exe test | Out-Host
# Exercise another curve instead:
& $exe test --curve quiet | Out-Host
```

The test:

1. Reads brightness and presets, and waits for four equal feedback samples one
   second apart, allowing up to 20 samples to settle.
2. Turns lighting off if needed and requests up to 700 RPM above the starting
   speed, capped at 2700.
3. Runs the actual temperature control loop for three seconds with `--curve`
   (default: aggressive), forbidding any command below the starting RPM.
4. Restores the starting RPM through a fresh handle, then verifies settled speed,
   zero brightness and unchanged presets through another reopened handle.

No increase is attempted from zero or from 2700 RPM or higher. The loop must
acknowledge a curve demand and fails on temperature or device errors. If the curve
would demand less than the starting RPM at the current temperature, the test
reports failure and restores the starting demand rather than issuing the lower
command. Use the hardware-free `curves --temperature` preview to check a curve
beforehand.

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

All checks ran on the target laptop with release builds and an ordinary user
token, while G-Helper and the existing Razer drivers remained installed. RPM values
are controller feedback, not independent tachometer or acoustic measurements.

### 0.1.1 (2026-12-23)

UI checks sent window messages to a separate copy of the release build using an
isolated settings file, with live temperature and pad control.

| Area | Result |
| --- | --- |
| Static checks | Formatting, Clippy with warnings denied, 20 unit tests and the release build passed. |
| Panel | Opened and closed from the icon; all four modes, keyboard selection, Esc, Edit and Quit worked. |
| Menu | Status line, all four modes and check marks correct. |
| Curve editor | Drag, neighbour limits, add, right-click and Delete removal, two-point minimum, inline errors, disabled Save, Cancel, Save, and reload after restart all matched expected values. |
| Start at sign-in | Run entry and Startup shortcut were correct after each change, with and without an existing shortcut, and after restart. No combination registered two launches. |
| Missing tray icon | With the icon removed from the shell, padfan kept running and restored it when the taskbar was announced again. |
| Appearance | Dark and light themes at 200% scaling; dark at 96 DPI through a Windows compatibility layer. |
| Resources | GDI, window and kernel handle counts were unchanged after 300 extra repaints of the panel and editor. Idle CPU matched 0.1.0 at 1.6% of one core. |
| Launch styles | The panel stayed hidden at startup and opened normally from both a regular and a hidden launch. |
| Dependencies | The executable no longer imports `VCRUNTIME140.dll` or the Universal C Runtime. |

### 0.1.0 (2026-12-23)

| Area | Result |
| --- | --- |
| Static checks | Formatting, Clippy with warnings denied, 12 unit tests, the release build, `rustdoc-checker src` and rustdoc with warnings denied passed. |
| CLI | Every command's help, version output, previews and invalid-argument exit codes. |
| Settings | Custom defaults, save and reload across launches, mode preservation and invalid-input rejection, using an isolated settings file. |
| Desktop | Left- and right-click menus, mode choices, Ctrl+A, Cancel, Save, remembered mode after restart, Quit and CLI stop, at 200% scaling. |
| Live GUI save | A constant 2400 RPM curve settled at 2400 through a fresh handle. Restoration settled at 2000 after briefly reporting 1750; brightness and presets were unchanged. |
| Installation | The installed copy launched through its Startup shortcut from `%LOCALAPPDATA%\Programs\padfan\padfan.exe`, with the expected icon and mode. |
| Second instance | A duplicate quiet controller exited with failure as intended. |
| Stop during test | A stop sent during restoration let verification finish and left no process running. |

Physical test runs:

| Curve | CPU | Result |
| --- | --- | --- |
| Aggressive | 92°C | Started at a stable 2000 RPM. A 2700 demand peaked at 2950 and settled at 2700; the control loop acknowledged 2700. Restoring 2000 briefly read 1700, then settled. |
| Aggressive, after presets were added | 71°C falling to 57°C | The loop acknowledged 2050 RPM at 57°C. Its next demand would have been below the starting 2000 RPM, so the test exited 1 as designed, then restored and verified 2000. |

Both runs ended with zero brightness and unchanged presets (`00 03` and
`01 01 28`). Quiet and Medium were checked by unit tests and previews; their lower
RPMs were not commanded during a physical test.

### Not yet verified

- Unplugging and reconnecting the pad, including the warning badge
- Sleep and resume
- Launch at an actual sign-in
- Turning off lighting that starts on
- Changing display scaling, or moving between monitors, while padfan is open
- Operation after complete Razer driver removal
