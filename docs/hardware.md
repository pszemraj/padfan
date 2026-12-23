# Hardware and protocol notes

[Back to the README](../README.md)

Tested with the Razer Laptop Cooling Pad (`1532:0F43`) and the ASUS ROG Zephyrus
G14 GA403UI / Ryzen 9 8945HS, using the existing ASUS System Control Interface
driver and Windows HID from an ordinary user process. G-Helper can keep running.
Operation after complete Razer driver removal has not been established.

Close Synapse and other external pad controllers before starting padfan. It
refuses known Synapse, FanControl, OpenBlade and R-Helper process names and exits
if one appears. This check is not a device lock shared with those applications.

## Sensor and pad behavior

The ASUS CPU sensor can differ from AMD Tctl/Tdie. Missing readings, failed
driver calls and readings outside 1–125°C retain the last good demand. Before
the first good reading, existing pad demand is left alone.

RPM is sent once on connection, when the rounded target changes, and again after
reconnect or a Windows resume notification. Failed device access is retried at
the next one-second sample. Brightness is read before any lighting write; zero
is left alone. A nonzero reading uses the pad-specific `0F/04` command, followed
by a readback. Brightness reads also detect disconnection while RPM is unchanged.

The tray tooltip, menu and panel report the latest sample. A warning badge on the
icon marks the three faults:

| Status | Meaning |
| --- | --- |
| `CPU 71 °C · target 2450 RPM` | Normal. The target is the last demand the pad acknowledged, not a measured fan speed. |
| `Cooling pad not found, retrying` | No pad is connected. Check its USB connection. |
| `Cooling pad not responding, retrying` | The pad is present but a request failed. The panel shows the underlying error. |
| `CPU temperature unavailable, holding 2450 RPM` | The ASUS driver returned no valid reading, so the last target stays in place. The panel shows the underlying error. |

Controller speed feedback is not used to adjust demand: it can overshoot and
undershoot during settling. Neither saved fan preset is changed. ASUS access is
limited to the CPU-temperature read. Internal fans, G-Helper settings, power
limits and GPU settings are untouched.

## Protocol references

This implementation uses the supplied hardware observations and independently
written code. Protocol facts were checked against these projects; their source
was not copied:

- [G-Helper ASUS CPU read at the tested revision](https://github.com/seerge/g-helper/blob/f62d584d24d4ea12ff902b873f9127edafbcd742/app/AsusACPI.cs#L490-L497) (GPL-3.0).
- [OpenBlade pad protocol and ownership notes](https://github.com/OpenBladeProject/openblade-core/blob/main/docs/cooling-pad.md) (GPL-3.0).
- [R-Helper pad lighting commands](https://github.com/e-khurmamatov/r-helper-compact/blob/main/librazer/src/cooling_pad/lighting.rs) (MIT).
- [FanControl Razer Cooling Pad plugin](https://github.com/Benson5650/FanControl.RazerCoolingPadPlugin) (no license identified).
