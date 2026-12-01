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
- The 26-row table and the 37-row table do not list the same apps.
- Each row's position is stored in a 296-byte buffer (`GUI+1076`, 37 × 8 B, allocated on open); `sub_605F45C` and `sub_605F712` ignore rows ≥ 37.
- So the two RAM adapters can grow from 26 to **up to 37 rows** by replacing their count, draw and click pointers (`.data` hook slots, like the existing mods), with no code patched. A new row needs its own draw, its own click (which opens the mod's window with `0x6015B8A`) and a 52-byte window in RAM. The 37-row styles are already at the buffer limit: there a mod can only reuse a row. Not yet exercised in `jlufw-emu`.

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
