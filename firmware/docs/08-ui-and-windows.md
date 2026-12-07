# 08 — UI Architecture, Windows & Menus

Reference target: **Kronos Thunder V006** (`466×466` AMOLED).

---

## 1. Window System `[E/T]`
- Windows are 52-byte structs in `.data` containing lifecycle and input callbacks (`open`, `close`, `draw`, `touch`, `event`, flags).
- Active window pointer lives at `GUI+1036` (`0x15BFF0 + 1036`).
- 133 named windows have been mapped via `jlufw-emu --example ui_map`.
- Useful window addresses on Kronos Thunder V006:
  - Main menu: `0x151F4C`
  - Blood Pressure (customizable app slot, `app_id = 7`): `0x152598`
  - Stress: `0x1525CC`

---

## 2. Main Menu Layouts (`0x151F4C`) `[L/E/H]`
All 5 selectable menu styles (`CFG+1077 = 0..4`: List, Honeycomb, Bubbles, Grid/Icon, Roller) live inside window `0x151F4C` and share:
- **Icon descriptor table:** `0x60AE220` (`app.bin+0x0AE100`)
- **Localized title table:** `0x60FBD40` (`app.bin+0x0FBC20`)
- **Click dispatcher:** `0x605F78C(app_id)`

Replacing `bp_icon` and `bp_title` via `jlufw-mods` updates the entry consistently across all 5 menu styles. Remember to place custom icons in external flash (e.g. `0xF80000`) to avoid the `sub_605f48e` scaled-icon offset bug (see doc 06 §3).

### Row adapters and the row count `[L]`
The main menu's open (`0x606012A`, misnamed `gps_wait_screen` in `decomp/`) builds one list per style, each from an adapter of callbacks:

| Adapter | Where | Rows | Row → `app_id` table | Callbacks |
|---|---|---|---|---|
| `SYS+8092` (`0x15384C`) | **RAM** | `0x605F9DA` returns 26 | `0x60F1E78` | `+0` draw `0x605F5EC` (List, icon 1.1×), `+12` click `0x605F9BC`, `+16` count, `+24` draw `0x605F9DE` |
| `SYS+576` (`0x151AF0`) | **RAM** | `0x605FD24` returns 26 | `0x60F1E78` | `+0` `0x605FC08`, `+4` `0x605FC56`, `+8/+12` `0x605FD04`, `+20` count |
| `SYS+224` (`0x151990`) | RAM | 37, an immediate in the open code | `0x60F4574` | draw `0x605FB04`, click `0x605FB36` |
| `0x60ED914`, `0x60ED920` | flash | `0x605FDB2` / `0x605FE44` return 37 | `0x60F4574` | in flash |

- Titles come from `0x60FBD40[row]`, icons from `0x60AE220 + app_id*16`, clicks go to `0x605F78C(app_id)` (`app_id` 0–42).
- The 26-row table and the 37-row table do not list the same apps (2026-12-07):
  - **Which style uses which** `[E]`: List (0) and Bubbles (2) use the 26-row table; Honeycomb (1), Grid (3) and Roller (4) use the 37-row table.
  - **The difference is by design, not a bug** `[L/E]`. The 26-row styles open a *Tool* row (`app_id` 36, a submenu: Flashlight, Calculator, Calendar, World Clock) and show a title per row (`0x60FBD40[row]`, so titles follow the 26-row order, not the `app_id`). The 37-row styles draw icons only, have no *Tool* row, and put 11 shortcuts on the main menu instead: dialer (2), notifications (10), World Clock (18), always-on screen (21), Settings (22), Calculator (23), menu style (24), Calendar (26), do not disturb (31), brightness (32), language (34).
  - **Vendor slip in the 37-row table** `[L]`: Altimeter (`app_id` 41) is listed twice (rows 25 and 34), and Flashlight is not reachable there (it has no `app_id`; only the *Tool* submenu opens it).
  - **What `app_id` opens** `[E]` (`0x605F78C(id)` in `jlufw-emu`): 0 Sports, 1 Record, 3 Contact, 4 Heart rate, 5 Stress, 6 Sleep, 7 Blood pressure, 8 SpO2, 9 Breathing, 11 Alarm, 12 Music, 13 Weather, 14/15 Camera / Find my phone (same window), 16 Stopwatch, 17 Timer, 19 AI voice (opens the phone's configured voice assistant, e.g. Gemini, when "talk" is pressed `[H]`, user report 2026-12-07), 20 Stock, 25 Activity, 33 Calls, 35 Cycle tracking, 36 Tool, 37 Game health record, 40 Compass, 41 Altimeter, 42 Barometer; plus the 11 above.
  - **Each style's row functions are small** `[L]` (`decomp/fw_605c000.c`): the draw takes the row and reads `app_id = table[row]` from flash; the icon is `0x60AE220 + app_id*16` (`sub_605F48E` / `0x600B150`); the 26-row styles add the title; the click calls `0x605F78C(table[row])`. The counts are `0x605F9DA` / `0x605FD24` (26) and `0x605FDB2` / `0x605FE44` (37).
- Each row's position is stored in a 296-byte buffer (`GUI+1076`, 37 × 8 B, allocated on open); `sub_605F45C` and `sub_605F712` ignore rows ≥ 37.
- So the two RAM adapters can grow from 26 to **up to 37 rows** by replacing their count, draw and click pointers (`.data` hook slots, like the existing mods), with no code patched. A new row needs its own draw, its own click (which opens the mod's window with `0x6015B8A`) and a 52-byte window in RAM. The 37-row styles are already at the buffer limit: there a mod can only reuse a row.
- **Done in the `menu` mod (2026-12-07) `[E/T]`:** all five adapters' draw, click and count pointers are hook slots (`targets/thunder_v006.txt`: the two RAM adapters in `.data`, Grid and Roller in flash at `0x60ED914` / `0x60ED920`). Honeycomb's count is a byte of its object, set after `menu_open` (`0x602034A(GUI+15012) + 9`). The mod's row functions reproduce the firmware's with the app as an argument. `tests/menu_mod.rs`: with the manufacturer's tables they draw the 5 styles pixel for pixel like the firmware (17 frames each, scrolled through) and real taps open the same apps. With the unified list (37 rows: the List's 26, then the 11 shortcuts, no duplicate), every row of every style opens its app.
- **Store apps as rows (2026-12-07) `[E/T/H]`:** with `MENU_LIST 1` the list can come from the phone (`07F6`, docs/04, external flash `0xFE6000`) and mix firmware apps with apps installed from the Fogg store. Bolsa (`app_id` 20) left the built-in list too (34 rows). `tests/menu_store.rs` checks the 5 styles.

---

## 3. UI Resource Pack & Pixel Codecs
The watch renders icons and backgrounds from the `UI\0` pack at external flash `0x594000` using four native GPU formats (`RGB565`, `RGBA5658`, `RGB565-RLE`, `RGBA5658-RLE`).

See [`docs/ui_packages/README.md`](../../docs/ui_packages/README.md) for the exact header layout, CRC-16 check, and RLE row-table bit encoding.

---

## 4. Window & Widget Structures `[L/E]`

**Window (52 B, in `.data`):**

| Offset | Field | Evidence |
|---|---|---|
| `+0` | widget array (32 B each) | `0x60380FA` |
| `+4` | widget count (u8) | `0x60380FA` |
| `+5` | non-zero: no swipe navigation at all | `0x60383D6` |
| `+6` | bit 2: no clicks (short taps) | `0x6038000` |
| `+8` / `+12` | scroll offsets x / y | `0x60380FA`, `0x60180FE` |
| `+24` | `open()` → screen timeout seconds, 0 = default (`CFG+94`) | mods |
| `+28` | `close()` | `0x6015D26` |
| `+32` | `event(key, ev)`: keys 21 back, 22 home, 26 / 27 scroll | `0x6015D26`, `0x607084C` |
| `+36` | **raw touch** `(window, kind, x, y)`: 1 press, 2 move, 3 release (when not a click) | `0x60380FA` |
| `+40` | **swipe** `(dir 5..8, &target, &mode)`: non-zero = navigate (Blood Pressure and Stock answer dir 7 with the previous window, mode 2) | `0x60383D6` |
| `+44` | **keep the screen on**: non-zero stops `CdGuiStateTimeout` (`0x601DD9C`) from dimming or turning off | `0x601DD66` |

**Widget (32 B):**

| Offset | Field |
|---|---|
| `+0..+6` | rectangle x0, y0, x1, y1 (s16) |
| `+16` | flags: bit 0 disabled |
| `+20` | `draw(widget)` |
| `+24` | `click(ev, widget)`: 2 = tap, 1 = long press |
| `+28` | `touch(widget, kind, x, y)`, which captures the touch when it returns non-zero |

Blood Pressure's widgets are static in `.data` (`0x153A3C` background, `0x153A5C` button at (0,384)-(465,465)). Stock (`0x152808`) builds its list widget at run time (`GUI+7748`, in `.bss`, 32 B) in `open`. The `doom` mod reuses the window by filling that widget itself in `open` (full screen, its own draw and click) `[T]`.

Main-menu rows and `app_id` differ: titles are indexed by row (`0x0FBC20`), icons by `app_id` (`0x0AE100`). Blood Pressure is row 3 / `app_id` 7; Stock Market is row 19 / `app_id` 20 `[L/E]`.

## 5. Touch Dispatch `[L/E]`
The UI task gets `[1, kind, x | y << 16]` (`app_core_task`, `0x6038842`). Press stores the point in `GUI+346/348` and the time in `GUI+1088`. Every event leaves the last point in `GUI+350/352`.

On release:
- **Under 800 ms with almost no movement** (window `+6` bit 2 clear): a **click** to the widget under the finger (`sub_60381C0(2, …)`). The window's raw handler gets **no release**.
- **Otherwise:** swipe detection (`GUI+1100`, then window `+40`), then raw release (3) to the window.

A press held ≥ 1000 ms within 14 px gives a long press (`sub_60381C0(1, …)`).

## 6. Drawing: GPU Jobs with a Pixel Callback `[L/E]`
`gpu_enqueue(SYS+12956, job)` (`0x600AE68`) copies a 184-byte job:
- `+160` type (1);
- `+164` `int cb(arg)`;
- `+168` data (allocated with `0x600BBC4` and freed by the firmware with the queue);
- `+69` / `+70` = 1;
- `+96..+108` clip x, y, w, h.

This is how the QR code is drawn (`0x60180A4`, callback `0x60227EA`). Callers first clip with `0x600A76C`.

The callback's `arg`:
- `+0` the strip's pixels, `+4` / `+8` its screen x / y, `+12` / `+16` its width / height;
- `+36` the layer, whose `+72` is the job's clip and `+140` its data.

Rows are `(w + 1) & ~1` pixels apart.

Pixels are RGB565 with the bytes swapped when `GUI+976` is 1. UI set-up stores 1 there (`0x603C…`). The firmware's converter `0x60225B0` returns 0 for every colour when it is 0.

## Cards to the right of the watch face (2026-12-07)
- **The 9 possible cards `[L]`:** parallel tables in flash, 9 entries each: card id `0x60F4200` (words), window `0x60F4224`, title `0x60F4244`, icon `0x60AFC10 + i*16`. In order: id 1 Activity `0x152600`, 4 Sleep `0x1527D4`, 0 Heart rate `0x152738`, 3 SpO2 `0x152564`, 5 Weather `0x15283C`, 2 Stress `0x1525CC`, 6 Music `0x15276C`, 8 Calls `0x152460`, 9 Breathing `0x152634`. `0x607A374(id)` gives the window (0 if the id is not in the table). That table is why the "+" list is short: no other window can be a card without changing it.
- **The user's list `[L/E]`:** it is part of the persistent config, `CFG+5792` (`0x1596F8`), saved to flash with the rest when `GUI+876 = 1` (docs/01); no BLE key reads or writes it. The on-watch editor (`0x607A6D2`) only moves one card across the shown / hidden boundary of its working copy (`GUI+6388`, count `GUI+66`) and "save" (`0x607A74C`) copies it back and sets `GUI+876`. `0x1596F8` = how many are shown, `0x1596F9` = 9, `0x1596FA` = valid, `0x1596FB…` = the 9 ids in order (shown first, the rest after). The pager's object is `GUI+1480` (`0x60F1558` in flash: `{5 shown, 9, table, 0x607A374}`). Default: 5 shown (Activity, Sleep, Heart rate, SpO2, Weather), then the "+" page `0x1534A0` ("Personalizar"), which opens the editor `0x152E88` ("Editar tarjetas"; working copy at `GUI+6388`).
- **Cycle tracking adds a 10th page `[L/E/H]`:** with `CFG+1052 != 0` (cycle tracking on, set from the phone) the page after the cards is the cycle window `0x152704` (`SYS+3668`, `0x607A3CA` / `0x607A474`), then "+". `app-host` owns that window, so the page shows the app launcher ("Apps"). On the reference watch (2026-12-07): `CFG+1052 = 0x80`, card list = factory (5 shown), card and "+" windows unchanged; only BP (`static-image`) and cycle (`app-host`) differ from OEM.
- **Reset on that page `[H]`, not reproduced `[E]`:** the watch shows the OEM cycle page for a moment, then the launcher, and restarts 2-3 s later. In `jlufw-emu` (Fogg build, `CFG+1052 = 0x80`, empty store) the page draws the launcher and stays 20 s without a fault. Difference not yet checked: the watch has apps installed (icons read from external flash). The `0706` crash dump would name the faulting code.
- **Emulated `[E]`:** OEM and Fogg (mem-read, static-image, app-host) builds swipe through 1, 5, 8 and all 9 cards to "+" without a fault or reset.
