# Injectable C Mods (`firmware/mods/`)

Each subdirectory is a self-contained C mod compiled with the `pi32v2` toolchain and injected into an OEM `.ufw` by `jlufw-mods`.

---

## Bundled Mods

| Mod | Description |
|---|---|
| [`mem-read/`](mem-read/) | Adds read-only BLE key `07F0` to dump external flash (16 MB), internal flash (2 MB), and RAM for backups and research |
| [`static-image/`](static-image/) | Replaces Blood Pressure (`0x152598`) with an external-flash (`0xF00000`, up to `466×466` / 512 KB) image viewer updated via `07F1`, with `07FE` capability discovery and external-flash menu icon (`0xF80000`) |
| [`hello-app/`](hello-app/) | Minimal interactive counter app template replacing Blood Pressure with custom title, icon, touch handling, and back navigation |
| [`second-timezone/`](second-timezone/) | Displays a second timezone on the watchface |
| [`my-qr/`](my-qr/) | Renders an embedded static QR code |
| [`dial-slots/`](dial-slots/) | Several of the user's dials instead of the 7 factory ones: a store of `.bin` dials (table `0xFE7000`; the factory dials' flash, and the CJK font glyphs once dropped), the dial picker and the home screen's next / previous listing them, the chosen one shown by writing only its header, with offsets moved to where it is stored, into the custom slot; a dial sent the stock way (`0701`) is stored as one more. Keeps `CFG+1336` at 7. No table: the stock behaviour. `tests/dial_slots.rs` `[E/T]`. Not in the release build yet (needs the phone side). |
| [`cards/`](cards/) | The phone reads and sets which cards beside the watch face are shown and in what order (07F5, docs/04): writes the list in the config and saves it like the watch's own editor. `tests/cards_mod.rs` `[E/T]` |
| [`menu/`](menu/) | One list of apps for the 5 main-menu styles (docs/08 §2): replaces each style's row draw, click and count, so List and Bubbles also get the 11 shortcuts (Settings, brightness…) and Honeycomb, Grid and Roller get *Tool* (the Flashlight), without the duplicated Altimeter. The phone can set the list over `07F6` (docs/04), store apps included (drawn with their own icon, opened through app-host). `MENU_LIST 0` keeps the manufacturer's tables (pixel-identical, `tests/menu_mod.rs`). Emulator only `[E/T]` |
| [`doom/`](doom/) | Replaces Stock Market (row 19) with Doom (FreeDM), so it coexists with `static-image`: receives the engine + WAD image over `07F2` into the custom-watchface slot (`0x4A4000`) and runs it in place through the CPU window `0x4000000`, opening the PC limit per call, taking its PSRAM from the firmware allocator, requesting 192 MHz while open, and driving a one-shot re-armed timer; full-screen touch controls, HUD + timing diagnostics, screen kept on. Verified on real hardware `[H]`: see [`../doom/README.md`](../doom/README.md) |
| [`app-host/`](app-host/) | Fogg app store: replaces Cycle tracking (row 20) with an **Apps** launcher; apps from [`../apps/`](../apps/) are installed, listed and removed over BLE `07F4` into the store `0xF81000..0xFE0000` and run in place, with a memory report and validator. Verified in `jlufw-emu` `[T]`: see [`../apps/README.md`](../apps/README.md) |
| [`dial-ext/`](dial-ext/) | Custom `.bin` dial extensions. Inclined numbers: a steps, pulse, calories or battery-% element with a per-digit step in its `ctx` / `cty` bytes is drawn along that line (the stock firmware lays every number out in one row). Second time zone: `ZONE_*` elements (0x30-0x34) show the time, AM/PM, day and name of the first world-clock city. Hooks `dial_draw`; does nothing in its first 90 s after boot. `tests/dial_ext.rs` `[E/T]` |
| [`xip-probe/`](xip-probe/) | Research probe: key `07F3` runs a 166-byte function from the external flash (sector `0xFE0000`), only when asked (`jlufw ble xip`); see `docs/05` §4 |

Target definitions live in [`targets/`](targets/):
- `targets/fogg.h` — C API (drawing, text, windows, timers, vibration, battery, external flash, BLE responses)
- `targets/thunder_v006.txt` — Verified symbol and hook-slot addresses for Kronos Thunder V006

---

## `mod.txt` Manifest Format

```text
name        My Custom App
target      thunder_v006
source      main.c
define      IMG_KEY 0x07F1
define      CAPS_KEY 0x07FE
menu_icon   bp_icon icon.png rgba5658 0xF80000
menu_title  bp_title EN My App
menu_title  bp_title ES Mi App
hook        io_read on_io_read
hook        io_write on_io_write
hook        menu_open on_menu_open
hook        bp_open on_open
hook        bp_close on_close
hook        bp_draw on_draw
hook        bp_btn_draw on_draw
hook        bp_btn_touch on_touch
```

### Key Directives
- `hook <slot> <c_func>`: patches a `.data` callback slot; the original function is exposed as `orig_<c_func>`.
- `menu_icon <slot> <png> <format> [ext_flash_addr]`: encodes an 80×80 PNG icon. Passing an external flash address (e.g. `0xF80000`) avoids the OEM `sub_605f48e` scaled-icon bug across all 5 menu styles.
- `menu_title <slot> <LANG> <text>`: replaces the localized app label in the main menu.

### Constraints
- Mods execute from flash: **do not declare mutable globals** (use `fw_bp_ram()` scratch RAM or external flash instead). `jlufw-mods` rejects `.data`/`.bss` sections at build time.
- Building a mod trims unused language pools to create ~19 KB of code cave space (keeping `EN` and `ES` by default).
