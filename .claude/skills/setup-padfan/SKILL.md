---
name: setup-padfan
description: Check whether this Windows laptop can run padfan, then build it from source, install, configure and verify it. Use when the user wants padfan set up or updated on their own machine. Not for developing padfan.
---

# Set up padfan

padfan is a Windows tray app that sets a Razer Laptop Cooling Pad's fan speed from
the laptop's CPU temperature. Follow these steps in order, in PowerShell, as the
normal user.

Do not elevate, install drivers or build tools, change security settings, or close the
user's other apps. If a step needs one of those, explain why and let the user do it.

Later steps reuse `$new` and `$exe`. If your shell does not keep variables between
calls, set them again.

## 1. Check the laptop

This only reads:

```powershell
$env:PROCESSOR_ARCHITECTURE
(Get-CimInstance Win32_ComputerSystem).Manufacturer
Get-PnpDevice -PresentOnly |
    Where-Object { $_.FriendlyName -like 'ASUS System Control Interface*' -or $_.InstanceId -like 'USB\VID_1532&PID_0F43*' } |
    Select-Object Status, FriendlyName, InstanceId | Format-List
Get-Process |
    Where-Object { $_.ProcessName -match 'synapse|^RazerAppEngine$|^fancontrol$|^openblade|^r-helper|^padfan$' } |
    Select-Object ProcessName, Id, Path | Format-List
Get-Command git, cargo -ErrorAction SilentlyContinue | Select-Object Name, Source | Format-List
if (Get-Command rustc -ErrorAction SilentlyContinue) { rustc -vV }
```

Work down this table. Whenever the user has to change something, run the check again
afterwards.

| Result | What to do |
| --- | --- |
| Architecture is not `AMD64` | Stop. padfan is only built for x64 Windows. |
| No ASUS System Control Interface, on an ASUS laptop | Stop. Send the user to [ASUS's driver instructions](https://www.asus.com/support/faq/1039718/). |
| No ASUS System Control Interface, on another brand | Stop. padfan can't read this laptop's temperature yet; see [issue 1](https://github.com/pszemraj/padfan/issues/1). |
| No device with `VID_1532&PID_0F43` | Ask the user to connect the pad's USB cable and power adapter and press its power button. Other cooling pads are not supported. |
| Synapse, RazerAppEngine, FanControl, OpenBlade or R-Helper is running | Ask the user to quit it. padfan won't run beside it. |
| Git or cargo is missing, or the `host` line is not `x86_64-pc-windows-msvc` | Ask the user to install [Git](https://git-scm.com/downloads/win) or [Rust](https://rustup.rs/) with the MSVC toolchain and Visual C++ build tools. |
| padfan is running | This is an update. Note its path, and keep the user's mode and sign-in setting. |

## 2. Ask the user once

Say what will happen, then get their answers in one message:

- padfan turns the pad's lights off while it runs. There is no setting for this.
- Quitting padfan leaves the fan at its last speed. The pad's own fan button changes
  it; holding that button for three seconds stops the fan.
- padfan is built from source, and the checkout is kept for later updates.

Ask whether to go ahead and where to keep the checkout, unless you are already in one.
For a new install, also ask which mode to start in and whether padfan should start when
they sign in:

| Mode | Fan speed |
| --- | --- |
| `quiet` | 500 RPM up to 50°C, 1000 at 85°C, then up to 2550 at 100°C |
| `medium` | 1000 RPM at 40°C, rising to 2200 at 90°C |
| `aggressive` | 2000 RPM at 55°C, rising to 2700 at 80°C |

They can switch modes or draw their own curve later from the tray icon.

## 3. Build padfan

In the directory the user chose:

```powershell
git clone https://github.com/pszemraj/padfan.git
cd padfan
cargo build --release
$new = (Resolve-Path .\target\release\padfan.exe).Path
& $new --version | Out-Host
```

In an existing checkout, skip the first two lines. For an update, run
`git pull --ff-only` in their place; if that fails or there are uncommitted changes,
ask the user what to do.

| Build error | What to do |
| --- | --- |
| `link.exe` not found | The Visual C++ build tools are missing. Ask the user to install them. |
| A package needs a newer `rustc` | Ask whether you may run `rustup update stable`. |
| `padfan.exe` can't be replaced | padfan is running from this checkout. Ask the user to choose **Quit**, then build again. |

## 4. Test it before installing

`inspect` reads the temperature and the pad without changing either. It refuses to run
beside another padfan, so stop that first:

```powershell
if (Get-Process padfan -ErrorAction SilentlyContinue) {
    & $new stop | Out-Host
    Wait-Process -Name padfan -Timeout 10 -ErrorAction SilentlyContinue
}
& $new inspect | Out-Host
"exit code $LASTEXITCODE"
```

Continue only if the exit code is 0 and the `ASUS CPU` line shows a believable
temperature. Otherwise run it once more, because a single reading can fail. If it
fails again, don't install: tell the user the exact message. A repeated `invalid ASUS
temperature` although the driver is present suggests that this model doesn't report its
CPU temperature. padfan would then never change the fan speed, but would still turn
off the pad's lights.

If you stopped a running copy for an update that you now can't finish, start it again:
`Start-Process -FilePath '<path from step 1>' -WindowStyle Hidden`.

## 5. Install and configure

```powershell
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\padfan'
$exe = Join-Path $installDir 'padfan.exe'
New-Item -ItemType Directory -Path $installDir -Force | Out-Null
Copy-Item -LiteralPath $new -Destination $exe -Force
```

Save the chosen mode, unless the user already has settings:

```powershell
$mode = 'quiet'   # the user's choice
$settings = Join-Path $env:APPDATA 'padfan\settings.txt'
if (-not (Test-Path -LiteralPath $settings)) {
    New-Item -ItemType Directory -Path (Split-Path $settings) -Force | Out-Null
    Set-Content -LiteralPath $settings -Value "mode=$mode" -Encoding ascii
}
Get-Content -LiteralPath $settings
& $exe custom | Out-Host
"exit code $LASTEXITCODE"
```

Keep the `ascii` encoding: padfan rejects a file that starts with a byte-order mark.
`custom` prints the saved custom curve and fails if the settings file is invalid. If
settings from an earlier install were kept and their mode isn't the one the user chose,
tell them; they can switch from the tray icon.

For a new install, if the user wants padfan to start at sign-in:

```powershell
$shortcut = Join-Path ([Environment]::GetFolderPath('Startup')) 'padfan.lnk'
if (-not (Test-Path -LiteralPath $shortcut)) {
    Set-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name padfan -Value "`"$exe`""
}
```

This is the entry that **Start at sign-in** in the tray controls. A `padfan.lnk` from
version 0.1.0 already does the same job, and having both would start padfan twice.

## 6. Start it and confirm

```powershell
Start-Process -FilePath $exe -WindowStyle Hidden
Start-Sleep -Seconds 5
Get-Process padfan | Select-Object Id, Path | Format-List
```

Expect one process, running from `$exe`. That shows padfan started, not that it
controls the fan. Ask the user to click the fan icon in the notification area, which
may be under **Show hidden icons**, and tell you what the panel says:

- A CPU temperature and a fan target mean it is working.
- For a warning, look it up in the
  [status messages](https://github.com/pszemraj/padfan/blob/main/docs/hardware.md#status-messages).

Don't report success until they have confirmed it. Then tell the user:

- where the checkout and the installed copy are, and which mode and sign-in setting
  you chose;
- that clicking the icon switches modes, edits the custom curve and changes the
  sign-in setting;
- that [the reference](https://github.com/pszemraj/padfan/blob/main/docs/reference.md#updating-and-removing-padfan)
  explains how to update or remove it.
