# <img src="docs/assets/icon.svg" alt="" width="36" align="top"> padfan

A Windows tray app that adjusts a Razer Laptop Cooling Pad's fan speed from CPU
temperature. G-Helper can keep running.

![The padfan curve editor and tray panel, both showing the same custom fan curve](docs/assets/hero.png)

- **See what it's doing.** Click the tray icon for the CPU temperature, fan target
  and active curve. A warning badge appears if the pad or temperature sensor stops
  responding.
- **Pick a curve.** Quiet, Medium, Aggressive, or your own.
- **Shape your own.** Drag points on a graph or type exact values.
- **Set and forget.** padfan remembers your choice and can start when you sign in.

Tested on the ASUS ROG Zephyrus G14 GA403UI / Ryzen 9 8945HS with the Razer Laptop
Cooling Pad (`1532:0F43`). See [hardware support and behavior](docs/hardware.md)
before using another setup.

## Download and first use

Requires Windows x64 and the existing ASUS System Control Interface driver.
Keep the installed Razer drivers; operation after complete Razer removal has
not been established.

Close Synapse and other external pad controllers. If padfan is already running,
choose **Quit** before inspecting or launching another controller. padfan keeps
the pad's lighting off; quitting leaves the last fan demand in place.

Download the [Windows x64 ZIP](https://github.com/pszemraj/padfan/releases/latest/download/padfan-windows-x86_64.zip),
extract it and open `padfan.exe`. Rust is only needed to build from source.

padfan opens as a fan icon in the notification area, with no main window. Look
under **Show hidden icons** if Windows puts it in the overflow; drag it onto the
taskbar to keep it visible.

### Build from source

Building requires Git, Rust with the MSVC toolchain and C++ build tools.
From PowerShell in the directory where you want the checkout (skip `git clone`
and `cd` if you already have it):

```powershell
git clone https://github.com/pszemraj/padfan.git
cd padfan
cargo build --release
$exe = (Resolve-Path .\target\release\padfan.exe).Path
& $exe inspect | Out-Host
& $exe curves | Out-Host
Start-Process -FilePath $exe
```

`inspect` prints CPU temperature, fan feedback, brightness and saved presets.
`curves` prints the RPM targets for each mode. The last command opens the tray app.

## Tray controls

<img src="docs/assets/tray-menu.png" alt="padfan right-click menu: live status, four fan modes, Edit custom curve, Start at sign-in and Quit" width="232" align="right">

**Click** the fan icon for the panel shown above. **Right-click** it for a menu
with the same choices.

The first launch uses Aggressive. Mode changes apply at the next one-second
sample, and your selection is remembered for the next launch. **Quit** stops
control without commanding fan-off.

Both follow the Windows light or dark app theme. The panel also works from the
keyboard: arrow keys or Tab to move, Enter to choose, Esc to close.

<br clear="right">

### Fan modes

![Fan target by CPU temperature for the Quiet, Medium and Aggressive presets](docs/assets/curves.svg)

| Mode | Behavior |
| --- | --- |
| Quiet | About 1000 RPM at 85°C, 1950 at 90°C and 2550 at 100°C. |
| Medium | Reaches 2200 RPM at 90°C and stays there. |
| Aggressive | Reaches 2700 RPM at 80°C. |
| Custom | Your own curve; starts as a copy of Medium. |

Choose **Edit custom curve…** to change Custom. Drag a point to move it,
double-click to add one and right-click to remove one, or type `temperature:RPM`
values beside the graph. **Save** selects Custom and applies the curve;
**Cancel** discards changes. The [configuration
reference](docs/reference.md#custom-curve) covers point syntax, limits and the
settings file.

## Install for your user

Choose **Quit** if padfan is running. Open PowerShell in the folder containing
`padfan.exe`; for a source build, run `cd .\target\release` from the checkout
first. Copy the executable to a stable per-user location:

```powershell
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\padfan'
New-Item -ItemType Directory -Path $installDir -Force | Out-Null
$exe = Join-Path $installDir 'padfan.exe'
Copy-Item -LiteralPath .\padfan.exe -Destination $exe -Force
Start-Process -FilePath $exe -WindowStyle Hidden
```

Then turn on **Start at sign-in** from the tray icon. No administrator rights or
PATH change are needed; use the installed executable's full path for CLI commands.
See the reference to [add a Start Menu shortcut](docs/reference.md#start-at-sign-in)
or to [update, disable startup or uninstall](docs/reference.md#updating-and-removing-padfan).

## Documentation

- [Command and configuration reference](docs/reference.md): foreground control,
  stop commands, flags, curve points and settings.
- [Hardware and protocol notes](docs/hardware.md): sensor behavior, status
  messages, lighting, reconnection, compatibility and protocol sources.
- [Development and testing](docs/testing.md): build checks, the reversible
  physical test, validation records and unverified hardware workflows.

Licensed under the [MIT License](LICENSE).
