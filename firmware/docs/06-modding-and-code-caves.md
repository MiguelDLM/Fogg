# 06 — Modding, Code Caves & Hook Slots

Reference target: **Kronos Thunder V006** (`JL701N`).

---

## 1. How C Mod Injection Works (`jlufw-mods`)
1. `app.bin` has no unused flash slack between code and `.data`, so `jlufw-mods` reclaims space inside the **localized string pool** by keeping only the requested languages (e.g. `EN` and `ES`, freeing ~19 KB of contiguous code-cave space inside `app.bin`) `[T]`.
2. Each C mod (`firmware/mods/<name>/`) is compiled with the `pi32v2` LLVM toolchain (`clang` + `ld.lld`), linked against the verified symbol addresses in `firmware/mods/targets/thunder_v006.txt` and placed directly into the reclaimed cave.
3. Function pointer hooks patch existing `.data` slots (`app.bin` offset = RAM address + `0x264DC`), preserving the original pointer as `orig_<fn>` so mods can chain cleanly to OEM behavior.
4. `jlufw-mods` rejects unsafe mods at build time (writable globals in flash, unknown hook slots, unresolved symbols, or patching an already-modified `.ufw`) `[T]`.

---

## 2. Replaceable Stock Features

| Stock Feature | Why Replaceable | Entry Point |
|---|---|---|
| **Blood Pressure** | Synthetic formula (does not read optical sensor) `[T]` | Window `0x152598` (`app_id = 7`), slots `bp_open/close/draw/btn_draw/btn_touch`, `bp_icon`, `bp_title` |
| **Stock Market** | Needs quotes pushed from the phone (`0408`) `[L]` | Window `0x152808` (`app_id = 20`, main-menu row 19), slots `stock_open/close/event/touch_raw/gesture/awake`, `stock_icon`, `stock_title`. Its only widget is in RAM (`fw_stock_widget`, `0x15DA34`): a replacing `open` must fill it. `GUI+212` / `GUI+2768` are also written by the `0408` handler (`0x605500C`), so they are not safe mod state `[L/E]` |
| **Cycle tracking** | Needs data from the phone; shows a notice otherwise `[L]` | Window `0x152704` (`app_id = 35`, main-menu row 20), slots `cycle_open/close/event/touch_raw/gesture/awake`, `cycle_icon`, `cycle_title`. Its only widget is in RAM (`fw_cycle_widget`, `0x150968`, used by no other window). Its `+20` (`0x606EED8`) copies 5 words `GUI+5988 → GUI+6248` and is left alone. Used by `app-host` `[L/T]` |
| **Stress** | Linear function of mean HR `[T]` | Window `0x1525CC`, `0x6032D2A` |
| **Wash Hands / SOS / Temp / Schedule** | Stored in `CFG` with null callbacks `[L]` | Free BLE keys |

Avoid replacing Heart Rate or SpO₂ — both use real optical sensor hardware.

---

## 3. Custom Menu Icons & the `sub_605f48e` Scaled-Icon Bug `[L/H]`

All 5 main menu layouts share the icon descriptor table at `0x60AE220` (`app.bin+0x0AE100`) and title table at `0x60FBD40` (`app.bin+0x0FBC20`).

- **OEM bug:** `sub_605f48e` (used when scaling menu icons in List 1.1×, Honeycomb, Bubbles, and Roller views) unconditionally adds `0x594000` to `desc->off` even when `desc->loc == 0xFFFFFFFE` (embedded in `app.bin`), rendering corrupted pixels on hardware.
- **Verified fix `[E/H]`:** Pass an external-flash address to `menu_icon` in `mod.txt`:
  ```text
  menu_icon bp_icon icon.png rgba5658 0xF80000
  ```
  This sets `loc = 0xFFFFFFFF`, `off = 0xF80000 - 0x594000 = 0x9EC000`, and emits `__fogg_icon_bp_icon_data/len/ext` symbols so the mod copies the 80×80 icon once to external flash `0xF80000` in `on_menu_open()`. All 5 menu styles then render the icon cleanly via GPU DMA.

---

## 4. Large Assets in Free External Flash
For payloads larger than the ~19 KB `app.bin` cave (such as full-screen `466×466` images), store data in the unused external flash tail (`0xEFABDF..0x1000000`, 1.04 MiB `0xFF`-filled `[H]`):
- `0xF00000..0xF80000` (512 KB): used by `static-image` (`07F1`).
- `0xF80000..0xF81000` (4 KB): used for external-flash custom menu icons.
- `0x4A4000..0x558000` (720 KB, in the custom-watchface slot): the `doom` mod's image (`07F2`), engine and uncompressed WAD run and read in place through the CPU window `0x4000000` (`firmware/doom/`). The custom dial then draws nothing (doc 03 §3).
- `0xFF9000..`: the `doom` mod's menu icon.
- `0xF81000..0xFE0000` (380 KB): the `app-host` app store (`07F4`, `firmware/apps/`); `0xFE1000..`: its menu icon.

## 5. More Hook Slots of the Blood Pressure Window `[L/E]`
`bp_touch_raw` (`+36`), `bp_gesture` (`+40`) and `bp_awake` (`+44`) complete the window structure (doc 08 §4). With them, an app gets press, move and release with coordinates, can stop swipes from leaving, and can keep the screen on.

Mods have no `.data` / `.bss`. A mod can still write firmware RAM it owns while its window is open: the `doom` mod resizes Blood Pressure's button widget to the whole screen in `open` and restores it in `close`, so every short tap arrives as a click.

## 6. `fw_timer_start` Calling Convention (Fixed) `[L/E]`
Until 2026-11-29, `fogg.h` declared `fw_timer_start(slot, name, ms, repeat, cb)`. The firmware reads `ms` from `r3` and takes `repeat` and `cb` from the stack (doc 05 §3), so with that prototype no timer was ever created. No mod used it then. The prototype now has a placeholder third argument: `fw_timer_start(slot, name, 0, ms, repeat, cb)`. The emulator test `doom_app` exercises it.
