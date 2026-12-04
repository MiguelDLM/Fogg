# 05 — Watch Face Compilation and Transfer Protocol

**Scope:** End-to-end process for compiling a custom watch face from assets and transferring
the resulting binary to an HK89-family smartwatch over BLE.

**Source files referenced:**
- `decompiled_apk/sources/com/szabh/smable3/watchface/WatchFaceBuilder.java`
- `decompiled_apk/sources/com/szabh/smable3/watchface/Element.java`
- `decompiled_apk/sources/com/szabh/smable3/entity/BleStreamPacket.java`
- `README_DIAL_FORMAT.md` (repo root)
- `dial-sender/app/src/main/java/com/example/dialsender/MainActivity.java`
- `dial-sender/app/src/main/java/com/example/dialsender/DialCompiler.java`

---

## 1. Architecture Overview

```
  [ Asset Images ]
        |
        v
  [ Element[]  ]  — Java objects describing each UI component
        |
        v
  [ WatchFaceBuilder.build() ]  — JNI call into libsmawatchface.so
        |
        v
  [ HK89 Binary Blob ]  — pltable + block descriptors + RLE image data
        |
        v
  [ BLE Transfer State Machine ]
        |
        v
  [ Watch Device ]
```

---

## 2. Watch Face Element Model

### 2.1 Element Type Codes

Each `Element` object describes one visual layer of the watch face.
The type field determines how the watch firmware interprets and renders it.

| Code | Constant             | Description                          |
|------|----------------------|--------------------------------------|
|  1   | PREVIEW              | Preview thumbnail shown in companion app |
|  2   | BACKGROUND           | Static watch face background         |
|  3   | NEEDLE_HOUR          | Analog hour hand needle              |
|  4   | NEEDLE_MIN           | Analog minute hand needle            |
|  5   | NEEDLE_SEC           | Analog second hand needle            |
|  6   | DIGITAL_YEAR         | Digital year display                 |
|  7   | DIGITAL_MONTH        | Digital month display                |
|  8   | DIGITAL_DAY          | Digital day display                  |
|  9   | DIGITAL_WEEKDAY      | Digital weekday display              |
| 10   | DIGITAL_HOUR         | Digital hour display                 |
| 11   | DIGITAL_MIN          | Digital minute display               |
| 12   | DIGITAL_SEC          | Digital second display               |
| 13   | DIGITAL_AMPM         | AM/PM indicator                      |
| 14   | DIGITAL_STEP         | Step counter                         |
| 15   | DIGITAL_HEART        | Heart rate display                   |
| 16   | DIGITAL_CALORIE      | Calorie display                      |
| 17   | DIGITAL_DISTANCE     | Distance display                     |
| 18   | DIGITAL_BATTERY      | Battery level                        |
| 19   | DIGITAL_WEATHER      | Weather display                      |
| 20   | DIGITAL_SLEEP        | Sleep data display                   |
| 21   | DIGITAL_BLOOD_OXYGEN | SpO2 / blood oxygen display          |
| 22   | DIGITAL_ICON         | Static icon (non-interactive)        |
| 23   | BG_DYNAMIC           | Animated / dynamic background. **Draws correctly** — needs the window actually opened and a non-zero frame-interval byte at the element's own offset `+18` (see §7 item 6; an earlier note here saying it never draws was wrong, from an incomplete test) |
| 44   | BG_IMAGE_ARRAY       | Array of background images           |

### 2.2 Element Properties

| Field        | Type       | Description                                                   |
|--------------|------------|---------------------------------------------------------------|
| `type`       | int        | Element type code (see table above)                           |
| `x`          | int        | X position on the watch display (pixels from left)            |
| `y`          | int        | Y position on the watch display (pixels from top)             |
| `width`      | int        | Element bounding width in pixels                              |
| `height`     | int        | Element bounding height in pixels                             |
| `gravity`    | int        | Alignment flags (bitfield: LEFT, CENTER, RIGHT, TOP, BOTTOM)  |
| `imageArray` | byte[][]   | Array of raw image buffers (e.g. digit glyphs 0-9 for clocks) |

### 2.3 Image Formats

| Code | Constant      | Description                         |
|------|---------------|-------------------------------------|
|  1   | PNG_ARGB_8888 | Full-color PNG with alpha channel   |
|  2   | BMP_565       | 16-bit RGB565 bitmap (no alpha)     |

`BMP_565` is the preferred on-device format due to the watch display's 16-bit color depth.
`PNG_ARGB_8888` images are typically down-converted to RGB565 by the native compiler.

---

## 3. Watch Face Compilation

### 3.1 WatchFaceBuilder API

```java
// Native method — implemented in libsmawatchface.so
byte[] build(Element[] elements, int flags);
```

The Java-side call passes the element array to the native library, which:
1. Converts each element's image data from the declared format to RGB565 (if needed).
2. Palette-compresses repeated colors where beneficial.
3. RLE-encodes each image block.
4. Assembles the HK89 binary format (header + block table + palette + image data).

The returned `byte[]` is the complete binary file ready for transmission.

### 3.2 DialCompiler (dial-sender)

`DialCompiler.java` in the `dial-sender` sample project demonstrates constructing the
`Element[]` array manually before calling `WatchFaceBuilder.build()`. The compiler maps
design-tool exports (PNG files) to element types and populates position/size metadata.

---

## 4. HK89 Binary Dial Format

### 4.1 File Layout

```
+------------------+
|   Header          |  4 bytes
+------------------+
|   Block Table     |  20 bytes x num_blocks
+------------------+
|   Palette Table   |  pltable_size bytes
+------------------+
|   Image Data      |  variable (RLE-compressed)
+------------------+
```

### 4.2 Header (4 bytes)

| Offset | Size | Type       | Field        | Description                        |
|--------|------|------------|--------------|------------------------------------|
| 0      | 2    | uint16_le  | pltable_size | Byte length of the palette table   |
| 2      | 1    | uint8      | num_blocks   | Number of image block descriptors  |
| 3      | 1    | uint8      | format_ver   | Format version identifier          |

### 4.3 Block Descriptor (20 bytes, repeated `num_blocks` times)

| Offset | Size | Type       | Field  | Description                                            |
|--------|------|------------|--------|--------------------------------------------------------|
| 0      | 2    | uint16_le  | x      | X position on watch display (pixels)                   |
| 2      | 2    | uint16_le  | y      | Y position on watch display (pixels)                   |
| 4      | 2    | uint16_le  | width  | Image width in pixels                                  |
| 6      | 2    | uint16_le  | height | Image height in pixels                                 |
| 8      | 4    | uint32_le  | offset | Byte offset into Image Data section (from section start) |
| 12     | 4    | uint32_le  | size   | Compressed size of this block's image data (bytes)     |
| 16     | 2    | uint16_le  | frames | Number of animation frames (1 for static images)       |
| 18     | 2    | uint16_le  | flags  | Block flags (encoding type, transparency, etc.)        |

### 4.4 Palette Table

- Size: `pltable_size` bytes (from header).
- Each entry: `uint32_le` — RGBA color value (4 bytes each).
- Total entries: `pltable_size / 4`.
- Used only for palette-indexed image blocks; absent if `pltable_size == 0`.

### 4.5 Image Data

- Follows immediately after the palette table.
- Each block's data starts at `block.offset` bytes from the beginning of the Image Data section.
- Pixel format: RGB565 big-endian OR palette-indexed RGBA (determined by block flags).
- Compression: run-length encoding (RLE) with escape sequences.

#### RLE Encoding Notes

- A run byte encodes the count; the following pixel value is repeated that many times.
- Escape sequences handle literal (non-repeating) pixel runs.
- Decoders must handle both RGB565 big-endian 2-byte pixels and 1-byte palette indices.

---

## 5. BLE Transfer Protocol

### 5.1 State Machine

```
        +--------+
        |  IDLE  |
        +--------+
             |
             | BLE connect
             v
       +------------+
       | HANDSHAKE  |  Discover GATT services; enable notifications on RX characteristic
       +------------+
             |
             | Services discovered
             v
         +------+
         |  BIND |  Send IDENTITY with BleKeyFlag.CREATE + random int32
         +------+
             |
             | Identity acknowledged
             v
         +-------+
         |  LOGIN |  Authenticate + time sync
         +-------+
             |
             | Auth OK
             v
      +---------------+
      | PRE_TRANSFER  |  Query device capabilities, current watch face slot
      +---------------+
             |
             | Capabilities received
             v
         +-------+
         |  SETUP |  Send watch face metadata: slot number + total binary size
         +-------+   BleKey.WATCH_FACE (0x0701) with BleKeyFlag.CREATE
             |
             | Metadata acknowledged
             v
       +-----------+
       | STREAMING |  Transfer binary in chunks; each chunk acknowledged before next
       +-----------+
             |
             | All bytes transferred
             v
         +------+
         |  DONE |  Transfer complete; watch applies new face
         +------+
```

### 5.2 GATT Structure

| Role           | Description                                          |
|----------------|------------------------------------------------------|
| TX Characteristic | App writes protocol packets to this characteristic |
| RX Characteristic | App subscribes (notifications); device sends ACKs  |

MTU negotiation: The app requests MTU = 512. The negotiated MTU determines the maximum
single BLE write payload:

```
usable_payload = negotiated_mtu - 3          (ATT overhead)
max_chunk_size = usable_payload - 9 - proto  (stream header + protocol framing)
```

Where `proto` is the overhead of the `0xAB` wrapper packet (see Section 5.4).

### 5.3 Stream Packet Format (BleStreamPacket)

Each binary chunk is wrapped in a `BleStreamPacket` before protocol framing:

| Byte(s) | Field    | Type     | Description                                    |
|---------|----------|----------|------------------------------------------------|
| 0       | mType    | uint8    | Slot or stream type identifier                 |
| 1-4     | mSize    | uint32   | Total file size (bytes)                        |
| 5-8     | mIndex   | uint32   | Current byte offset within the file            |
| 9+      | mPacket  | byte[]   | Chunk payload (up to BUFFER_MAX_SIZE = 480 B)  |

Total stream packet overhead: **9 bytes** (before payload).

### 5.4 Protocol Packet Framing (0xAB Wrapper)

The `createMessageWithHeader` method wraps every stream packet in a link-layer frame:

```
+------+---------+------+------+------+------+-----+-----+---------+-------------------+
| 0xAB | header  | lenH | lenL | crcH | crcL | cmd | key | keyFlag | stream_packet_data |
+------+---------+------+------+------+------+-----+-----+---------+-------------------+
```

| Field              | Size   | Description                                       |
|--------------------|--------|---------------------------------------------------|
| 0xAB               | 1 byte | Start-of-frame magic byte                         |
| header             | 1 byte | Frame header / sequence info                      |
| lenH, lenL         | 2 bytes| Big-endian length of payload after CRC field      |
| crcH, crcL         | 2 bytes| CRC16 of payload                                  |
| cmd                | 1 byte | Command byte                                      |
| key                | 1 byte | BLE key (e.g., 0x07 for watch face)               |
| keyFlag            | 1 byte | Key flag (e.g., CREATE, UPDATE)                   |
| stream_packet_data | variable | Serialized BleStreamPacket                      |

`BleKey.WATCH_FACE` = `0x0701`  
`BleKeyFlag.CREATE` is used for initiating a new watch face write.

### 5.5 Chunk Flow

```
App                                        Watch
 |                                            |
 |--- SETUP (slot, totalSize) -------------> |
 |<-- ACK ---------------------------------- |
 |                                            |
 |--- STREAM chunk 0 (offset=0) -----------> |
 |<-- ACK (offset confirmed) ---------------- |
 |                                            |
 |--- STREAM chunk 1 (offset=480) ---------> |
 |<-- ACK ---------------------------------- |
 |        ...                                 |
 |--- STREAM chunk N (offset=end) ---------> |
 |<-- ACK ---------------------------------- |
 |                                            |
 |   [watch applies watch face internally]    |
 |<-- DONE notification --------------------- |
```

Each acknowledgment must be received before the next chunk is sent.
The `mIndex` field in each stream packet allows the device to detect gaps or re-sends.

---

## 6. Key Constants

| Constant                  | Value  | Description                         |
|---------------------------|--------|-------------------------------------|
| `BleKey.WATCH_FACE`       | 0x0701 | BLE key for watch face operations   |
| `BleKeyFlag.CREATE`       | --     | Flag: create/write new resource     |
| `BUFFER_MAX_SIZE`         | 480    | Maximum payload per stream packet   |
| Start-of-frame magic      | 0xAB   | Protocol frame synchronization byte |
| Requested MTU             | 512    | App-requested ATT MTU               |

---

## 7. Implementation Notes

1. **Slot selection:** The PRE_TRANSFER phase queries which watch face slot is active.
   The SETUP phase specifies the target slot number along with the total binary size.

2. **Re-transfer / retry:** If the connection drops mid-transfer, the `mIndex` field allows
   resumption from the last acknowledged offset (device-dependent).

3. **Binary size limit:** Watch firmware imposes a maximum watch face binary size.
   This is queried during PRE_TRANSFER via device capability flags.

4. **Format version:** The `format_ver` byte in the HK89 header may gate firmware-side
   rendering features. Known value: `1` for standard RGB565 faces.

5. **Animation support:** Elements with `BG_DYNAMIC` (23) or multi-frame blocks
   (`frames > 1`) require the watch firmware to support animated watch faces.
   Frame data is packed sequentially in the Image Data section for the same block offset.

6. **`BG_DYNAMIC` (23 / `0x17`), checked against the real Kronos Thunder firmware (2026-12-04, `[E]`) — corrected after an initial wrong result:**
   - Both of this project's own compilers use this code for background animations: `dial-sender`'s `DialCompiler.TYPE_ANIM` and `dial-designer`'s `comp_decomp.py` `BLK_ANIM`/`BLK_ANIMPART` both write `0x17` — they agree with each other and with the table above, so there was never a mismatch between the two tools.
   - **First attempt was wrong.** A minimal type-`23` element, loaded with `use_custom_dial()` and a bare `redraw()` (no window actually opened), produced zero GPU jobs across 9 combinations — which was read as "the firmware doesn't implement this type." That conclusion did not survive a better test.
   - **Found the real mechanism and retested.** The whole app.bin has a dedicated routine (`0x6062bea`) that scans the loaded element table for masked type `== 23` specifically — the same pattern as the type-`1`/type-`2` search routines, just for this type — and, for any match, reads **the byte at the element's own offset `+18`**, turns it into an interval (`GUI+2428`, with a companion count at `GUI+2424`), and this is wired through the dial window's own `event` handler (`0x6062cf2`), reached only once the window is properly opened (the same `LOAD` call `examples/ui_map.rs` already uses, `0x0601_5D26`) — not by a bare redraw.
   - **Retested with the window actually opened and a non-zero offset-`+18` byte:** the element animated correctly — 4 distinct frame source addresses, cycling in order, at the interval implied by that byte (`b18=5` → 100 ms steps; `b18=1` → 20 ms steps, several frames per 100 ms tick). **With offset-`+18` left at `0`, exactly as in the first, wrong test: zero jobs, every time** — that byte is not decorative, it is the gate.
   - **Why this matches a real-world "background animations don't work" symptom:** offset `+18` of the 20-byte element is the same byte both compilers call `cent_x` (JSON key `ctx`) — the rotation-pivot convention used for hands/needles, which naturally defaults to `0` for anything that isn't a rotating hand, including a background. `dial-designer`'s Python compiler (`comp_decomp.py`) writes `ctx` straight from the JSON with a plain default of `0` and no minimum; `dial-sender`'s `DialCompiler.java` is more careful (`animIntervalMs` defaults to `100`, and `animIntervalByte()` clamps to `Math.max(1, …)` so it can never emit `0` for a `TYPE_ANIM` block) — and `dial-designer`'s own frontend (`App.tsx`) has matching guards for its animation-block code paths (`ctx: block.ctx && block.ctx > 0 ? block.ctx : 10`, and a second explicit `if (!block.ctx || block.ctx <= 0) block.ctx = 10`). **Both tools, as they stand in this repo, already avoid writing a `0` here for an animated block** — so this exact failure is a known, already-patched class of bug in this codebase, now confirmed (not just suspected) to be exactly what the firmware gates on.
   - **The size side is separate and still real.** A full `466×466` RGB565 frame is 434,312 bytes; the whole custom-dial slot is 983,040 bytes (doc 03 §1) and a single static dial from the official app already uses nearly all of it (966,452 B, doc 03 §5). An animated *background* specifically has very little room without heavy RLE compression and a small frame count — which is exactly why `DialCompiler.java` carries dedicated budget-fitting logic (`ANIM_LADDER`, `planAnimation`, `quantizeShared`, `binHorizontally`). Both the `0`-byte format bug and this size ceiling were real, independent causes of the same symptom ("nothing shows up"); the current code already has a fix for the first and a budget planner for the second.
