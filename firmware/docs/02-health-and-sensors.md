# 02 — Health Algorithms & Sensors

Reference target: **Kronos Thunder V006** (`JL701N`).

## Summary

| Metric | Physically Measured? | Implementation |
|---|---|---|
| Heart rate | Yes (optical `VC30F-S`) | Vendor PPG algorithm + smoothing |
| SpO₂ | Yes (red + IR optical) | Vendor AC/DC ratio + motion rejection |
| **Blood pressure** | **No** | Formula derived from HR + seconds `[T]` |
| **Stress** | **No** | Linear function of mean HR `[T]` |
| Steps | Yes (accelerometer `SC7A20`) | Chip pedometer or software step counter `[T]` |
| Distance / calories | Derived | Formulas from steps, height, weight, HR `[T]` |
| Sleep | Derived from motion | 5-minute motion classifier `[T]` |
| Temperature | No sensor present | — |

---

## 1. Heart Rate
- Valid range: `51–219 bpm`. Smoothing (`0x602384E`): if another reading occurred within 3 s and differs by `> 10`, clamped to `±5` `[L]`.
- Hourly aggregates `{sum u32, count u16, max, min}`. Alarm triggers after 11 consecutive out-of-range samples (`023F`) `[L]`.

## 2. Blood Pressure — `f_HeartFunction` (`0x6023292`) `[T]`
Requires 150 calls (10 per reading). Uses only the already-computed heart rate — never reads the optical sensor:
```text
fast = slow = 75                          (at boot)
if 61 <= bpm <= 99:
  fast = (7 * fast + bpm) >> 3
  slow = (15 * slow + bpm) >> 4
a = sec/4 + 40 - sec%11 + fast            s = a + ((105 - a) >> 1)
b = sec/3 - sec%16 + slow                 d = b + ((80 - b) >> 1)
s = clamp(s, 90, 170); d = clamp(d, 60, 100); if s - d <= 30: s = d + 30
display: s - 10 + 2*j  /  d - 5 + j       j in {-1, 0, 1} from 0x60F7C84 every 100 calls
```
Because BP is synthetic, its window (`0x152598`, `app_id = 7`) is the cleanest slot to replace with custom apps (e.g. `static-image` or `hello-app`).

## 3. Stress (`0x6032D2A`) `[T]`
60-second mean HR (capped at 150) → `floor(0.8 * hr - 22)`, clamped to `10..99`. Runs automatically on minutes ending in `7` for 178 s when idle (`0x605C7D8`) `[L]`.

## 4. SpO₂ (`0x6033150`) `[L]`
Uses 250 red + 250 IR samples (10 s at 25 Hz), DC removal, 31-lag autocorrelation for pulse, AC/DC ratio lookup table, and accelerometer motion gating (`0x6035E0E`). First 6 readings are discarded.

## 5. Steps, Distance & Calories `[T]`
- 25 accelerometer samples/s (`8192/g` hardware or `256/g` software counter `0x605B3F4`).
- Formulas:
  ```text
  meters    = steps * height_cm * 48 / 10000
  kcal*1000 = steps * weight_kg * k / 100       (k = 68 for sex=1, else 59)
  ```
- During HR-tracked workouts (`0x602AD0A`), uses the Keytel equation `[L]`.

## 6. Sleep Classifier (`0x6029BF6`, `0x60297DE`) `[T]`
1. **Motion:** 1-minute buckets (`0..60`, `255` = off-wrist) across 900 minutes (`20:00–11:00`), readable raw via `02FE`.
2. **Sleep onset:** evaluated at `04:00` looking backward using 15-minute windows.
3. **Wake detection:** from `05:00` on sustained motion + steps, or `06:30`, or 5 min off-wrist.
4. **Stages (5-min blocks by max motion):** `> 10` → awake (`3`); `1–10` → light (`2`); `0` → light for first 2 consecutive blocks, then deep (`1`). No REM stage is produced.
5. **Discard conditions:** any stage > 47 consecutive blocks, off-wrist gap, or light blocks ≥ 61.

## 7. Workouts
States at `SYS+10644`: `1` active, `3` paused, `5` resumed. Sport ID at `SYS+10632`. GPS distance uses Haversine (`R = 6,378,137 m`). During workouts the watch pushes live HR via `0224` and writes 128-byte summaries to `050E` `[L]`.
