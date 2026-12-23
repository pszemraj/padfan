# Command and configuration reference

[Back to the README](../README.md)

## Foreground control and stopping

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
the pad. Known Synapse, FanControl, OpenBlade and R-Helper processes are also
refused; the running controller exits if one appears. This is process-name
detection, not a device ownership lock shared with those applications.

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
during normal control is retried as described in the [hardware notes](hardware.md).
Use the tray menu to change mode while running. A headless `run` keeps its launch
selection until stopped.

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

## Fan curves

The built-in points come from saved Synapse CPU Quiet, Balanced and Performance
profiles. padfan uses its own copy of these points and does not read Synapse's
settings files at runtime.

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
nearest 50 RPM; halfway values round upward. See [hardware behavior](hardware.md)
for sensor failures, reconnection and lighting.

## Start at sign-in

First [install the executable](../README.md#install-for-your-user), then choose
**Quit** if padfan is running. These PowerShell commands add Start Menu and
Startup shortcuts and launch the installed app:

```powershell
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\padfan'
$exe = Join-Path $installDir 'padfan.exe'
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
remembered mode. Both shortcuts use the executable's fan icon. You can also
launch **padfan** from Start. No PATH change or administrator rights are needed.

## Updating and removing padfan

To update an installed copy, choose **Quit**, rebuild from the checkout, then
replace the installed executable:

```powershell
$exe = Join-Path $env:LOCALAPPDATA 'Programs\padfan\padfan.exe'
Copy-Item -LiteralPath .\target\release\padfan.exe -Destination $exe -Force
Start-Process -FilePath $exe -WindowStyle Hidden
```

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
Installation uses shortcuts rather than a service and leaves the existing
Razer tasks, services and drivers unchanged.
