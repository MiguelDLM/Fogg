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

---

## 3. UI Resource Pack & Pixel Codecs
The watch renders icons and backgrounds from the `UI\0` pack at external flash `0x594000` using four native GPU formats (`RGB565`, `RGBA5658`, `RGB565-RLE`, `RGBA5658-RLE`).

See [`docs/ui_packages/README.md`](../../docs/ui_packages/README.md) for the exact header layout, CRC-16 check, and RLE row-table bit encoding.
