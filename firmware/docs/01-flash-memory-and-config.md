# 01 — Flash Memory, RAM & Persistent Config (`CFG`)

Reference target: **Kronos Thunder V006** (`G6_NEW_Kronos_Thunder`, `JL701N`).
Evidence tags: **`[T]`** automated test · **`[E]`** emulator execution · **`[L]`** static binary inspection · **`[H]`** real hardware.

---

## 1. RAM & Execute-in-Place Layout

| Region | Address | Contents |
|---|---|---|
| Code & rodata | `0x06000120`… | `app.bin`, executed in place from internal flash |
| `.data` | RAM `0x148040` ← `app.bin[0x16E51C..0x17E310]` (`off = va + 0x264DC`) | Initialized globals, window/callback pointer tables |
| RAM code | `0x1710E0` ← `app.bin[0x17E310..0x189B34]` | Scheduler, message queue |
| `SYS` | `0x1518B0` | `+6` worn · `+8` accelerometer ID · `+25` wrist · `+72` display state (2 on, 4 AOD, 5 off) · `+80/+84` sleep/wake · `+1024…` reminder callbacks · `+12572…` BLE callbacks |
| `CFG` | `0x158058` (8,732 B) | Persistent watch configuration |
| `GUI` | `0x15BBF0` | `+4` battery % · `+516/+520` base/total steps · `+564` charger · `+574×4` active optical measurement · `+876` dirty `CFG` flag · `+1036` active window · `+1530` dial element count · `+4450` optical sensor model · `+7044` sensor results |
| Dial elements | `0x1616C0` | 24 × 20 B |
| Pedometer steps | `0x16597C` | `u32` |
| Night movement | `0x1633C4` | 900 B (1 byte/min, 20:00–11:00) |

---

## 2. External Flash Map (16 MiB, Unencrypted)

| Start | Size | BLE Key | Contents | Evidence |
|---|---|---|---|---|
| `0x000000` | 16 KB | `0704` | Contacts (`op 30` clears) | `[T]` |
| `0x004000` | 8 sectors | `0507` | GPS track records | `[E]` |
| `0x018000` | 16 KB | — | Persistent `CFG` backup | `[E]` |
| `0x022000`…`0x041FFF` | 4 sectors each | `05xx` | Health history ring buffers (§4) | `[E]` |
| `0x043000` | 512 KB | `0702` | AGPS ephemeris (Rx Networks `.pgl`) | `[T]` |
| `0x0C3000` | 344 KB | `070E` | GPS chip firmware (version via `0264`) | `[T]` |
| `0x119000` | 80 KB | `0708` | Brand partition (`BR`): BLE name, boot logo/animation | `[T]` |
| `0x12D000` | 3,633,152 B | `0703` | Font pack (`UFL`) | `[L]` |
| `0x4A4000` | 983,040 B | `0701` | Custom watchface slot (`.bin`) | `[T]` |
| `0x594000` | 10,928,128 B | `0705` | UI resource pack (`UI\0`). Factory pack ends at `0xEFABDF` leaving **1,070,113 B** free (`0xFF`) | `[H/L]` |

### Free External Flash Allocation (Custom Mods)
The `1.04 MiB` free tail (`0xEFABDF..0x1000000`) is unused by stock firmware and verified `0xFF` on hardware `[H]`:
- `0xF00000..0xF80000` (512 KB): `static-image` mod storage (`IMG1`, updated via `07F1`).
- `0xF80000..0xF81000` (4 KB): custom menu icon copied once in `on_menu_open()`.
- `0xF81000..0xFE0000` (380 KB): `app-host` app store (`firmware/apps/README.md`). Every write of that mod is bounds-checked to this range `[T]`.
- `0xFE0000..0xFE1000`: `xip-probe` sector; `0xFE1000..0xFE6000`: `app-host` icon; `0xFE6000..0xFE7000`: `menu` list (`07F6`, docs/04); `0xFF9000..0xFFE000`: `doom` icon.

### What boot reads from external flash, and what could be reclaimed `[L/E]`
At boot the firmware reads only **headers** of the resource partitions, plus `CFG` and the dial it shows:
- **UI pack:** `ui_pack_validate` (`0x6037F98`) checks the magic `"UI"`, printable name, version and build against `config.dat` (`ui_pack_version`). It does **not** check the CRC or any image. On failure it sets `GUI+24` bit 1 and no pack image is drawn; nothing stops. `[L]`
- **Font pack:** `sub_603E29C` (called with `0x12D000`) checks `"UFL"` and loads the section table into RAM; a bad magic leaves the font disabled (no text), nothing stops. `[L]`

Space candidates, measured on the reference dump (`examples/flash_use.rs` lists every external descriptor and the images each built-in dial draws):

| Candidate | Bytes | Where | How it can be freed safely |
|---|---|---|---|
| Built-in dials 0–6 (doc 03 §4) | 2.92 MB in total, 127–676 KB each | UI pack `0x460438..0x7271A8` (flash `0x9F4438..0xCBB1A8`) | Point the dropped dials' descriptors at a kept dial's images in `app.bin` first (so nothing, at boot or later, can draw freed bytes), then reuse whole 4 KB sectors |
| CJK ideographs `U+3000..U+9FA2` of the font | 2.85 MB of glyphs + 114 KB of table | font `0x7F63A..0x337C44` (flash `0x1AC63A..0x464C44`) | Drop the section from the font's section table; those characters then draw empty (below) |
| Pack images with no static descriptor | ~690 KB in 28 runs (largest 298 KB at pack `0x265A60`) | UI pack | **Not yet safe**: they may be reached by computed offsets; needs dynamic proof |
| GPS chip firmware, AGPS | 344 KB, 512 KB | `0x0C3000`, `0x043000` | Not candidates: GPS needs them |

### Pending plan: reclaiming flash (decided 2026-11-30, not started)
- Keep built-in dials 0, 1, 2. Free dials 3–6, one block of 360 sectors: flash `0xB52000..0xCBB000`, 1.47 MB (doc 03 §4).
- Drop the CJK font section, freeing `0x1AD000..0x464000`, 2.85 MB. Only English and Spanish are needed.
- Order, emulator first:
  1. One OTA: point dials 3–6's descriptors at dials 0–2's images, and nothing is erased.
  2. One 4 KB write of the font header, removing section 2.
  3. Only then reuse the space.
- Before any of it: keep a dump of the UI pack and the font (`jlufw ble backup`, or **Watch backup** in the app, doc 09). The manufacturer's server has the firmware but **not** these two packs for this watch (docs/protocols/06 §13), so a dump is their only copy.
- Proposed use: Doom moves to the dial block, giving the custom-dial slot back. The CJK area becomes a store of several custom dials, copied into `0x4A4000` on demand (doc 03 §5).

### Font pack (`UFL`, `0x12D000`) `[L]`
- Header 40 B: `"UFL"`, byte 3 bit 7 = type 2 (the reference pack); `+4` total length (3,623,801 B); `+13` section count (3).
- Section table at `+40`, 8 B each: first code point (u16), last code point (u16), offset of a u32-per-code-point table of absolute glyph offsets.
- Reference pack: `U+0020..U+27FF` (1,970 glyphs, 278 KB: Latin, Cyrillic, Greek, Arabic, Thai, symbols), `U+3000..U+9FA2` (10,966 glyphs, 2.85 MB: CJK), `U+A900..U+FFE5` (1,056 glyphs, 249 KB: full-width forms and others).
- Lookup `sub_601CD30`: linear search over the sections. A code point in no section gets an empty 1×1 glyph; a zero table entry draws as a space. Both are harmless.

---

## 3. Persistent `CFG` Struct (`0x158058`)

Saved to external flash `0x018000` whenever `GUI+876 = 1`. If `GLOBAL_CACHE` at `+0` or the model mark (`G6_NEW_Kronos_Thunder`) at `+7212` is missing, `0x6006514` resets `CFG` to defaults and erases all health histories `[E]`.

| Offset | Size | Field | Default | BLE Key |
|---|---|---|---|---|
| 0 | 12 | `GLOBAL_CACHE` magic | — | — |
| 64 | 7 | Date/time | 2022-01-01 | `0201` |
| 72 | 11 | Units, sex, age, height `f32 LE`, weight `f32 LE` | 0, 0, 20, 170, 60 | `0206` (`+72`: `0211`) |
| 83 | 1 | Timezone (quarter-hours) | 0 | `0202` |
| 84 | 4 | Step goal | 10,000 | `0207` |
| 88 | 6 | Sedentary reminder | `7F` 08:00–18:00, 60 m | `0209` |
| 94 | 1 | Backlight timeout (seconds) | 10 | `0208` |
| 95 | 1 | Vibration level (0–3) | 1 | `020B` |
| 96 | 16 | Do Not Disturb | off 23:00–07:00 | `020A` |
| 112 | 12×28 | Alarms (count at `+1042`) | 0 | `0210` |
| 448 | 24×8 | Hourly SpO₂ (day at `+640`) | — | — |
| 644 | 24×8 | Hourly stress (day at `+836`) | — | — |
| 840 | 24×8 | Hourly heart rate (day at `+1032`) | — | — |
| 1036 | 6 | Auto HR schedule | on 09:00–21:00, 30 m | `0216` |
| 1044 | 3×u16 | Sleep summary: deep, light, total (LE) | 0 | `0219` |
| 1051 | 1 | Anti-lost alert | 0 | `0215` |
| 1052 | 10 | Menstrual cycle | off | `021A` |
| 1062 | 1 | Hour format (**0 = 24h, 1 = 12h**) `[T]` | 1 | `020E` |
| 1063 | 1 | Language code | 5 (ES) | `020F` |
| 1070 | 1 | Screen brightness (1–5, ×20 %) | 3 | `0260` |
| 1071 | 1 | Date format (`1` = swap day/month) | 0 | `021E` |
| 1072 | 5 | Raise-to-wake schedule | on | `020C` |
| 1077 | 1 | Main menu style (`0..4`) | 0 | — |
| 1136 | 4 | AGPS file size (received timestamp at `+1180`) | 0 | `0702` |
| 1140 | 1 | Paired flag | 0 | `0301` |
| 1143 | 1 | Temperature unit (`0` °C, `1` °F) | 0 | `021D` |
| 1189 | 6 | Drink water reminder | `7F` 08:00–18:00, 120 m | `0221` |
| 1200/1202 | u16 | Sleep start / wake minute of day | `FFFF` | — |
| 1204 | u16 | Sleep goal (minutes) | 480 | `023B` |
| 1211 | 6 | Auto SpO₂ schedule | on 09:00–21:00, 60 m | `0225` |
| 1332/1336 | u32 | Watchface count (7 or 8) / active index | 7 / 0 | — |
| 1416/1420/1424 | u32 | Today's steps, meters, kcal×1000 | 0 | — |
| 1432 | u32 | Notification filter bitmask | `0x7FFFFFFE` | `0214` |
| 4338 / 4882 | — | World clock list / count | — | `0407` |
| 4886 / 5558 | — | Stock tickers / count | — | `0408` |
| 5639 | 1 | Always-on display mode (`3` = custom `.bin` dial without second hand) | 0 | `0241` |
| 5736 | 4+2 | Watch PIN / enabled | off | `0235` |
| 5936/5940 | u32 | Goals: calories, meters | 300,000 / 4,000 | `0239` / `023A` |
| 6028/6120 | 92/212 | Current weather / forecast | empty | `040C` / `040D` |
| 6332 | 4 | HR warning limits | off | `023F` |
| 6588 | 5×124 | SMS quick replies (count at `7208`) | 0 | `0409` |
| 8016 | 4 | Game time reminder | off, 60 | `0251` |
| 8728 | 1 | Earphone call toggle | 1 | `0263` |

---

## 4. Health History Ring Buffers

12 descriptors (20 B each) at `0x154688`: `{base, index_sectors, data_sectors, read_size, stride}`. Integers are big-endian; timestamps are seconds since `2000-01-01 00:00:00` `[E]`.

| Key | Base | Record Layout | Written When |
|---|---|---|---|
| `0502` Activity | `0x22000` | 16 B: `t`, `mode<<24\|steps`, `kcal×10⁴`, `meters×10⁴` | Every 15 min on change; every 60 s in workout; plus one on read |
| `0503` Heart rate | `0x2A000` | `t`, `bpm`, `0` | When hourly min/max changes |
| `0504` Blood pressure | `0x2E000` | `t`, `sys`, `dia` | End of measurement |
| `0505` Sleep | `0x26000` | 7 B (stride 8): `t`, `stage` | On wake |
| `0507` GPS | `0x04000` | `t`, `mode`, `0`, `alt i16`, `lon f32`, `lat f32` | Each valid point (≥ 6 s into workout) |
| `0509` SpO₂ | `0x36000` | `t`, `%` | Each new measurement |
| `050B` Debug log | `0x3E000` | 64 B zero-padded ASCII `MM/DD#hh:mm:ss …` `[T]` | Sleep classifier events (`exitSleep`, `willExitSleep`, etc.) |
| `050D` Stress | `0x3A000` | `t`, `value` | Each measurement |
| `050E` Workout | `0x32000` | 128 B | End of workout |
| `0506` Legacy workout | `0x32000` | 48 B | Shares `0x32000` with `050E`; always read `050E` first (see doc 04) |

Reading: `op 10` returns available records; `op 30` acknowledges and advances the read pointer; `op 11` (`READ_CONTINUE`) is a no-op `[E]`.

---

## 5. PSRAM, the External-Flash CPU Window & Internal Flash Use

### PSRAM heap `[L]`
- A separate allocator (`sub_6126640`, reached through `sub_6126794`) manages PSRAM at **`0x2000000..0x21FFFF0`** (2 MiB). The PSRAM clock is set to 128 MHz (`"psram"`, `0x7A12000`) and its controller registers are `JL_PSRAM->PSRAM_CON0..CMD` at `0xFE0300..0xFE0314`.
- Its only callers are the LCD buffers (`lcdMallocPsramBuff`, `0x6010000`): `sSlideBuff` = **1,308,528 B** (three 466-row screens, row stride `GUI+2312 = 0x6A7D0`, pointer `GUI+2308`) and `sOneScreenBuff` = **434,312 B** (466×466×2, pointer `GUI+2316`). Both are freed when the display goes to state 4 (`lcdFreePsramBuff`).
- With the screen on, about **354 KB** of the heap is left, by arithmetic (block headers not counted, not measured on hardware). The free counters live at `GUI+3140` / `GUI+3144`.
- The allocator's bookkeeping is in internal RAM, so `mem-read` can report it (`jlufw ble psram <MAC>`, screen on) `[L/T]`:

  | Offset | Meaning |
  |---|---|
  | `GUI+2220` (byte) | PSRAM present |
  | `GUI+3136` | end block (`0x21FFFF0`); `0` while the heap is down |
  | `GUI+3140` / `GUI+3144` | free now / minimum free since the heap was set up |
  | `GUI+3148` / `GUI+3152` / `GUI+3160` | allocations / live blocks / frees |

- When the screen goes off and no block is live, the PSRAM is powered off and the heap is reset (`sub_61265EA`), so the minimum only covers the current screen-on period.
- **If a block is still live** when the screen buffers are freed, `0x601140C(4)` sets the PSRAM state `0x15AC80 = 2` and turns the controller off (`0xFE0300 = 0`). Nothing ever handles state 2 again: `sub_600902A` re-initialises only from state 0. Stock firmware never gets there (the buffers are its only blocks). Any user of this heap must give its blocks back before the screen goes off `[L]`.
- Screen off is two steps: display state 4 first, then `CdGuiStateTimeout` (`0x601DD9C`) moves 4 to 5 after **500 ms**, and that frees the buffers. The step is skipped while the window's keep-awake handler (`+44`) returns non-zero. Power-off frees them directly `[L/E]`.
- Running the OEM allocator in the emulator with the two LCD requests leaves **354,264 B** free; the buffers end at `0x21A9818` `[E/T]`.
- On the reference watch, every one of the screen-on samples (`jlufw ble psram`, 2026-11-30) read free = minimum = **354,264 B**, 2 live blocks, buffers at `0x2000010` and `0x213F790`, the same as the emulator `[H]`. No third user of the heap was seen in those samples.

### External flash as CPU memory `[L]`
- `sfc1_flash_addr2cpu_addr(a) = a + 0x4000000` (`0x1720CE` region). The firmware `memcpy`s from that window (`0x6036C32`), so the whole 16 MiB external flash reads as memory at `0x4000000..0x5000000`.
- The window is cached. The NOR driver drops the cache for every erase and page write it does (`dcache_invalid` in `_norflash_write_3237` / `0x1720EA`, for both sfc0 and sfc1), so data read through the window right after `fw_ext_flash_write` is current.
- Instruction fetch through this window works on the reference watch with the CPU's PC limit widened (probe, doc 05 §4) `[H]`.

### Internal flash
- The `0xFF` area from `0x1AF000` is **not free**: `jlufw budget` reports it as the VM (user data) area. The OTA loader goes to `0x1ED020` and the OTA record to `0x1FBF00` (doc 07).
