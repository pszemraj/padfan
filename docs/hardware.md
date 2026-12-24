# Hardware and protocol notes

[Back to the README](../README.md)

## Compatibility

padfan has two hardware dependencies. It checks neither the laptop model nor the
CPU, and it needs no administrator rights.

**CPU temperature.** padfan asks the ASUS System Control Interface driver for the
same reading that [G-Helper](https://github.com/seerge/g-helper) uses first. ASUS
laptops that answer should work. Some models don't report it
([example](https://github.com/seerge/g-helper/issues/5794)). G-Helper then tries a
Windows thermal zone instead; padfan has no such fallback, so a temperature shown in
G-Helper doesn't guarantee one in padfan. Laptops from other brands have no ASUS
driver to ask; [issue 1](https://github.com/pszemraj/padfan/issues/1) covers
supporting them.

**Cooling pad.** padfan controls only the Razer Laptop Cooling Pad with USB ID
`1532:0F43`, through the HID driver built into Windows. Tests so far were on a
laptop with Razer's drivers installed. The commands don't use those drivers, but
running without them is untested.

To check a laptop, start the tray app and click its icon, or run
[`padfan inspect`](reference.md#running-commands). On a laptop without the reading,
the status is `CPU temperature unavailable`. padfan then never changes the fan
speed, but it still turns off the pad's lights.

Close Synapse and other apps that control the pad before starting padfan. It refuses
to run beside known Synapse (3 and 4), FanControl, OpenBlade and R-Helper processes,
and exits if one appears. FanControl is refused even if it only drives other fans.
This check is not a device lock shared with those applications.

## Status messages

The tray tooltip, menu and panel report the latest sample. A warning badge on the
icon marks a fault:

| Status | Meaning |
| --- | --- |
| `CPU 71 °C · target 2450 RPM` | Normal. The target is the last demand the pad acknowledged, not a measured fan speed. |
| `Cooling pad not found, retrying` | No pad is connected. Check its USB connection. padfan reconnects by itself. |
| `Cooling pad not responding, retrying` | The pad is present but a request failed. The panel shows the underlying error. |
| `CPU temperature unavailable, holding 2450 RPM` | Readings stopped, so the last target stays in place. The panel shows that speed and the underlying error on separate lines. |
| `CPU temperature unavailable` | There has been no valid reading since padfan started. Check that the ASUS driver is installed; if it is, this laptop may not report the temperature. |

## Sensor and pad behavior

padfan reads the CPU temperature only. It does not follow the GPU, which can heat up
on its own in games.

The ASUS CPU sensor can differ from AMD Tctl/Tdie. Missing readings, failed
driver calls and readings outside 1–125°C retain the last good demand. Before
the first good reading, existing pad demand is left alone.

RPM is sent once on connection, when the rounded target changes, and again after
reconnect or a Windows resume notification. Failed device access is retried at
the next one-second sample. Brightness is read before any lighting write; zero
is left alone. A nonzero reading uses the pad-specific `0F/04` command, followed
by a readback. Brightness reads also detect disconnection while RPM is unchanged.

padfan's range is 500–2700 RPM, the same top speed as Synapse's Performance curve.
[OpenBlade's analysis](https://github.com/OpenBladeProject/openblade-core/blob/main/docs/cooling-pad.md)
reports that the pad accepts up to 3200 RPM; padfan does not go that high. It never
stops the fan either.

Controller speed feedback is not used to adjust demand: it can overshoot and
undershoot during settling. Neither fan preset saved in the pad is changed. ASUS
access is limited to the CPU-temperature read. The laptop's own fans, power limits,
GPU settings and G-Helper settings are untouched.

## Protocol references

padfan's code was written independently, from observing how the pad responds.
Protocol facts were checked against these projects; their source was not copied:

- [G-Helper ASUS CPU read at the tested revision](https://github.com/seerge/g-helper/blob/f62d584d24d4ea12ff902b873f9127edafbcd742/app/AsusACPI.cs#L490-L497) (GPL-3.0).
- [OpenBlade pad protocol and ownership notes](https://github.com/OpenBladeProject/openblade-core/blob/main/docs/cooling-pad.md) (GPL-3.0).
- [R-Helper pad lighting commands](https://github.com/e-khurmamatov/r-helper-compact/blob/main/librazer/src/cooling_pad/lighting.rs) (MIT).
- [FanControl Razer Cooling Pad plugin](https://github.com/Benson5650/FanControl.RazerCoolingPadPlugin) (no license identified).
