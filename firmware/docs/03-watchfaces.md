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

How each element type draws, checked with this firmware in `jlufw-emu` (`examples/dial_render.rs`), and how to make dials for the phone app's dial store: [`dial-store/GUIDE.md`](../../dial-store/GUIDE.md).

For the full binary layout and layer encoding specification, see [`docs/DIAL_FORMAT_GUIDE.md`](../../docs/DIAL_FORMAT_GUIDE.md) and [`docs/protocols/05-WATCHFACE-DIAL.md`](../../docs/protocols/05-WATCHFACE-DIAL.md).

## 3. Custom Slot Header Check `[L]`
`dial_bin_load_header` (`0x60551EC`) reads the first 4 bytes of `0x4A4000` into `GUI+1528`. The element table (`0x4A4004`, 20 B each, into `0x1616C0`) is loaded only when byte 3 is ≤ 2 and byte 2 (the element count) is < 25. Otherwise the count is set to 0 and the custom dial draws nothing. The Doom image (header `"DOOM"`, byte 3 = `0x4D`) relies on this check when it occupies the slot.

## 4. Built-in Dials in the UI Pack `[L/E]`
The UI pack keeps each built-in dial's images together, one dial after another (pack offsets; flash = pack + `0x594000`). Every image in these blocks is referenced by exactly one descriptor, and all of those descriptors are the dial's own (sprite tables at `app.bin` `0xB0290..0xB1650`, background tables at `0xEF344..0xEF484`). Measured with `examples/flash_use.rs`, which records the GPU jobs of each dial in `jlufw-emu`.

| Dial | Pack block | Bytes | Whole 4 KB sectors | Preview (280×280) |
|---|---|---|---|---|
| 0 | `0x460438..0x4CB308` | 437,968 | 106 | `0x489E48` |
| 1 | `0x4CB308..0x51791C` | 312,852 | 75 | `0x4F3E5C` |
| 2 | `0x51791C..0x5BDA94` | 680,312 | 165 | `0x531C40` |
| 3 | `0x5BDA94..0x65AA28` | 642,964 (133 KB of it unreferenced) | 156 | `0x5DEDB0` |
| 4 | `0x65AA28..0x672964` | 98,108 | 23 | `0x668D58` |
| 5 | `0x672964..0x6C13C8` | 322,148 | 78 | `0x672964` |
| 6 | `0x6C13C8..0x7271A8` | 417,248 | 101 | `0x7026AC` |

The always-on faces use separate images after dial 6 (`0x7271A8..`).

The current dial (`CFG+1336`) is drawn at boot. A dial's images must never be freed while a descriptor can still reach them: point those descriptors at a kept dial's images first (doc 01 §2).

## 5. One Custom Slot, Fixed Address `[L]`
- `ble_file_receive` (`0x6055242`) writes key `0701` to `0x4A4000` (`0xF0000` bytes); `dial_bin_load_header` (`0x60551EC`) reads the header and elements from there.
- The custom dial's drawing code (`0x6062F34`, 1,237 instructions) passes `0x4A4000` as an immediate about 50 times. The element offsets (`+0`, u32) are relative to that base.
- So the firmware has one custom dial. Moving the base would mean patching code that runs at boot, which doc 07 rules out.
- **But the offsets are not bounded `[E]`:** the firmware adds an element's offset to `0x4A4000` in 32 bits and reads there (doc 10 §3). A header in the slot whose offsets are moved by (address − `0x4A4000`), modulo 2³², draws a dial stored anywhere in the external flash, below the slot too (the sum wraps). `examples/dial_relocate.rs` drew all 11 dials of the store (animations, hands of both zones, inclined numbers) this way from `0x9F5000` and from `0x1AD000`: every frame identical, pixel for pixel, to the whole dial in the slot. The header (4 + 20 × elements + 4 × frames bytes, under 3 KB) is all that has to be in the slot.
- A copy that erases the header sector first and writes it last can never leave a half-written dial live. Until the header is written, byte 3 reads `0xFF`, so 0 elements load (§3).
- Measured: a real phone-made dial of the reference watch is 966,452 B, nearly the whole slot.
- **The `dial-slots` mod `[L/E/T]`:** keeps a store of dials and shows the chosen one by writing only its relocated header into the slot (one 4 KB sector erased and written instead of the whole dial, up to 240 sectors; the time on the watch is not measured; before 2026-12-14 it copied the whole dial). A dial sent the stock way is copied whole into the store once. The slot then depends on the store: if the factory dials' area or the font are written back (a restore), the header points at other data until another dial is chosen or one is sent the stock way. The dial picker is window `0x152120` (open `sub_6064B9A`, count `CFG+1332`, list widget `SYS+8460`) with a list adapter whose item draw (`sub_6064C66`, at `x0 + 87, y0 + 87`, anchor 9) and pick (`sub_6064D5E`) take the widget in `r0`, then the item. The home screen's events 26 / 27 (`sub_6062CF2`, `SYS+72` state 2 or 3) call `sub_6062C6C`, next / previous `CFG+1336` modulo the count. All four are `.data` slots, hooked by the mod; it keeps `CFG+1336` at 7 so the firmware never draws a factory dial again, and treats any other index as stored dial n (after its quiet 90 s from boot; before, it only sets 7 back). `tests/dial_slots.rs`.

## 6. Number Layout and Inclined Numbers
- **Stock `[L]`:** `dial_bin_draw` (`0x6062F34`) draws numbers through `sub_600B42C` → `sub_600B294`, which places one glyph after another with `x += glyph width` and a fixed `y`. `alnx` is a bitfield (`sub_600A6D0`): 1 left, 2 horizontal centre, 4 right, 8 top, 16 vertical centre, 32 bottom. No element type draws a single digit, so the stock firmware cannot slant or curve a number.
- **Per element, the firmware rebuilds the glyph table at `0x161018` `[L]`:** 16 B per frame: `-1`, the frame's offset in the slot (descriptor `+0` plus the sizes before it in the size table at `0x4A4004 + count × 20`, from index `+4`), width, height, and kind bits `(type >> 2 & 32) | (comp << 2 & 24)`.
- **Values `[L]`:** steps `W(CFG+1416)`, pulse `B(CFG+1429)`, calories `W(CFG+1424) / 1000`, battery % `battery_percent()` (`0x6004ACC`, passed in by `factory_dial_draw`).
- **Fogg firmware: the `dial-ext` mod `[E/T]`:** for a steps, pulse, calories or battery-% element whose descriptor bytes `+18` / `+19` (`ctx` / `cty`, unused by numbers) are not both 0, it draws the number itself, glyph `i` at `anchor − (fx, fy) + (i − k) × (ctx, cty)` (signed bytes; `k` = first, middle or last glyph by `alnx`). The dial pre-rotates the glyphs in its frames. A stock firmware ignores the bytes and draws the turned glyphs in one row. The mod keeps the dial's layer order: it draws the firmware's elements in runs between its own (one `dial_bin_draw` pass per run, the other elements hidden), so a hand listed after an inclined number covers it (`tests/dial_ext.rs` `inclined_numbers_keep_their_place_in_dial_order`; before 2026-12-14 the mod drew its elements after the whole dial, over the hands). In its first 90 s after boot the hook only hands over to the firmware (`tests/dial_ext.rs`: 12 mod instructions run in boot + 60 s).

## 7. Second Time Zone on the Custom Dial
- **Stock `[L]`:** every time element of `dial_bin_draw` reads the local clock (`RTC` = `0x157E48`: hour `+4`, minute `+5`). There is no element for another zone. Types past its switch (`(type & 0x7F) − 2 > 40`) are skipped: nothing is drawn for them.
- **World clock `[L]`:** the list set by `0407` is at `CFG+4338`, 68 B per city, at most 8 (count at `CFG+4882`): byte 0 = id, bit 7 = the watch's own clock; byte 1 = signed offset in quarter-hours; `+4` = name, UTF-16LE, 32 units. The World Clock app (`sub_6071f56`) computes a city's time as `local minutes − W(GUI+684) / 60000 + offset × 15`. `GUI+684` is the watch's UTC offset in ms, `SB(CFG+83) × 900000`, written at boot (`fw_603c000.c`) and when the phone sets the time (`fw_6054000.c`).
- **Fogg firmware: the `dial-ext` mod `[E/T]`:** after the firmware's pass it draws the dial's elements of types `0x30`–`0x34` for the first city whose bit 7 is clear: `0x30` hour (2 digits; 12 h as `BLK_HOUR`, 0 → 12), `0x31` minutes, `0x32` AM/PM (not in 24 h mode), `0x33` day against the local one (frame 0 / 1 / 2 = before / same / after), `0x34` the name with `fw_draw_text` (`0x600D77A`, system font) in the element's `w × h` box, colour RGB565 in `+18` / `+19`. The system font puts capitals 12 px below the box's top and needs a 51 px line `[E]`. With no such city, nothing. Quiet for 90 s after boot, like the inclined numbers. `tests/dial_ext.rs`: offsets of ±hours and +5:45, the day before and after, 12 / 24 h, no city, stock firmware.
- **Second zone's hands (Fogg 1.3.0) `[L/E/T]`:** types `0x35` (hour) and `0x36` (minute) are drawn like `BLK_ARMH` / `BLK_ARMM`: `dial_bin_draw` cases 1–3 call `sub_600B63C` (`fw_draw_hand`) with `(x, y, glyph table, slot, angle, cty, h − 1 − ctx)`, the angle a float in degrees from `sub_600B484` (hour `(h mod 12 × 60 + m) × 0.5`, minute `(m × 60 + s) / 10`). The mod passes the zone's time; with no city, the watch's own time (a dial whose only hands are these still tells the time). `tests/dial_ext.rs` `second_zone_hands_turn_like_the_firmware_hands`: identical pixels to the firmware's hands for the same time, Tokyo and Kathmandu (+5:45).

