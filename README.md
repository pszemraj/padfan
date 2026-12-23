# padfan

A Windows tray app that adjusts a Razer Laptop Cooling Pad's fan speed from CPU
temperature. Choose Quiet, Medium, Aggressive or an editable Custom curve from
the tray menu. G-Helper can keep running.

<p>
  <img src="docs/assets/tray-menu.png" alt="padfan tray menu with Quiet selected and all four fan modes" width="230" align="top">
  <img src="docs/assets/custom-curve.png" alt="padfan custom curve editor showing temperature and RPM points" width="440" align="top">
</p>

Tested on the ASUS ROG Zephyrus G14 GA403UI / Ryzen 9 8945HS with the Razer Laptop
Cooling Pad (`1532:0F43`). See [hardware support and behavior](docs/hardware.md)
before using another setup.

Licensed under the [MIT License](LICENSE).

## Download and first use

Requires Windows x64, the [Visual C++ v14 x64 runtime](https://aka.ms/vc14/vc_redist.x64.exe)
and the existing ASUS System Control Interface driver.
Keep the installed Razer drivers; operation after complete Razer removal has
not been established.

Close Synapse and other external pad controllers. If padfan is already running,
choose **Quit** before inspecting or launching another controller. padfan keeps
the pad's lighting off; quitting leaves the last fan demand in place.

Download the [Windows x64 ZIP](https://github.com/pszemraj/padfan/releases/latest/download/padfan-windows-x86_64.zip),
extract it and open `padfan.exe`. Rust is only needed to build from source.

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
`curves` prints the RPM targets for each mode. Launching the executable opens a
fan icon in the notification area, with no console or main window. Look under
**Show hidden icons** if Windows puts it in the overflow.

## Tray controls

Click or right-click the fan icon to select a mode:

| Mode | Behavior |
| --- | --- |
| Quiet | About 1000 RPM at 85°C, 1950 at 90°C and 2550 at 100°C. |
| Medium | Reaches 2200 RPM at 90°C and stays there. |
| Aggressive | Reaches 2700 RPM at 80°C. |
| Custom | Your own curve; starts as a copy of Medium. |

The first launch uses Aggressive. Mode changes apply at the next one-second
sample, and your selection is remembered for the next launch. **Quit** stops
control without commanding fan-off.

Choose **Edit custom curve…** to edit temperature/RPM points. **Save** selects
Custom and applies the curve; **Cancel** discards changes. The [configuration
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

A PATH change is unnecessary; use the installed executable's full path for CLI
commands. See [start at sign-in](docs/reference.md#start-at-sign-in) to add Start
Menu and login shortcuts, or [updating and removing padfan](docs/reference.md#updating-and-removing-padfan)
to update, disable startup or uninstall.

## Documentation

- [Command and configuration reference](docs/reference.md): foreground control,
  stop commands, flags, curve points and settings.
- [Hardware and protocol notes](docs/hardware.md): sensor behavior, lighting,
  reconnection, compatibility and protocol sources.
- [Development and testing](docs/testing.md): build checks, the reversible
  physical test, validation records and unverified hardware workflows.
