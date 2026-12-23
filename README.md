# <img src="docs/assets/icon.svg" alt="" width="36" align="top"> padfan

A small Windows tray app for the
[Razer Laptop Cooling Pad](https://www.razer.com/gaming-pc-accessories/razer-laptop-cooling-pad).
It sets the pad's fan speed from your laptop's CPU temperature, without running Razer
Synapse. It currently supports ASUS laptops:
[check whether yours will work](#will-it-work-on-my-laptop).

![The padfan curve editor and tray panel, both showing the same custom fan curve](docs/assets/hero.png)

- **See what it's doing.** Click the tray icon for the CPU temperature, fan target
  and active curve. A warning badge appears if the pad or temperature sensor stops
  responding.
- **Pick a curve.** Quiet, Medium, Aggressive, or your own.
- **Shape your own.** Drag points on a graph or edit their exact values.
- **Set and forget.** padfan remembers your choice and can start when you sign in.

## Will it work on my laptop?

You need 64-bit Windows, the
[Razer Laptop Cooling Pad](https://www.razer.com/gaming-pc-accessories/razer-laptop-cooling-pad)
(USB ID `1532:0F43`) and an ASUS laptop that reports its CPU temperature through
ASUS's driver. Nothing in
padfan depends on a particular model or CPU brand, but it has only been tested on
one laptop.

| Setup | Status |
| --- | --- |
| ASUS ROG Zephyrus G14 GA403UI (Ryzen 9 8945HS), Windows 11 | Tested |
| Other ASUS laptops | Should work, unless the model doesn't report its CPU temperature. [Some don't.](docs/hardware.md#compatibility) |
| ASUS laptops that never had Razer software installed | Probably works; not tested |
| Laptops from other brands | Not yet: padfan can't read their CPU temperature ([planned](https://github.com/pszemraj/padfan/issues/1)) |
| Other cooling pads | Not supported |

Most ASUS laptops already have the driver. To check, open Device Manager and look
under **System devices** for **ASUS System Control Interface**. If it's missing,
follow [ASUS's download instructions](https://www.asus.com/support/faq/1039718/).

## Download and first use

1. Close Razer Synapse and any other app that controls the pad. padfan won't run
   alongside Synapse, FanControl, OpenBlade or R-Helper.
2. Download the [Windows x64 ZIP](https://github.com/pszemraj/padfan/releases/latest/download/padfan-windows-x86_64.zip),
   extract it and open `padfan.exe`. It isn't code-signed, so Windows may show a
   warning; **More info**, then **Run anyway** continues.
3. Find the fan icon in the notification area. There is no main window. Look under
   **Show hidden icons** if you don't see it, and drag it onto the taskbar to keep
   it visible.
4. Click the icon. A CPU temperature and fan target mean padfan is working. If you
   see a warning instead, look it up under
   [status messages](docs/hardware.md#status-messages).

The first launch uses **Aggressive**, which runs the fan at up to 2700 RPM. Pick a
quieter mode from the same panel.

Before you rely on it, know that:

- **The pad's lights stay off.** padfan turns them off while it runs, and there is
  no setting to change that.
- **Quitting doesn't stop the fan.** It stays at its last speed. Press the pad's fan
  button to change the speed, or hold it for three seconds to stop the fan
  ([Razer's guide](https://dl.razerzone.com/master-guides/RazerSynapse4/LaptopCoolingPad-00003907-en.pdf)).
- **Your laptop's own settings aren't touched.** padfan only reads the CPU
  temperature, so it can run alongside G-Helper.

### Let a coding agent set it up

An agent that can run PowerShell on your laptop can check compatibility, install
padfan and configure it for you. Give it this prompt:

```text
Set up padfan on this laptop. Follow the instructions at
https://raw.githubusercontent.com/pszemraj/padfan/main/.claude/skills/setup-padfan/SKILL.md
```

It will ask before installing anything. In Claude Code, you can also run
`/setup-padfan` from a checkout of this repository.

### Build from source

Building requires Git, Rust with the MSVC toolchain and C++ build tools. Choose
**Quit** first if padfan is already running. From PowerShell in the directory where
you want the checkout (skip `git clone` and `cd` if you already have it):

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

Mode changes apply within about a second, and your selection is remembered for the
next launch. **Quit** stops control and leaves the fan at its last speed.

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

Choose **Edit custom curve…** to change Custom. Drag points on the graph, or edit
their °C and RPM values in the table beside it. **Save** selects Custom and applies
the curve; **Cancel** discards changes. The [configuration
reference](docs/reference.md#custom-curve) covers every editing shortcut, the limits
and the settings file.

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
- [Hardware and protocol notes](docs/hardware.md): compatibility, status messages,
  sensor behavior, lighting, reconnection and protocol sources.
- [Development and testing](docs/testing.md): build checks, the reversible
  physical test, validation records and unverified hardware workflows.

Licensed under the [MIT License](LICENSE).
