# Command and configuration reference

[Back to the README](../README.md)

## Running commands

The tray app and the command line are the same `padfan.exe`. In PowerShell, point
`$exe` at the [installed copy](../README.md#install-for-your-user):

```powershell
$exe = Join-Path $env:LOCALAPPDATA 'Programs\padfan\padfan.exe'
& $exe curves | Out-Host
```

To run a build without installing it, open PowerShell in the checkout and use
`$exe = (Resolve-Path .\target\release\padfan.exe).Path`. Piping to `Out-Host` makes
PowerShell wait for the command and show its output in order.

## Foreground control and stopping

To control the pad from a terminal instead of the tray, first choose **Quit** in
the tray panel or menu, then run:

```powershell
& $exe run --curve quiet | Out-Host
```

Press Ctrl+C to stop. To stop padfan from another PowerShell window, whether it is
running in the tray or a terminal, set `$exe` there as above and run:

```powershell
& $exe stop | Out-Host
Get-Process padfan -ErrorAction SilentlyContinue
```

The second line prints nothing once padfan has exited.

Control, inspection and tests refuse to start while another padfan instance owns
the pad. Known Synapse (3 and 4), FanControl, OpenBlade and R-Helper processes are
also refused; the running controller exits if one appears. This is process-name
detection, not a device ownership lock shared with those applications.

## Command reference

| Command | Behavior |
| --- | --- |
| No arguments, or `tray` | Open the tray app using the remembered mode. |
| `tray --curve quiet` | Override the remembered mode for this launch. |
| `run --curve quiet` | Control the pad from the terminal with Quiet. Also accepts `medium`, `aggressive` and `custom`. |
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
during normal control is retried as described in the [hardware notes](hardware.md).
Use the tray menu to change mode while running. A headless `run` keeps its launch
selection until stopped.

## Custom curve

Custom starts as an independent copy of Medium. Choose **Edit custom curve…**
from the tray panel or menu to open the editor:

![Curve editor with a graph of five points beside a table of their temperatures and speeds](assets/custom-curve.png)

| Action | On the graph | In the table |
| --- | --- | --- |
| Change a point | Drag it. It snaps to 1°C and 50 RPM and stops at its neighbours. | Type a value, or press Up or Down to step by 1°C or 50 RPM. |
| Add a point | Double-click an empty spot. | **Add point** splits the widest gap between temperatures without changing the fan targets. |
| Remove a point | Right-click it, or select it and press Delete. | Choose × on its row. |

The graph and table stay in step, and the selected point is highlighted in both. The
table accepts fractional temperatures and points outside the graph's usual 30–110°C
range. It shows nine points at a time; scroll or press Tab to reach the rest.

A curve needs at least two points, with increasing temperatures from 1–125°C and
speeds from 500–2700 RPM. The editor outlines and explains an invalid value as you
type, and enables **Save** and **Add point** once it is fixed. Until then it keeps what
you typed while you change other points. **Save** or Enter stores the points,
selects Custom and applies it in the running app. If a button has the keyboard focus,
Enter presses that button instead. **Cancel**, Esc or closing the editor discards
unsaved changes.

Interpolation and rounding work the same as the built-in curves. Missing CPU
readings continue to hold the last good demand, including during mode changes.

The remembered mode and Custom points are saved in
`%APPDATA%\padfan\settings.txt`. This is a small editable text file, with each point
written as `temperature:RPM`:

```text
mode=custom
custom=40:1000,90:2200,100:2200
```

Stop padfan before editing this file or using `custom --points`; file changes
are loaded at the next launch. The command-line setter changes Custom's points
without changing the remembered mode. `--config PATH` can select a different
file, including for isolated testing. Reading defaults does not create a file.

## Fan curves

Medium and Aggressive use the points of Razer Synapse's Balanced and Performance
CPU profiles. Quiet is a modified version of Synapse's Quiet profile that stays
low until the CPU is hot. The points are built in; padfan does not read Synapse's
settings files.

| padfan preset | Based on Synapse's | Control points (°C → RPM, before rounding) |
| --- | --- | --- |
| `quiet` | Quiet, modified | 40 → 500, 50 → 500, 85 → 1000, 90 → 1951, 100 → 2569 |
| `medium` | Balanced | 40 → 1000, 90 → 2200, 100 → 2200 |
| `aggressive` | Performance | 40 → 1000, 55 → 2000, 80 → 2700, 100 → 2700 |
| `custom` | Your own points | Starts with Medium's points. |

Quiet stays at 500 RPM through 50°C, reaches 1000 at 85°C and about 1950 at
90°C, then makes the final ramp to about 2550 at 100°C. Medium stops at 2200, so
Quiet runs faster than Medium from about 95°C. Aggressive reaches 2700 at 80°C.
Use `curves` to compare the actual rounded targets at other temperatures.

Demand is linearly interpolated, clamped outside the curve and rounded to the
nearest 50 RPM; halfway values round upward. See [hardware behavior](hardware.md)
for sensor failures, reconnection and lighting.

## Start at sign-in

First [install the executable](../README.md#install-for-your-user), then turn on
**Start at sign-in** in the tray panel or menu of the installed copy. The next
sign-in, including after reboot, launches the tray app with its remembered mode.

The setting is the `padfan` value under
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` and points to the executable
you turned it on from. If you started that copy with `--config`, sign-in uses the same
settings file. If you move either file, turn the setting off and on again.
A `padfan.lnk` shortcut in your Startup folder, which the 0.1.0 instructions
created, also counts as on; turning the setting off removes it. If you disable
padfan under **Startup apps** in Windows Settings, that takes precedence and the
tray still shows the setting as on.

To also launch **padfan** from Start, add a Start Menu shortcut in PowerShell:

```powershell
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\padfan'
$exe = Join-Path $installDir 'padfan.exe'
$wsh = New-Object -ComObject WScript.Shell
$link = $wsh.CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'padfan.lnk'))
$link.TargetPath = $exe
$link.WorkingDirectory = $installDir
$link.IconLocation = "$exe,0"
$link.Save()
```

## Updating and removing padfan

To update an installed copy, choose **Quit**, then rebuild and replace the installed
executable from PowerShell in the checkout:

```powershell
& {
    git pull --ff-only
    if (-not $?) { return }
    cargo build --release
    if (-not $?) { return }
    $exe = Join-Path $env:LOCALAPPDATA 'Programs\padfan\padfan.exe'
    Copy-Item -LiteralPath .\target\release\padfan.exe -Destination $exe -Force -ErrorAction Stop
    Start-Process -FilePath $exe -WindowStyle Hidden
}
```

If you installed it somewhere else, change `$exe`. If you start it with arguments, add them
to `Start-Process` with `-ArgumentList`, and give `--config` a full path: from another
directory, padfan doesn't find a relative one and uses its default settings. If a step
fails, the rest is skipped and the installed copy stays as it was: fix the error and
repeat the commands, or start that copy again to keep using it.

To disable sign-in launch, turn off **Start at sign-in** in the tray panel or menu.

To uninstall, turn off **Start at sign-in**, choose **Quit**, then remove the
executable and the Start Menu shortcut if you added one:

```powershell
Remove-Item -LiteralPath (Join-Path $env:LOCALAPPDATA 'Programs\padfan\padfan.exe')
Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath('Programs')) 'padfan.lnk') -ErrorAction SilentlyContinue
```

Settings remain in `%APPDATA%\padfan\settings.txt` unless you delete them too.
Installing and removing padfan adds no service or driver and leaves any Razer or ASUS
software unchanged.
