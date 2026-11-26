# 05 — System & Hardware Drivers

Reference target: **Kronos Thunder V006** (`JL701N` / `br28`, `466×466` AMOLED).

---

## 1. Main 1 Hz System Tick (`0x605C0FE`) `[L/E]`
Runs every second: RTC drift correction (900/1000/1100 ms) → display refresh → accelerometer sample → wrist-raise gesture → pedometer → sleep motion bucket → stress measurement on minutes `x7` → anti-lost RSSI check (`-91/-74 dBm`) → step goal → midnight rollover → stopwatch & screen timeout → charging status & battery voltage (every 6 s while charging) → persists `CFG` if dirty.

## 2. Reminders (`0x601D47A`)
Callback table at `SYS+1024`:
- `256` alarm (repeats every 10 min up to 3×)
- `257` sedentary
- `258` schedule *(null)*
- `259` anti-lost
- `260` alarm end
- `261` step goal *(null; handled in 1 Hz tick)*
- `262` drink water (`CFG+1189`)
- `263` wash hands *(null)*
- `264` DND
- `266` menstrual cycle

## 3. Power, Timers & Tasks
- **Battery:** `ADC * 4 / 10` in centivolts (`0x6004AA6`). Display state at `SYS+72`.
- **Wrist gesture:** `x ∈ [-1024, 500]`, `|y| ≤ 500`, `z ≥ 200` (`1024 = 1 g`) for 3 consecutive samples.
- **Timers:** software (`0x6058EB0`) and 3 hardware timers (`0x15ADB8`, 3000 ticks/ms) `[T]`.
- **UI task (`app_core`, `0x6038842`):** receives `[0, event, key]`, `[1, 1|2|3, x|(y<<16)]`, `[2, …]`. Bluetooth, audio, and GPS run in separate tasks.

## 4. Hardware Drivers & Verified Reference Unit `[L/H]`

The firmware bundles multiple hardware drivers and probes chips at boot:

| Subsystem | Bundled Drivers `[L]` | Verified on Reference Unit `[H]` |
|---|---|---|
| Display (`466×466` AMOLED, SPI) | `SH8601A`, `NA3311` | — |
| Touch controller (I²C) | `CST816S`, `CHS5816`, `BL6133` | — |
| Accelerometer | `SC7A20`, `DA267`, `KX022` | `SC7A20` (`SL7A20x` sub-ID `0x28`, `SYS+8=0x18`, `SYS+9=7`) |
| Optical HR / SpO₂ | `VC30F` / `VC30FX` | `VC30F-S` (`GUI+4450=15`) |
| Magnetometer | `QMC6309` | — |
| GPS | `UC6228` / `CC1165W` | External UART-loaded firmware (`070E`) |
| Barometer | None identified | — |

Hardware flags observed in RAM (`SYS+8036..8038`): `DF 77 3D` `[H]`.
