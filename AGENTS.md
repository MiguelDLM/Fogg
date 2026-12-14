# Engineering & Agent Guide (`AGENTS.md`)

Reference for human contributors and AI coding agents working in this repository.

---

## 1. Repository Layout

| Path | Role |
|---|---|
| `dial-sender/` | Android companion app (Java, Gradle, JUnit/Robolectric tests) |
| `dial-designer/` | Desktop watchface designer (Tauri + React + TypeScript) |
| `firmware/customizer/` | Rust workspace: `jlufw`, `jlufw-cli`, `jlufw-gui`, `jlufw-emu`, `jlufw-ble`, `jlufw-mods`, `jlufw-decomp` |
| `firmware/apps/` | Fogg apps installed over BLE (`07F4`) through the `app-host` mod: SDK (`sdk/fapp.h`, `sdk/build.py`) and example apps |
| `firmware/mods/` | Injectable C mods (`mem-read`, `static-image`, `hello-app`, `second-timezone`, `my-qr`) and target headers (`targets/fogg.h`, `targets/thunder_v006.txt`; `targets/quantum_v006.txt` is a draft from `firmware/tools/port/port.py`, not for flashing) |
| `dial-store/` | Dial store: dial sources (`dials/<id>/`), `tools/` (`dialkit`, `render.py`, `store.py`) and **`GUIDE.md`, the guide for making dials**. Published signed to GitHub Pages `/dials` by `dial-store-pages-deploy.yml`. |
| `firmware/projects/` | Project templates (`ejemplo-contador/`). User-created projects and dumps are gitignored. |
| `firmware/sdk-build/` | Scripts to fetch and set up the `pi32v2` toolchain |
| `firmware/docs/` | Verified firmware internals (reference target: Kronos Thunder V006, `JL701N`) |
| `docs/protocols/` | Reverse-engineered BLE protocol specs |
| `docs/ui_packages/` | `UI\0` pack container and pixel codec specification |

---

## 2. Verification Commands

Run both test suites after modifying Android or Rust/firmware code:

```bash
# Rust workspace (unit tests + pi32v2 emulator tests)
cd firmware/customizer && cargo test --release

# Android companion app (unit tests + debug APK)
cd dial-sender && ./gradlew testDebugUnitTest assembleDebug
```

Dials (`dial-store/`): `python3 dial-store/dials/<id>/build.py` checks the firmware's limits and prints the size per element; `python3 dial-store/tools/render.py dial-store/dials/<id> -o out.png [state…]` draws it with the real firmware; `python3 dial-store/tools/store.py /tmp/out` builds the whole index.

Note on Rust tests: tests requiring an OEM `.ufw`, the `pi32v2` toolchain, or a dumped UI pack print `SKIPPED` when those local files are absent. When working in an environment that has them, verify none are unexpectedly skipped.

---

## 3. Engineering Standards

### Context & File Reading Discipline
- Never read entire large files (`>300` lines) in one call; always use `grep` first and `read` with explicit `offset` and `limit` ranges (`<=200` lines).
- Do not issue more than 2 parallel `read` calls per turn.

### Evidence Discipline
Do not guess hardware or firmware behavior. Every technical claim in docs or code comments should be backed by one of:
- **`[L]`** — read directly in disassembled/decompiled binary
- **`[E]`** — executed in the `jlufw-emu` pi32v2 emulator
- **`[T]`** — verified by an automated unit or emulator test
- **`[H]`** — verified on real watch hardware

### Hardware Safety
Never flash firmware (`jlufw ble update`, `repair`) or send irreversible BLE commands to a connected watch without explicit user confirmation:
- `024C` — overwrites BLE MAC address, unpairs, and reboots
- `0609 85` — factory reset and power off
- `0222 00` — powers off the watch
- `0706` read — reads and **erases** the watch crash dump

Read-only queries (`jlufw ble scan`, `jlufw ble info`) are non-destructive.

### BYOF & Public Repository Hygiene
This is a public repository. **Never commit:**
- Vendor `.ufw` or `.bin` firmware/dial/pack binaries (`*.ufw`, `*.bin`)
- Device flash dumps (`firmware/dumps/`)
- Decompiled vendor C output (`firmware/decomp/`) or extracted OTA loaders (`firmware/ota-loaders/`)
- Rendered vendor UI captures (`firmware/ui-map/`) or downloaded third-party packs (`docs/ui_packages/downloads/`)
- Personal data (real BLE MAC addresses, GPS coordinates, personal photos/QR images, or `dial_sender_prefs.xml`)

---

## 4. Known Technical Pitfalls

Keep these verified firmware quirks in mind to avoid regressions:
- **RCSP E1 auth parameters:** the firmware calls `function_E1(address, random, key, out)` with fixed key `06775f87918dd423005df1d8cf0c142b` and address `112233332211`.
- **RCSP sequence number (`sn`) persistence `[H]`:** the watch remembers the last RCSP `sn` across BLE disconnects; opening two consecutive sessions starting at `sn = 1` causes the second command to be ignored (`jlufw-ble` randomizes the initial `sn`).
- **Linux dual-mode BLE `[H]`:** BlueZ `Device1.Connect()` connects BR/EDR on dual-mode watches sharing one MAC. `jlufw-ble/src/l2cap.rs` uses a direct `AF_BLUETOOTH` L2CAP ATT socket (CID 4) on Linux.
- **Scaled menu icon bug (`sub_605f48e`) `[L/H]`:** `sub_605f48e` unconditionally adds `0x594000` to the icon descriptor offset even when `loc == 0xFFFFFFFE` (embedded in `app.bin`), producing corrupted pixels in scaled menu styles (List 1.1×, Honeycomb, Bubbles, Roller). Workaround: store custom icons in free external flash (`0xF80000`, `loc = 0xFFFFFFFF`, `off = 0x9EC000`) and copy once in `menu_open`.
- **Custom capabilities (`07FE op 10`) `[E/T/H]`:** stock firmware replies empty (`0` bytes). Custom Fogg firmware replies 17 bytes: `"FOGG"` | `ver (u8)` | `caps_mask (u32 BE)` | `max_w (u16 BE)` | `max_h (u16 BE)` | `max_bytes (u32 BE)`. Format `ver = 2` (Fogg 1.0.0 on) appends the Fogg version `major`, `minor`, `patch` and the variant code (`u8` each; `0.0.0` / variant `0` = built by hand); `tests/patches.rs` checks it equals `firmware/patches/VERSION`. Android UI hides custom features unless the connected watch advertises the corresponding capability bit (e.g. `CAP_EXT_IMAGE = 0x00000002`).
- **Model check before OTA `[L]`:** sibling models (e.g. Kronos 2 `AM18_KRONOS_2`) share the same `JL701N` chip and XOR key (`0xB165`). Always validate the model mark (e.g. `G6_NEW_Kronos_Thunder`) inside `app.bin`.
- **No `07xx` preamble `[T]`:** `07xx` file transfers start directly with offset `0`. Never replay captured settings frames before sending a dial.
- **`fw_timer_start` takes `ms` in `r3` `[L/E]`:** the firmware ignores `r2` and reads `repeat` and the callback from the stack. Call `fw_timer_start(slot, name, 0, ms, repeat, cb)`; the old 5-argument prototype never created a timer.
- **pi32v2 `rep` latches its count `[L/E]`:** `rep N rX { … }` takes the iteration count when the loop starts. newlib's `memmove` uses `rX` as data inside the body, so `jlufw-emu` must not steer the loop from the live register.
- **`[rN+] = {…}` does not move `rN`:** only `[rN++]` writes back. Hand-written pi32v2 assembly must use explicit offsets after a multi-register store or load.
- **`jlufw-emu` boot skips the UI set-up that sets `GUI+976 = 1` `[L]`:** set it in tests that use the firmware's colour converter `0x60225B0`, or every colour comes out black.
- **The CPU limits where it can execute `[L]`:** per-core PC ranges cover internal flash, RAM code and ROM only. Code anywhere else (external flash window) faults unless a range is widened; set `Cpu::pc_limits` in emulator tests of such code.
- **Mods erase through `dev_ioctl` `[L/E]`:** `fw_ext_flash_erase` (`0x60046C2`) erases with `dev_ioctl(dev, 200 = IOCTL_ERASE_SECTOR / 201 = _BLOCK, addr)`, not through `0x60048FC`. `jlufw-emu` emulates both since 2026-11-30; before that, mod erases were silently skipped in tests.
- **07FE does not announce `mem-read` `[H]`:** the `static-image` mod answers with the fixed mask `CAP_EXT_IMAGE` even when `mem-read` is built in. The app confirms mem-read with one 8-byte 07F0 read on Fogg firmwares (`BleManager.probeMemRead`). Do not gate features on the 07FE bit alone.
- **No external-flash reads in a mod's 07xx write handler `[H]`:** reading the flash (`fw_ext_flash_read`) from `on_io_write` hung the watch until its watchdog restarted it. The cause is a spinlock in the flash driver's RAM code, with the flash open or not. Reads from `on_io_read` and from the UI task work. Write handlers do only open → erase → write → close, like `static-image`; `app-host` checks the place at `ALLOC` instead. The emulator does not model this: `app_host.rs` and `patches.rs` fail any mod read during a file block.
- **`0706` crash dump format `[H]`:** it returns about 65 KB starting with `GOLD`. At `0x90` there are 6 words: the 2nd to 4th are the PC (in RAM code), the caller and other return registers. A copy of 64 B of code around each one follows, which identifies them in `app.bin`. Further in comes a register save (`0xAB0`) with the handler's arguments. Reading it erases it.
- **Struct offsets differ between models `[L]`:** porting is not only base addresses. The Thunder's `GUI+596` / `GUI+5224` are `GUI+528` / `GUI+4308` in the Kronos Quantum (doc 10). A target line copied from another model without checking is wrong.
- **Image descriptor kinds `[L/E]`:** `fw_image_t.kind_size` low byte uses bit 5 for alpha and bits 3–4 for RLE: `0x01` RGB565, `0x11` RGB565-RLE, `0x21` RGBA5658, `0x31` RGBA5658-RLE (`draw_image_at` `0x600B150`). The UI pack container's `0x02` / `0x12` are different codes; passed to the firmware, `0x12` draws as RGB565-RLE and the image comes out wrong.
- **`<>` rotates right `[L/T]`:** the vendor clang writes `(x >> 24) | (x << 8)` as `r0 = r0 <> 24`. `jlufw-emu` and `jlufw-decomp` took it as a left rotation until 2026-12-03; the OEM firmware never uses it (no `ROL` in the decompiled output), so only our compiled mods and apps ran wrong in the emulator (`app-host`'s `in_transfer()`). Regression check in `jlufw-emu/src/ir.rs`.
- **`app-host` keeps a transfer in `fw_bp_ram[0]` `[E/T]`:** an install or an app's data (`07F4`) overwrites the launcher's state word for its duration. Bit 23 (`W_OPEN`) records that the launcher is on screen and `transfer_end()` gives its state back; opening or closing the window only flips that bit. Before 2026-12-03 the end wrote 0: the open launcher lost its state and opening or closing it cut the transfer.
- **The GPU reads RLE rows in sequence, not through the row table `[H]`:** an app image whose row table pointed repeated rows at one shared stream (pixel art ×3, 43 streams for 129 rows) drew as the whole sprite squashed into 43 rows on the watch (2026-12-03). Every row needs its own stream, in order, as in all 2 199 RLE images of the vendor pack. `jlufw-emu` does not show this: its renderer decodes GPU jobs in Rust (`render.rs`, `uipack::decode`) and follows the table.
- **Every `fill_rect` / image is a `malloc` `[L]`:** each call queues one GPU job allocated by `imb_malloc` (`0x60091D8`, 184 B), and a failed allocation calls `cpu_reset`. Mods and apps must keep the calls per frame bounded (draw shapes as images, not row by row). The heap headroom on the watch is not measured.
- **`comp_decomp.py` under NumPy 2 `[E]`:** `rgb888_to_rgb565` shifted numpy `uint8` scalars, which NumPy 2 keeps as `uint8` (NEP 50): red and green were lost and every compiled dial came out blue. Fixed on 2026-12-13 in all three copies (repository root, `dial-designer/public/`, `dial-sender/app/src/main/python/` already cast to `int`). Check: decompiling and recompiling an OEM dial must give identical bytes.
- **Numbers on a dial are one row `[L]`:** the stock firmware cannot slant or curve a number (`sub_600B294`: `x += width`, fixed `y`). The Fogg `dial-ext` mod draws a steps / pulse / calories / battery-% element along the step in its `ctx` / `cty` bytes (firmware doc 03 §6, `tests/dial_ext.rs`); it is idle for 90 s after boot, so `dial_render` with `mods=` runs 92 s before drawing. It draws in dial order (firmware passes between its own elements), so hands listed after an inclined number stay on top; until 2026-12-14 it drew inclined numbers over everything.
- **Second time zone on a dial `[L/E/T]`:** no stock element shows another zone; types `0x30`–`0x34` (`BLK_ZONE*`) are skipped by the stock firmware and drawn by `dial-ext` with the first world-clock city (`CFG+4338`, offset in quarter-hours; the watch's own offset is `GUI+684` in ms). The city name uses the system font: one size, capitals 12 px below the box top, 51 px line. `tests/dial_ext.rs` needs the font in `docs/ui_packages/downloads/` for the name check. Types `0x35` / `0x36` are the zone's hour / minute hands, drawn with the firmware's `fw_draw_hand` (`0x600B63C`); without a city they show the local time.
- **Custom dial elements `[E]`:** `BLK_YEAR` draws 4 digits; a 12-frame `BLK_MONTH` is the month name (frame 0 = January); `BLK_AMPM` is not drawn in 24 h mode; `0x26` draws "NN%"; `BLK_ANIM` needs a non-zero frame time (`ctx`, 20 ms units). Full table: `dial-store/GUIDE.md` §3.
- **GUI glyphs (`jlufw-gui`):** `egui`'s default font lacks Unicode symbols `>= U+2600`; use plain ASCII in GUI labels.
