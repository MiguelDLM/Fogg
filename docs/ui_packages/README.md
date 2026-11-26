# UI Resource Packages (`UI\0`)

Technical reference for the graphical resource pack stored in external flash at `0x594000` and updated over BLE key `0705`.

---

## 1. Container Format

A UI pack is a flat binary container starting with a `0x50`-byte header followed by compressed or raw image blobs:

| Offset | Size | Field | Notes |
|---|---|---|---|
| `0x00` | 3 B | Magic | `"UI\0"` (`55 49 00`) |
| `0x03` | 16 B | Name | ASCII string (e.g. `G6_NEW_Kronos_Thunder`) |
| `0x13` | 5 B | Version | ASCII string (e.g. `0.0.1`) |
| `0x18` | 15 B | Build | ASCII timestamp (e.g. `20240330_172129`) |
| `0x38` | 4 B | Total length | `u32 LE` — **total file size including the header** |
| `0x3C` | 2 B | Header CRC-16 | CRC-16 over the pack body (checked by `jlufw uipack`) |

### Firmware Validation
After receiving a pack via `0705`, the firmware validates the header (`0x6037F98` on Kronos Thunder V006):
- Magic must be `"UI\0"`.
- `version_build` must match the expected build string stored in `config.dat` (e.g. `0.0.1_20240330_172129`). If it does not match, the firmware refuses to draw any UI image from the pack.

### Reference Pack Statistics (Kronos Thunder V006)
- Partition: `0x594000..0x1000000` (10,928,128 bytes total)
- Factory pack size: `9,858,015` bytes (`2,199` indexed images)
- Free space after pack (`0xEFABDF..0x1000000`): **1,070,113 bytes** (`0xFF`-filled)

---

## 2. Pixel Codecs

Images inside the UI pack (and standalone `IMG1` images sent via `07F1`) use four native GPU formats:

| Code | Name | Bytes/px | Description |
|---|---|---|---|
| `0x01` | `RGB565` | 2 | Uncompressed big-endian RGB565, rows padded to 4 bytes |
| `0x02` | `RGBA5658` | 3 | Uncompressed `[A, RGB565_HI, RGB565_LO]`, rows padded to 4 bytes |
| `0x11` | `RGB565-RLE` | 2 | Row-table indexed RLE over big-endian RGB565 |
| `0x12` | `RGBA5658-RLE` | 3 | Row-table indexed RLE over `[A, RGB565_HI, RGB565_LO]` |

### RLE Row Table
Compressed blobs (`0x11`, `0x12`) start with `height` 32-bit little-endian entries:
```text
entry = (row_offset & 0x1FFFFF) | ((row_byte_len & 0x7FF) << 21)
```
- `row_offset` is relative to the start of the image blob (`< 2 MiB`).
- `row_byte_len` is the encoded byte count for that scanline (`< 2048 B`).
- Inside each scanline, control byte `c`:
  - `c & 0x80 != 0`: repeat the following pixel `c & 0x7F` times (1..127).
  - `c & 0x80 == 0`: copy the following `c & 0x7F` literal pixels (1..127).

---

## 3. Inspecting and Editing Packs

Use `jlufw uipack` (from `firmware/customizer/`) on a pack dumped from your own watch:

```bash
# List metadata, image count, and verify CRC
jlufw uipack info ui_pack.bin

# Export all images to PNG
jlufw uipack dump ui_pack.bin ./out_pngs

# Replace an image by index while preserving offsets and updating CRC
jlufw uipack replace ui_pack.bin 42 custom.png -o ui_pack_mod.bin
```
