# 10 — Other Kronos Models: Can They Use Fogg?

Survey of 2026-11-30. The manufacturer's server lists the firmware of each model (docs/protocols/06 §13):
- `POST /kotlinweb/ble_firmware/list_no_verify` with `filter=Kronos` lists 40 models with their exact `flag`.
- `/ble_firmware_version/list` with `firmwareId` gives each model's versions.

18 `.ufw` files from 14 models were published; all were downloaded and analysed locally. They are not kept in the repository.

| Firmware family | Models (version) | Chip | Text shared with the Thunder | Mod API functions located automatically |
|---|---|---|---|---|
| Thunder | Kronos Thunder `G6_NEW_Kronos_Thunder` (0.0.6) | JL701N | 100 % | 36/36 (same addresses) |
| Close siblings | Kronos Quantum `AM18_KRONOS_2` (0.0.6) | JL701N | 91 % | 31/36 |
| | Kronos Element mini `A9mini_KE_mini` (0.0.5) | JL701N | 88 % | 28/36 |
| Same base, older | Kronos Ultimate `AM01S_KRONOS_ULTIMATE` (0.0.8–0.1.2), Prime `F25_KRONOS_PRIME` (0.0.5), Evolution / STF (`SmartWatch_STF*`, `F18_STF`), X4 `SmartWatch_F18_KRonos_X4` (0.0.7–0.0.8) | JL701N | 70–83 % | 16–22/36 |
| Other platform | Kronos Grand, Odyssey, Ion pink/black (`AC15K_*`) | AC707N | 7 % | 2/36 |

- **Method:**
  - *Text shared*: printable strings of 14+ characters of the Thunder's `app.bin` found in the other.
  - *Located*: functions of `targets/thunder_v006.txt` found by voting on 6-byte pieces of their code (a hint, not a verification).
- **Every `app.bin` has a different size and layout.** None is byte-identical to the Thunder, so no published patch applies to them. The phone app refuses them anyway: a patch is tied to the OEM file's SHA-256.
- **Only the Thunder has a published version** (0.0.6). The Thunder PRO (`Kronos_Thunder_PRO`) and most other models have none on the server.
- **Unknown flag:** a wrong `flag` gives `code 3004` ("Firmware information does not exist"). The phone app uses the `flag` the watch itself reports.

## Second analysis (2026-12-01): can one patch, or one recipe, cover several models? `[L]`

The 14 JL701N `app.bin` files were disassembled (base `0x6000120`) and every entry of `targets/thunder_v006.txt` was searched for in each one. The analysis scripts stayed outside the repository (they read vendor files).

### Two generations, not one family

| | 2022–23: X4, STF/Evolution, Ultimate, Prime | 2024: Thunder, Quantum, Element mini |
|---|---|---|
| `.data` copied to RAM at (start-up copy loop) | `0x108040` | `0x148040` |
| PSRAM heap (`sSlideBuff`, the allocator `fw_psram_*`) | absent | present |
| Screen (most frequent size constant) | 412×412, 368×448, 240×296 | 466×466 (Thunder, Quantum), 390×450 (Element mini) |
| RAM code block (47 KB, SDK low level) the same as the Thunder's | 59–69 % of bytes | 91 % |
| Thunder functions matched (identical body up to addresses, then similar bodies through the call graph) | 40–49 % | Quantum 64 %, Element mini 62 % |

- The 2022–23 generation uses another RAM map and has no PSRAM heap, which the app store (`app-host`) relies on for app memory. Porting to it is a separate project, not an adaptation.
- What every model shares: the JieLi SDK and the vendor's BLE stack. `fw_resp_u8` (the reply writer of the SMA protocol) is found by a byte signature in all 13 siblings. The extension mechanism is also the same everywhere: window structures of function pointers in `.data`, and the 07xx read and write slots.

### What can be found automatically (Thunder target: 78 entries)

| Kind of entry | Kronos Quantum | Element mini | 2022–23 models |
|---|---|---|---|
| Firmware API functions (draw, text, timers, flash, BLE reply, GPU) | 33 of 42, plus 1 with a single witness | 27 of 42 | 12–21 of all 78 entries |
| RAM-code functions (`fw_ticks_ms`) via the copied block | found | found | not found |
| Digit tables of the UI pack (descriptor runs of the same size) | 2 of 4 | 0 of 4 | — |
| Hook slots in `.data` (located through the code that reads them, translated from RAM to file offset) | 13 of 26; the Blood pressure, Stock and Cycle tracking windows reproduce the Thunder's exact pattern of empty and set fields | 7 of 26 (1 rejected by the check) | — |
| Icons and titles of the replaced apps | by hand | by hand | by hand |

- **Fixed byte signatures do not carry over** (instructions with call offsets and 32-bit immediates hidden). Of 11 Thunder functions, only `fw_resp_u8` is found in all models. `fw_draw_image` is found in 4 siblings and `fw_psram_alloc` in 2 (Quantum, Element mini). The others, including `fw_draw_text` and `fw_ext_flash_read` (which function matching does find in the Quantum), are found nowhere: the compiler changes registers and small constants between builds. A "universal" patch that searches for patterns and writes there would therefore miss most functions, and could write in the wrong place.
- Function matching through the call graph does carry over within a generation. It still leaves 30–50 % of the entries to a person, and every automatic result has to be confirmed (disassembly, then the emulator).

### Conclusion
- **One binary patch for several models: no.** Each model and version has its own addresses, `.data` and tables, and a patch is tied to the SHA-256 of its OEM file.
- **One source for several models: yes.**
  - The mods (C against `fogg.h`) and the store apps (against `fapp.h`) are written once.
  - What changes per model is the target file. A porting tool (the matching above) can propose most of it for the 2024 generation.
  - Each port still needs a person, the emulator tests and an owner to try it on the watch.
- **Order:**
  1. Kronos Quantum: same screen as the Thunder, so dials, images and store apps work unchanged.
  2. Element mini: the apps must read the screen size from the host.
  3. The 2022–23 generation is not a candidate without a new design for app memory.

## Port test: the Kronos Quantum (2026-12-01)

**Tool:** `firmware/tools/port/port.py` writes a draft target for another JL701N firmware from a known one.

```bash
jlufw unpack <thunder.ufw> t && jlufw unpack <quantum.ufw> q
python3 firmware/tools/port/port.py t/app/app.bin firmware/mods/targets/thunder_v006.txt q/app/app.bin -o draft.txt
```

- **How each entry is searched for:** the matching described above, plus:
  - "most similar between found neighbours" (link order is kept);
  - "the only pointer to that function" for slots;
  - the start-up copy loops, for RAM to file offsets;
  - a `strings … tables …` line: where that firmware keeps its UI texts, which the language trim needs.
- **Each line says how it was found:** `ok` (matched, or 2+ agreeing witnesses), `CHECK` (one witness or similarity) or `TODO`.
- **Speed:** about 40 s.

**Result for the Quantum** (`firmware/mods/targets/quantum_v006.txt`, a draft, not for flashing):
- 60 of the 72 `sym`/`slot` entries are proposed; the 6 icons and titles are always by hand.
- **Still `TODO`:**
  - 2 digit tables;
  - the dial and QR draw slots;
  - 3 Blood pressure slots;
  - `fw_gpu_queue`, `fw_touch_last`, `fw_irq_*`, `fw_cycle_widget`.
- **Confirmed by reading the code `[L]`:**
  - `io_read` / `io_write`: the read handler compares the key with `0x0706`, and the write one starts with `r0 + -1793`, as in the Thunder.
- **Not found by the tool:** the frame handler (`0x0603C904`). Found by hand, it has the same instructions as the Thunder's `0x060478D4`, with another stack frame and other `GUI` offsets.
- **Struct offsets change between models.** The Thunder's `GUI+596` / `GUI+5224` are `GUI+528` / `GUI+4308` in the Quantum, with `GUI` at `0x15AC30` instead of `0x15BBF0`. Offsets must be ported too, not only base addresses.

**Emulator test `[E]`** (`crates/jlufw-emu/tests/port_quantum.rs`):
- **What it does:**
  - The `mem-read` mod is built for the Quantum with the draft target. The language trim uses the detected string pool.
  - It runs on the Quantum's own firmware without start-up (`Watch::bare`: memory as the copy loops leave it, plus the chip ROM's C library).
  - A 07F0 frame is handed to the firmware's own frame handler.
- **Checks:**
  - It answers with the external flash and RAM contents.
  - It refuses out-of-range and unknown regions.
  - Key 0706 still reaches the firmware's own handler.
- **Calibration:** the same test passes on the Thunder.
- **Negative control:** with `io_read` pointed at the neighbouring slot, the read gets no data on both firmwares, so the test does catch a wrong slot.
- **Proved for the Quantum:**
  - `io_read`;
  - the chaining to the original handler;
  - `fw_rx_frame`;
  - `fw_resp_u8` / `u32` / `bytes`;
  - the string pool;
  - that the mod calls the target's `fw_ext_flash_read`.
- **Not proved:**
  - that `fw_ext_flash_read` is the real flash read (the test serves the flash at that address);
  - anything on the watch;
  - the other mods' entries.
- **The emulator cannot boot the Quantum.** Its boot and UI hooks are the Thunder's addresses, so the store and the Fogg patch for the Quantum also need those ported (about 75 addresses, which the same tool can propose).

## Port test on every model (2026-12-01)

The same `mem-read` test, on the 14 JL701N firmwares we have: Thunder, Quantum, Element mini, Prime, X4 V007/V008, STF V007, R16 STF V006, R16 STF BID V008/V011, and Ultimate V008/V009/V011/V012.

**Tools:**
- `firmware/tools/port/rx_profile.py APP.bin` finds what the emulator needs, by shape and independently of `port.py` `[L]`:
  - the copy loops;
  - where a received frame is parsed;
  - the `GUI` struct and its frame, link and reply offsets;
  - the `io_read` slot: the only function that compares the key with 1798 (0706) and is pointed to from `.data`.
- `firmware/tools/port/emu_models.py OEM.ufw...` writes, per model, into `firmware/siblings/port/<name>/` (gitignored): the `.ufw`, `port.py`'s draft and the profile. It takes about 1 min for all of them.
- `crates/jlufw-emu/tests/port_models.rs` runs the test on every folder found. It is skipped when there are none.

**The frame is parsed in two ways:**
- **2024 firmwares** (Thunder, Quantum, Element mini): in a function `(frame, len)`.
- **2022–23 firmwares:** the same instructions, inlined in the receive loop. The test enters just after the call that fetched the frame, with `GUI` in its register and the length in its stack slot, and stops at the reply.
- The profile finds exactly one place per firmware, and gives the Thunder's and the Quantum's hand-found values exactly.

**Results:**

| | Result |
|---|---|
| `mem-read` answers 07F0, refuses bad requests, and 0706 still reaches the firmware | 14 of 14 `[E]` |
| Negative control: the read hooked on the write slot gets no data | 14 of 14 `[E]` |
| `port.py` and the profile disagree on `io_read` or `fw_rx_frame` | 0 times |
| `port.py` from the Thunder to itself: wrong entries | 0 (5 not found: `app_qr_draw`, `fw_gpu_queue` and 3 by-hand entries) |
| Second path (Quantum→Element, Prime→STF V006) against the direct one | 85 entries answered by both, 85 equal |

**What `port.py` misses:**
- `io_read` on 7 of the 2022–23 firmwares (X4 V007/V008, STF V007, all 4 Ultimate). It proposes nothing rather than a wrong slot.
- `fw_rx_frame` on 5 of them (X4 V007/V008, STF V007, Ultimate V008/V009).
- On those, the test takes the missing entry from the profile and its log says so.
- `fw_ext_flash_read` on 9 of the 11 2022–23 firmwares (all but the X4s, where it is only `CHECK`). The test serves a stub there, so it tests only that the mod calls it.

**Conclusion:**
- Where `port.py` answers, it has been right in every check we have; where it is not sure, it leaves a `TODO`.
- The mem-read port works on every JL701N model in the emulator once the gaps are filled.
- **Not proven:** the flash read on the older models, the other mods, and anything on those watches.
- **The 4 AC15K firmwares from 2026** (Grand, Odyssey, ION) have no copy loops like these and no such frame handler. Both tools refuse them: another chip family.

## What porting a sibling takes
1. A target file (`targets/<model>.txt`): the 36 functions (start from the automatic location), the hook slots in `.data`, the window structures, and the RAM offsets the mods use (`GUI`, `SYS`, `CFG`, PSRAM counters).
2. The emulator tests on that firmware: `boot_safety`, `app_host`, `patches`.
3. A `TARGETS` entry in `firmware/patches/make.py`.

The closest candidates are the Kronos Quantum and the Element mini. The AC707N models are a different chip family and are not candidates.

**Apps of the store are portable** once a model has a target: they only use the host's interface, not firmware addresses.

## The G6 board family (2026-12-04) `[L]`

The Thunder's `flag` starts with `G6_`: the manufacturer's code for the board. The server lists 46 G6 models (other brands' rebrands: KSIX, AURAFIT, SmartX, FOXBOX, IT-070…). Only 8 have a published firmware (10 files); all were downloaded and compared locally, not kept in the repository.

- **No firmware published:** AURAFIT Explorer (`G6_AURAFIT_EXPLORER`, `_NEW`), `G6_NEW_AURA_V3` and most others. The same holds on the regional servers (`api-c`, `api-usa`, `api-eg`), which share one database, for the UI and font packs too. The AuraFit app (`com.sma_aurafit` 2.1.3.9) uses no other server and bundles no firmware.

### Two generations

| | 2024: Thunder (0.0.6), KSIX Explorer (0.0.2), SmartX G1 (0.0.2) | 2025–26: G6_NEW_3_V6 (5.1.0), V7 (7.1.3/7.1.4), FOXBOX ZEON (0.0.5/0.0.7), IT-070 (0.0.4), Ultimate OB06 (0.0.4) |
|---|---|---|
| `uboot.boot`, `user_api.bin`, chip key `0xB165`, `.data` `0x148040` | same in all | same in all |
| `ota.bin` / `v_ota.bin` (loader) | the Thunder's | another one, shared by the group |
| `cfg_tool.bin` | the Thunder's | differs in 14 bytes |
| `app.bin` | 1.61–1.81 MB, none equal | 1.76–1.83 MB, none equal |
| Thunder functions found by `port.py` | 66–68 % (74–75/81 target entries) | 60–62 % (53–67/81) |

### Where they differ
- **`isd_config` (boot and pins):**
  - External flash and SPI wiring are the same in all ten (`EX_FLASH = PC03_1A_PC08`).
  - The **long-press reset pin** is `PB08` on the Thunder and `PB01` on all nine others.
  - The debug UART is `PC06` on the Thunder and the 2025–26 group, `PB09` on KSIX and SmartX.
  - All but the Thunder add `AUTH_CODE = 1` (meaning unknown).
  - SmartX also fixes `DEBUG_ADR`/`BTIF_ADR` and reserves a `UPAY` area at `0x1F9000`.
- **Drivers in `app.bin`:**
  - All link several display and touch drivers and probe the chip (`SH8601`, `ST7789`, `GC9…`, `JD9…`, `CST816`).
  - Only the 2025–26 group has the `NV3002C` panel, the `STK8336` accelerometer and the `VC9213A` / `VC30FS` heart-rate sensor strings.
  - The SC7A20 accelerometer init messages are in the Thunder and KSIX only.
- **UI pack:**
  - Each firmware expects its own pack layout.
  - Mapped against the Thunder's pack (`jlufw uipack map`), the 2025–26 firmwares find 1 440–1 600 of their images at other offsets and miss 400–660.
  - SmartX misses 466. KSIX's image table was not found by the tool.
  - Another firmware on a Thunder pack would draw wrong images; the pack is in the watch's flash and is not published.

### Verdict
- **Not interchangeable.** Flashing one G6 firmware on another G6 watch risks three things:
  - a reset pin wired to something else;
  - a panel or sensor without a driver;
  - a UI that draws garbage.

  No wired recovery exists if it does not boot to Bluetooth.
- **The Fogg patch applies to the Thunder 0.0.6 file only.** Each published G6 firmware would need its own target and patch. `port.py` drafts 53–75 of the 81 entries; the rest, and an emulator test, are by hand.
- **The 2024 group (KSIX, SmartX) is the closest** to the Thunder: same loader and `cfg_tool`, 66–68 % of functions.

## A universal mem-read patch across the G6 family? (2026-12-04) `[E]`

Goal: one **recipe** (not one byte-identical patch) that adds the `mem-read` BLE key (`07F0`, read-only) to any G6 firmware so its flash can be dumped — the prerequisite for porting Fogg and for backing up a watch whose UI pack and font the manufacturer never publishes.

A single byte-identical patch is impossible: no 4 KB window of `app.bin` is identical across the ten G6 firmwares (fully recompiled and relocated per model). `user_api.bin` and `uboot.boot` are byte-identical in all ten, but they are separate blobs, not `app.bin` code, so they give no fixed call target inside the app.

### What is already universal
`mem-read` needs seven symbols and one hook. Running `port.py` (call-graph matching) on all ten:
- **All six functions resolve on all ten**: `fw_ext_flash_read`, `fw_nor_read`, `fw_resp_u8`/`u32`/`bytes`, and `fw_rx_frame` (the last with 4/4 witnesses everywhere).
- **The only gap is the hook slot** (`io_read`/`io_write`): found on 6/10, missed on the 2025–26 generation (both `G6_NEW_3_V7`, `Ultimate_OB06`) and shaky on KSIX. `dial_draw` fails the same way on the same firmwares.

The slot is a pair of adjacent function pointers in a `.data` service descriptor (Thunder `io_read`=`0x17afa8`, `io_write`=`0x17afac`), the same kind of descriptor as `dial_draw` and each screen's `{open,close,event,draw,…}`. Because every G6 speaks the identical SMA/RCSP protocol and accepts the identical dial format, the descriptor **layout** is shared even though addresses are not. `port.py` missed it only because it looks for the slot by a 52-byte code-window pattern around the code that *reads* the slot, and that window drifted in the newer generation.

### The robust method: handler-first, then invert to the slot `[E]`
pi32v2 encodes address loads as split instruction immediates, so a handler address is not a raw literal in code — but the same address stored as a `.data` **pointer** is a real 32-bit word. Therefore:
1. Find the `io_read` handler **function** by disassembly/xref — it is the function that reads `fw_rx_frame` and calls `fw_resp_*`, all already resolved on all ten. (Semantically fixed by the shared protocol.)
2. Search the `.data` init image for a 32-bit word equal to that handler address. It occurs **exactly once**; that word is the `io_read` slot, the next word is `io_write`. The slot's file offset maps straight to its RAM address.

Verified offline on the images: Thunder's `io_read`/`io_write` handlers each appear exactly once as `.data` words at the known slots; on KSIX the handler `0x6055428` appears once at file `0x1944ac` (= RAM `0x001944ac`), immediately followed by `0x605556c` — i.e. the method recovers the slot `port.py`'s window heuristic only guessed.

**Implemented (2026-12-04) `[E]`.** `port.py` gained `by_fingerprint()`: when the handler's body is too changed to match directly or through neighbours, it is identified by the B addresses of the callees already matched and of the RAM objects it loads (e.g. `fw_rx_frame`, resolved first), keeping the single B function whose own callees and loads cover that set (≥3 anchors, silent on ambiguity so a wrong handler never aims the hook). The existing pointer-scan then turns that handler into the slot, and the adjacent `io_write` follows from the window-neighbour rule. Result on all nine siblings (+ Quantum as a regression check): `io_read` and `io_write` now resolve on every one, as adjacent `.data` pairs (`read` at X, `write` at X+4) each holding a distinct code handler, where before the three 2025–26 firmwares resolved neither. KSIX matches the raw-image ground truth exactly (`0x1944ac`/`0x1944b0` → `0x6055428`/`0x605556c`). `dial_draw` is still unresolved on the 2025–26 group, but it is a render hook unrelated to the dump. Every drafted slot is still a hint to confirm by booting the built `mem-read` in `jlufw-emu` before any flash.

### The dial format as the anchor (why the above is sound)
All G6 accept the same dial/UI transfer over the same BLE keys, so the receive/dispatch path is shared code with a shared descriptor layout. That is what makes the handler semantically identifiable and the descriptor shape stable. Note: the dial **render** path cannot exfiltrate flash (rendering sends nothing back over BLE), so a data-only "malicious dial" is not a route to a dump; the dial format's value here is purely as the structural anchor for locating the read handler.

### Safety `[L/H]`
- `mem-read` is **read-only**: no erase/write, so a wrong address cannot corrupt flash. Worst case is a crash → watchdog reboot (recoverable).
- Keep the logic in the **read** handler (`on_io_read`). Reading external flash from a `07xx` **write** handler hangs the watch on the flash-driver spinlock (see Pitfalls); the existing mod already does this correctly.
- The hook fires only on a BLE command, after Bluetooth is up — never at boot — so a bad resolve cannot brick before recovery is possible.
- Every generated patch stays bound to the OEM and result SHA-256 and is boot-tested in `jlufw-emu` (`tests/patches.rs`) before it may be flashed; a mis-resolved patch is refused on-device.

### Bottom line
"Universal" = one tool that auto-generates a **per-model**, emulator-validated `mem-read` patch, not one patch for all. With the functions already resolved everywhere, closing the single slot gap (handler-first inversion) is the whole remaining task. The 2024 group (KSIX, SmartX) is closest to the Thunder and is the first target; the 2025–26 group needs the inversion step to resolve its slot.
