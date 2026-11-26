# 03 — Watchfaces (`.bin` Dials)

Reference target: **Kronos Thunder V006** (`466×466` AMOLED).

---

## 1. Storage & Limits
- External flash partition: `0x4A4000..0x594000` (**983,040 bytes**), written via BLE key `0701` `[T]`.
- Factory dials: 7 built-in watchfaces (`0..6`); installing a `.bin` dial activates index `7` (`CFG+1332 = 8`, `CFG+1336 = 7`) `[T]`.
- Always-on display (`CFG+5639 = 3`) reuses the custom `.bin` dial without rendering the second hand `[E]`.

## 2. File Structure & Rendering
- Active dial elements are loaded into RAM at `0x1616C0` (up to **24 elements × 20 B**; count at `GUI+1530`).
- Supports 41 element types (background, digital time digits, analog hands, date/weekday, battery, steps, HR, calories, distance, weather icon/temp, goal gauges, animations) `[E/T]`.
- Verified firmware behaviors matched by `comp_decomp.py`, `dial-sender`, and `dial-designer` `[T]`:
  - Weekday sprite strips start on **Sunday** (`0 = Sunday`).
  - Animation frame period is in **20 ms** units.
  - Weather icons use 12 frames covering weather codes `0..20`.
  - Temperature strips include `−` and `°` glyphs.

For the full binary layout and layer encoding specification, see [`docs/DIAL_FORMAT_GUIDE.md`](../../docs/DIAL_FORMAT_GUIDE.md) and [`docs/protocols/05-WATCHFACE-DIAL.md`](../../docs/protocols/05-WATCHFACE-DIAL.md).
