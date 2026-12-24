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

Later steps reuse `$new`, `$exe` and `$arguments`. If your shell does not keep variables
between calls, set them again.

## 1. Check the laptop

This only reads:

```powershell
$env:PROCESSOR_ARCHITECTURE
(Get-CimInstance Win32_ComputerSystem).Manufacturer
Get-PnpDevice -PresentOnly |
    Where-Object { $_.FriendlyName -like 'ASUS System Control Interface*' -or $_.InstanceId -like 'USB\VID_1532&PID_0F43*' } |
    Select-Object Status, FriendlyName, InstanceId | Format-List
Get-Process |
    Where-Object { $_.ProcessName -match 'synapse|^RazerAppEngine$|^fancontrol$|^openblade|^r-helper' } |
    Select-Object ProcessName, Id, Path | Format-List
Get-Command git, cargo -ErrorAction SilentlyContinue | Select-Object Name, Source | Format-List
if (Get-Command rustc -ErrorAction SilentlyContinue) { rustc -vV }

'padfan at sign-in:'
$shortcut = Join-Path ([Environment]::GetFolderPath('Startup')) 'padfan.lnk'
(Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run').padfan
if (Test-Path -LiteralPath $shortcut) {
    (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut) | Select-Object TargetPath, Arguments, WorkingDirectory | Format-List
}
'padfan running:'
(Get-CimInstance Win32_Process -Filter "Name='padfan.exe'").CommandLine
'padfan in the default location:'
Test-Path (Join-Path $env:LOCALAPPDATA 'Programs\padfan\padfan.exe')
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

Then decide whether this is a new install or an update. The installed copy is the first
of these that exists:

1. the one that starts at sign-in;
2. the one that is running, unless it is in a checkout's `target` folder;
3. the one in the default location.

If there is one, this is an update. Set `$exe` to its path. Set `$arguments` to everything
after the path, for example `$arguments = '--config "D:\fan\settings.txt"'`. Use the
arguments it is running with, or if it isn't running, the ones at sign-in. If the two
differ, tell the user. Update that copy where it is, and leave the user's settings and
sign-in setting alone.

padfan looks for a relative `--config` path, such as `fan.txt`, in the directory it was
started in. If the file isn't there, it uses its default settings without an error. For
the shortcut, that directory is its `WorkingDirectory`; otherwise ask the user where they
start padfan. Put the file's full path in `$arguments`, and check it with
`Test-Path -LiteralPath`. If there is no such file, ask the user.

## 2. Ask the user once

Say what will happen, then get their answers in one message:

- padfan turns the pad's lights off while it runs. There is no setting for this.
- Quitting padfan leaves the fan at its last speed. The pad's own fan button changes
  it; holding that button for three seconds stops the fan.
- padfan is built from source, and the checkout is kept for later updates.
- A running padfan is stopped while you test the new build, and the installed copy is
  started at the end.

Always ask whether to go ahead. For an update, say which copy you will replace. If you
are not already in a checkout, ask where to keep it. For a new install, also ask which
mode to start in and whether padfan should start when they sign in:

| Mode | Fan speed |
| --- | --- |
| `quiet` | 500 RPM up to 50°C, 1000 at 85°C, then up to 2550 at 100°C |
| `medium` | 1000 RPM at 40°C, rising to 2200 at 90°C |
| `aggressive` | 2000 RPM at 55°C, rising to 2700 at 80°C |

They can switch modes or draw their own curve later from the tray icon.

## 3. Build padfan

In the directory the user chose:

```powershell
$new = $null
git clone https://github.com/pszemraj/padfan.git
if ($?) {
    cd padfan
    cargo build --release
    if ($?) {
        $new = (Resolve-Path .\target\release\padfan.exe).Path
        & $new --version | Out-Host
    }
}
```

In an existing checkout, run `git pull --ff-only` instead of `git clone` and leave out
`cd padfan`. If `git status --short` lists changes beforehand, or the pull fails, ask the
user what to do.

Continue only if this prints a version. A failed build leaves any older `padfan.exe` in
`target\release`, so never install that file after an error.

| Build error | What to do |
| --- | --- |
| `link.exe` not found | The Visual C++ build tools are missing. Ask the user to install them. |
| A package needs a newer `rustc` | Ask whether you may run `rustup update stable`. |
| `padfan.exe` can't be replaced | padfan is running from this checkout. Run `.\target\release\padfan.exe stop`, then build again. |
| Anything else | Stop and show the user the error. |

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

If you stopped a running copy and now can't finish, start that copy again with the
arguments it was running with.

## 5. Install

An update keeps `$exe` from step 1. Only for a new install, set it to the default
location:

```powershell
$exe = Join-Path $env:LOCALAPPDATA 'Programs\padfan\padfan.exe'
```

Either way, copy the new build there:

```powershell
New-Item -ItemType Directory -Path (Split-Path $exe) -Force | Out-Null
if ($exe -ne $new) { Copy-Item -LiteralPath $new -Destination $exe -Force -ErrorAction Stop }
& $exe --version | Out-Host
```

An update skips the rest of this step. Don't create a settings file for it: without one,
padfan uses its default mode, Aggressive, and that may be what the user has been running.

For a new install, save the chosen mode, unless there are settings from an earlier one:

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

If the user of a new install wants padfan to start at sign-in, add the entry that
**Start at sign-in** in the tray controls:

```powershell
Set-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name padfan -Value "`"$exe`""
```

## 6. Start it and confirm

If `$arguments` includes `run`, this copy has no tray icon to check later. First run it
for ten seconds with the same arguments, but without `--quiet` or `-q`. For example, for
`run --curve quiet --quiet`:

```powershell
$stop = Start-Job { Start-Sleep -Seconds 10; & $args[0] stop | Out-Null } -ArgumentList $exe
& $exe run --curve quiet | Out-Host
$stop | Wait-Job | Remove-Job
```

A line such as `CPU 71 C -> 800 RPM` means it controls the fan. If there is none, don't
go on: tell the user the exact message.

Then start the installed copy:

```powershell
$start = @{ FilePath = $exe; WindowStyle = 'Hidden' }
if ($arguments) { $start.ArgumentList = $arguments }
Start-Process @start
Start-Sleep -Seconds 5
(Get-CimInstance Win32_Process -Filter "Name='padfan.exe'").CommandLine
```

Expect one line, with `$exe` and `$arguments`. Then repeat the
`padfan at sign-in` part of step 1. For an update, it must show what it showed before.
For a new install, it must show one entry, for `$exe`, or none if the user didn't want
one.

Unless this copy runs without a tray icon, that shows padfan started, not that it
controls the fan. Ask the user to click the fan icon in the notification area, which may
be under **Show hidden icons**, and tell you what the panel says:

- A CPU temperature and a fan target mean it is working.
- For a warning, look it up in the
  [status messages](https://github.com/pszemraj/padfan/blob/main/docs/hardware.md#status-messages).
- After an update, the mode and curve must be the ones the user had before. If they
  aren't, padfan is using another settings file: check the path in `$arguments`.

Don't report success until they have confirmed it, or the ten-second run has shown a fan
target. Then tell the user:

- where the checkout and the installed copy are, and which mode and sign-in setting
  you chose for a new install;
- that clicking the icon, if there is one, switches modes, edits the custom curve and
  changes the sign-in setting;
- that [the reference](https://github.com/pszemraj/padfan/blob/main/docs/reference.md#updating-and-removing-padfan)
  explains how to update or remove it.
