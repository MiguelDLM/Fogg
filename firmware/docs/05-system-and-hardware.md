# 05 — System & Hardware Drivers

Reference target: **Kronos Thunder V006** (`JL701N` / `br28`, `466×466` AMOLED).

---

## 1. Main 1 Hz System Tick (`0x605C0FE`) `[L/E]`
Runs every second: RTC drift correction (900/1000/1100 ms) → display refresh → accelerometer sample → wrist-raise gesture → pedometer → sleep motion bucket → stress measurement on minutes `x7` → anti-lost RSSI check (`-91/-74 dBm`) → step goal → midnight rollover → stopwatch & screen timeout → charge state & battery sample (every 2 s while charging or full, every 7 s otherwise; §3) → persists `CFG` if dirty.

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
- **Battery:** see below. Display state at `SYS+72`.
- **Wrist gesture:** `x ∈ [-1024, 500]`, `|y| ≤ 500`, `z ≥ 200` (`1024 = 1 g`) for 3 consecutive samples.
- **Timers:** software (`0x6058EB0`) and 3 hardware timers (`0x15ADB8`, 3000 ticks/ms) `[T]`.
- **Named software timers `[L/E]`:** `sub_6037F78(slot, name, —, ms, repeat, callback)` = create (`sub_601C406` → `sub_601C3D0`) then start (`sub_6004C18` → `sys_timer_add` / `sys_timeout_add`). **`ms` is read from `r3`; `r2` is unused**, and `repeat` and `callback` are on the stack. `sub_6004F26(slot, ms)` (`systemTimerReStart`) re-arms an existing timer slot with a new delay; `sub_6000DC2(slot)` deletes it. The table at `0x161890` has 30 entries of 16 B (callback, ms, system id u16, repeat u8, name). Without a callback, nothing is created. Everything is a no-op until `GUI+1368` is set.
- **CPU clock `[L/H]`:** `sub_600274A` picks the system clock from a 72-entry scenario table (`0x60FD884`), adds the demand of each active feature (`GUI+4850`, 10 slots), and rounds up to the steps at `0x60ECEAF`: **48, 64, 96, 128, 192 MHz**. Above 192 it logs `clock overlimit!!!` and uses 192. Features request/release clocks with `sub_6006F76(id)` / `sub_600280A(id)` (both idempotent); scenario id `5` (`PC_IDLE_CLOCK`, 192 MHz) is unused by the OEM firmware.
- **UI task (`app_core`, `0x6038842`):** receives `[0, event, key]`, `[1, 1|2|3, x|(y<<16)]`, `[2, …]`. Bluetooth, audio, and GPS run in separate tasks.

### Battery percentage `[L]`, run on the OEM code in `jlufw-emu` (`tests/battery.rs`) `[T]`
It is **voltage only**: no coulomb counting or fuel gauge was found in this path.

1. **Voltage.** `get_vbat_level` (`0x6004AA6`) = `sub_6004A48(0x60011) * 4 / 10`, in centivolts. The channel's value is the mean of the non-zero entries of 16 samples (`GUI+8422`, `0x60049A6`), a quarter of the battery in mV.
2. **Table** (`0x605C094`): linear interpolation between 11 points, 10 % apart. `GUI+6112` (charger voltage present) picks the table. At or below the first point is 0, above the last is 100.

   | % | 0 | 10 | 20 | 30 | 40 | 50 | 60 | 70 | 80 | 90 | 100 |
   |---|---|---|---|---|---|---|---|---|---|---|---|
   | on battery (`0x60F0D36`), cV | 341 | 362 | 367 | 370 | 375 | 380 | 387 | 395 | 406 | 417 | 425 |
   | on charger (`0x60F0D50`), cV | 348 | 377 | 383 | 386 | 389 | 394 | 400 | 407 | 417 | 425 | 430 |

3. **Sampling** (in `cdTicksTimer`, `0x605C0FE`, once a second; the decompiler output omits this function). 10 table results go to `GUI+4840`; they are sorted and **the 4 highest are averaged**. Before the first value is accepted a sample is taken every second; then every 2 s in states 2 and 4, every 7 s otherwise.
4. **Charge state** (`GUI+564`, from the event bits at `0x15ACA0`, `0x605C05C`): 0 on battery, 1 just plugged (one tick), 2 charging, 3 just unplugged (one tick), 4 full.
5. **Shown value** (`GUI+4`), one step per 10 samples:

   | State | Rule |
   |---|---|
   | first value | taken as is |
   | 0, 3 | only falls, by 1 (at most 1 point per 70 s) |
   | 1, 2 | only rises, by 1 (1 point per 20 s in state 2), up to 99. If the shown value is at least 21 and the average is 20 or more above it, it jumps to the average + 1 (maximum 99) |
   | 2 with average 100 at 99 | a 30-minute timer (`0x6000DD8`) then sets 100 |
   | 4 | only rises, by 1, up to 100 |

6. **Across restarts:** `CFG+5816` (flag), `+5817` (percentage), `+5820` (voltage x 100) are saved on power-off (`0x6004AE4`). At the first sample they are restored if the voltage is at least 95 % of the saved one and the saved percentage is not below the new reading minus 30.
7. **Reported over BLE** (`0203`, `0x6054340`): `< 10` reads 10, `> 95` reads 100, anything else is rounded **down** to tens. So `50` means 50..59.
8. **Thresholds** `[L]`: warning tone 3.62 V and power-off 3.41 V (`GUI+9630/9632`); powering on without a charger, or unplugging it, below 3.41 V powers off; the UI task waits for more than 3.19 V; below 3.01 V charging starts at a reduced current (`0x6040754`).

- **The update check** (`JL_rcsp_update_msg_deal`, "can update?") refuses when `battery_percent()` is below 20: the shown value `GUI+4`, not a fresh voltage reading `[L]`.

### Battery ADC `[L/T]`
- Channel ids: `17` bandgap reference, `0x60011` battery (a quarter of it), `0x40011` die temperature, `0x80012` HPVDD. A 5 ms timer drives the conversions in turn; the interrupt is `0x604FA98`.
- `adc_value_to_voltage` (`0x6004A12`): `mV = raw * (801 +- 3 * n) / bandgap_raw`. `n` and its sign are the chip's factory trim, bits 27..31 of `GUI+3096` (bit 4 of the field = negative). Ratiometric, so it does not depend on the ADC's own supply.
- Both results go to 16-entry rings (`GUI+8388` bandgap, `GUI+8422` battery: write index, then entries 1..16), read as the mean of the non-zero entries. At boot the bandgap entry is 17 readings without the highest and lowest.

### Charger `[L]`
- Settings: 16 B of initialised data at `SYS+486`, given to `sub_603D126`. Values in this firmware `[E]`: `01 01 16 00 0B 06 01 00 01 00 64 00 32 00 DC 00`. Read by use: `+0/+1` enable flags, `+2` full-voltage code (22, upper range, added to a factory trim), `+3` full-current code, `+4` charge-current code (11), `+5` reduced current below 3.01 V (6), `+6/+7` 5 V pull-down, `+10/+12/+14` detection filters (100, 50, 220 ticks of 2 ms). The codes' values in volts and mA were not established.
- `0xF2C064` as the code uses it: bit 0 counts towards "full" (with bit 1, and `0xF2C18C` bit 2, on more than 9 consecutive checks, `0x605206C`); bit 1 = charger connected (event 4); bit 2 = 5 V present (`get_ldo5v_online_hw`). The 2 ms detector is `0x60520EC`.
- `batterySelectorSetChargeState` (`0x60405F6`) events: `4` plugged (state 1), `0` charging (2), `2` full (4), `5` unplugged (3).

**Checked on the reference watch through `mem-read`, charging `[H]`:** state 2 with the charger table; trim field 18 (reference 795 mV); battery ring mean 1032, so 4.12 V, which the table turns into 75, equal to `GUI+4`; the 16 charger bytes and the thresholds 362 / 341 as above.

Not studied: the volts and mA behind the charger codes, and any battery check inside the OTA loader itself.

### PC range limits and code in the external flash `[L/T]`
- `debug_init` (`0x603C75E`, run on **each** of the two cores) lets the program counter be only inside three ranges: internal flash code `0x6000120..0x616E63C`, RAM code `0x1710E0..0x17C908`, ROM `0x4..0x20000`. Registers are banked per core, at `0xFFE218 + core * 0x800`: pairs of (high, low) for the three ranges (`pc_rang_limit0/1` `0x1725B2/0x1725D2`, third `0x1725F2`).
- **The external flash window (`0x4000000`) is outside all three**, so jumping there on stock firmware is a CPU exception. The OTA path (`0x603B6CC`) opens the ranges to `0..0x7FFFFFFF` before leaving; the sleep code narrows range 0 for a while (`0x17297E` / `0x17298E`).
- `jlufw-emu` enforces them for the window only with `Cpu::pc_limits` (off by default: its boot does not run `debug_init`).
- **Probe** (mod `xip-probe`, key `07F3`, `jlufw ble xip <MAC> info|install|run`): writes a 166-byte function to the free sector `0xFE0000`, runs it from internal flash, then from the window with range 0 widened on the current core only, interrupts off, and restores it. Emulator: `tests/xip_probe.rs`.
- **On the reference watch** `[H]` (2026-11-30, core 1): the limits read `0x06000120..0xFE16E63C`, `0xF81710E0..0xF817C908`, `0xF8000004..0xF8020000`, so only the low 27 bits can be compared (RAM code would be outside otherwise); `SFC1_CON = 0x311803B5`; sector `0xFE0000` was blank; after `install` the window returned the same bytes as the NOR driver. `run`, 4 times, always core 1: the function returned `0xD541CEAC` from internal flash and from `0x4FE0000`, the value computed on the PC; limits read back as before and the watch kept answering. **The chip fetches instructions from the external flash window** once the PC limit allows it.
- Not shown by the probe: cache-miss behaviour and speed with large code (the function is 166 B), core 0, execution with interrupts on and across task switches or sleep. The sleep path rewrites range 0 with the OEM values (`0x17298E`), so a widened limit would not survive it: anything long-running needs the constant patched there and in `debug_init`.

### Buttons `[H]`, reference watch (reported by the owner, 2026-11-30)
- Three buttons. The middle one is a **rotating crown** (turn and press), used to navigate.
- **Holding the top button powers the watch off after about 8 s.**
- What does it `[L]`: `system_event_handler` (`0x6042CA8`) counts the key's hold events in `GUI+136` and calls `sys_enter_soft_poweroff(0)` on the 10th (only once `GUI+2152` is set by an earlier hold event). That is **software** in the main app task, not a chip reset: it should still work if only the UI task hangs, and not if the CPU stops with interrupts off. Whether the chip also has a hardware long-press reset (`0xF2C11C`) was not established.
- **Key codes `[H]`** (Diagnostico app, 2026-12-03, as the open window's `event(key, ev)` gets them): the **top button is key 21**, the **big middle button, pressed, is key 23**, the **bottom button is key 24**; turning the crown is 26 / 27 (docs/08 §4, `app-host`). Key 22 (home) was not seen from any of the three. The event codes of long presses were not written down yet.
- **Reset after three or four runs of the test app `[H]`, cause not found (pending):** the watch restarted several times while Diagnostico was used (tones and the magnetometer off, only opened and left with SALIR). `0706` read back **0 bytes** three times (including after Diagnostico v2 on 2026-12-03), so it is not a CPU fault caught by the `GOLD` handler: a power-off, or a hang cut by the watchdog. Breadcrumbs (`app-host` with `TRACE=1`, free sector `0xFE0000`) from Diagnostico v2 (256 B RAM, text buffer moved off the stack into `state_t`) show every open and every exit ending cleanly (`close_app` to its end, launcher drawn, display on), identical stack depths (`sp_draw = 0x486a78`, `sp_h_text = 0x4869d4` / `0x4869bc` / `0x4869ac`) and identical PSRAM heap (`0x0567d8` free, 2 blocks, `psram_alloc_ptr = 0x1a9828`) across all 4 opens — ruling out stack overflow/drift and PSRAM leaks — and the log stopping inside `h_text` (`fw_draw_text`) while drawing `"MAG: NO"` on the **4th `open()`** (`t = 152736 ms`, `h_text_enter` + `sp_h_text = 0x4869ac`, no `h_text_exit`). Also seen: the **middle button (key 23) pressed in the launcher is followed by key 5 and closes the window**, which is what looked like "leaving everything" after SALIR. Pending to isolate: why `fw_draw_text` hangs on the 4th open of Diagnostico while Notas does not (candidates: XIP `const u16` strings + external-flash font reads in `fw_draw_text`, ~10-11 `h_text` calls per draw vs 2-4 in Notas, `keep_awake(1)`, or `timer(250)`).

### Magnetometer and compass `[L]`; not yet seen on the watch
- **Drivers:** `MMC5603` (probed first, id register `0x39` = `0x10`) and `QMC6309` (`0x603C...`, version/wafer/die ids logged). The probe sets `GUI+151` = 1 (MMC5603) or 3 (QMC6309), `GUI+60` = 1 and creates the task `mag_sensor` (`0x6058CFE`) on semaphore `GUI+5448`. No magnetometer: `GUI+151` stays 0.
- **The task** runs every 40-50 ms while the semaphore is posted: raw field (`0x6016852`) and accelerometer (`GUI+426/428/430`, 1024 = 1 g, scaled to g), then the fusion (`0x6058BF6` for QMC, `0x6057690` for MMC): `GUI+5196` (3 floats, the calibrated field), `GUI+5336..5348` (calibration state), and **`GUI+5432` (3 floats, the fusion's output)** with `GUI+5444` = 1 once it settles. Which output is the azimuth is not read yet: the Diagnostico app shows the three.
  - **Tried in `jlufw-emu` (2026-12-04, `examples/compass_check.rs`), partial result.** Confirmed the fusion call's exact signature by reading what the task itself sets up right before calling it (not guessed): `mag_fusion(accel_xyz_ptr, field_xyz_ptr)`, both `i32[3]`, called with `r0` = a repacked accelerometer vector and `r1` = a repacked raw-field vector. Feeding synthetic level-accelerometer and rotating-field values through this call: `GUI+5436`/`+5440` come back as plausible floats (not `NaN`) once the calibration state (`GUI+5336..`) is zeroed first, but **`GUI+5432` itself stays `NaN` and `GUI+5444` (settled) never reaches 1**, under a flat-repeat feed and under a 72-step full-circle "calibration sweep" alike — so whatever makes the fusion consider itself settled needs something this probe did not supply (a third input, a different accelerometer encoding, or a longer/different calibration sequence). The compass window's own rendered rotation did not move at all across headings in this state (stuck at a single value), consistent with it never seeing a settled result.
  - **Net:** the calling convention is now a confirmed fact, useful on its own (e.g. for a future app that wants the raw fusion call without going through the task/semaphore machinery). The azimuth question itself is still open — not for lack of trying, but the settling condition needs more work to isolate.
- **Start and stop:** the compass window (`0x605F1F6`) opens with `0x601B282` (when `GUI+60` bits 0-1 = 01: sets bit 1 and starts the chip, then posts the semaphore) and closes with `0x6014AFA` (bits 0-1 = 11: clears bit 1, puts the chip in standby and waits the task out). The firmware also stops it itself (`0x601B2A0`). Its window then reads `GUI+5432` and the status byte into the `ui_compass` element, which rotates the dial image (`compass_bkimg_update` `0x6089EC6`).
- `app-host` ABI 3 does exactly that start / stop and gives the app the values (`fapp_sensors_t`).

### Tones `[L/H]`, verified on reference watch (`2026-12-03`)
- `sub_6002CFA(path, callback, priority)` is the firmware's tone player (`"mnt/sdfile/res/tone/power_on.*"`, priority 17 and 16; a non-zero result is "tone play err"). Other stock tones: `bt.*` (0), `low_power.*` (1), `music.*` (2). On the reference watch `[H]`, only `music.*` (id 2) played from `Diagnostico`; `0`, `1` and `3` did not sound.
- Called from the UI task (`app_core`) it plays at once; from another task it is sent to it (`0x6002C7E`).
- **Speaker volume `[L/H]`:** `TONE_VOL = 5` (`-32 dB` on DAC table `0x60F7DC0`) was practically inaudible; `TONE_VOL = 16` (`0 dB`, full scale) is clearly audible.
- **Direct sine-tone generator `[L/H]`:** `audio_dec_sine_app_create_by_parm` (`0x615D824`) + `audio_dec_app_open` (`0x615D8D8`) + `audio_dec_sine_app_close` (`0x615D718`) plays multi-segment sine chirps without `sdfile` (used by `app-host` for `Radar Dragon`).
  - `sin_param_t` is 16 bytes: `{ freq_hz * 512, points_at_16khz, win = 0, amp_0_100 }` (verified in `app.bin` at `0x60ACB3C`: `256000` = 500 Hz, `512000` = 1000 Hz, `1536000` = 3000 Hz). Passing `freq_hz` unscaled produces sub-audible infrasound.
  - **Auto-free / double-free pitfall `[L/H]`:** when the last segment exhausts its `points`, `sub_615E240` (`case 6 / 8`) automatically calls `sub_6002658` (`audio_dec_sine_app_close` + `free`); calling `fw_sine_close` afterwards causes a double-free reset on the 2nd tone. Setting `points = 0x7FFFFFFF` on the final segment prevents auto-close so `app-host`'s timer (`420–450 ms`, allowing DAC/PA startup) calls `fw_sine_close` exactly once.

## 4. Hardware Drivers & Verified Reference Unit `[L/H]`

The firmware bundles multiple hardware drivers and probes chips at boot:

| Subsystem | Bundled Drivers `[L]` | Verified on Reference Unit `[H]` |
|---|---|---|
| Display (`466×466` AMOLED, SPI) | `SH8601A`, `NA3311` | — |
| Touch controller (I²C) | `CST816S`, `CHS5816`, `BL6133` | — |
| Accelerometer | `SC7A20`, `DA267`, `KX022` | `SC7A20` (`SL7A20x` sub-ID `0x28`, `SYS+8=0x18`, `SYS+9=7`) |
| Optical HR / SpO₂ | `VC30F` / `VC30FX` | `VC30F-S` (`GUI+4450=15`) |
| Magnetometer | `QMC6309` | `QMC6309` (`GUI+151 = 3`, `GUI+60 = 1`, 2026-12-07) |
| GPS | `UC6228` / `CC1165W` | External UART-loaded firmware (`070E`) |
| Barometer | One driver at I²C `0x78` (`0x60007CC`, docs/02 §8); part not named in strings | Present (`GUI+2252 = 1`, 2026-12-07) |

Hardware flags observed in RAM (`SYS+8036..8038`): `DF 77 3D` `[H]`.
