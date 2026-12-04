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
  - All but the Thunder add `AUTH_CODE = 1` (investigated 2026-12-04, see §"AUTH_CODE" below).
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

## Other routes for watches with no published firmware (2026-12-04)

Looked for ways to get at a model's memory or code that do **not** depend on that model having a `.ufw`. Three leads; one already tried and inconclusive.

### 1. `RCSP 1A` — confirmed dead, in every JL701N 2024-generation image we have `[L]`
Located the actual dispatcher (not guessed): the function that handles RCSP ops `3..48` (`r0 = op-3`, bounds-check `>45`, then a `tbh` jump table) sits at Thunder `0x604a696`. Its table entry for op `26` (`0x1A`) resolves to the exact same target as a deliberately-invalid reference op (`23`, which has no case in this switch either): a shared "unknown op" stub at `0x604a7c8` that runs a second, smaller `tbh` test against the `0xE1..0xE7` OTA range, fails it immediately (`op-225 > 6`), and falls through to the generic error exit.
- **Same check repeated on Quantum, KSIX, SmartX and Element mini** (found each one's equivalent dispatcher by the same `+-3` / `tbh` instruction shape, since the function doesn't carry over by call-graph matching — the embedded jump-table bytes get mis-decoded as junk instructions and break the body-hash match): in **all four**, op `26` and op `23` land on the identical target address, the same "unknown op" pattern as the Thunder. So `1A` is confirmed stubbed, not just on the Thunder, on **every one of the 5 JL701N 2024-generation images available**.
- Still not tried: the 2025–26 G6 group (other loader/build, per doc 10 §"Two generations") and the 2022–23 generation, where this exact table shape may not even hold.
- **Conclusion: a dead end for reading memory, confirmed by disassembly** rather than assumed from the doc 07 note, on the five models checked. Not expected to differ on an unpublished model built from the same SDK generation, but that remains an inference, not evidence — there is nothing to check without a binary.
- **Full RCSP opcode range closed, not just sampled (2026-12-04):** the Thunder's dispatcher only ever reaches two `tbh` tables, gated by two arithmetic bounds checks (`op-3 > 45` → unknown; then, for whatever falls there, `op-225 > 6` → unknown). That means every op outside `3..48` and `225..231` is **provably** unreachable by any handler — not merely unobserved. Enumerating the full `3..48` table found 22 real (non-default) handlers besides `1A`; none resembles a memory read (small device/time/settings features). The `225..231` table is the documented OTA set (`E1..E7`), all seven wired, nothing extra. There is no third table and nothing left in this protocol worth searching further.

### 2. Chip-level USB/ISP download mode — unexplored, not ruled out `[L]`
`isd_config.ini` (identical boilerplate in every `.ufw` we have) configures `DOWNLOAD_MODEL = USB` and a `JlVirtualJtagSerial` serial device — this is the manufacturer's own factory-flashing configuration, built into the **JieLi chip's mask ROM**, not into the OEM app. If true, it exists on every JL701N/G6-family unit regardless of which brand's app is on it, and regardless of whether that brand ever published a `.ufw` — because it runs *before* any app code. A function named `maskrom_init` is referenced in doc 07 (`0xF2C11C`), confirming the chip does have this low-level stage.
- **This project's own docs currently say "no wired recovery exists"** for the reference watch (doc 07 §"Brick Risk", doc 10 §"Verdict") — but that conclusion was reached while investigating *bricked-firmware* recovery, not while looking for the USB/ISP pins on the PCB. It may simply mean the pins were never located, not that they don't exist.
- **Not verified:** whether this mode is reachable without opening the case (exposed test pads, or the charging contacts doubling as programming pins — common on cheap smartwatches), and whether it offers a **read** command (JieLi's own flashing tool needs to verify what it wrote, which usually means it can read back). `AUTH_CODE` was investigated (below) and does not rule this out.

### `AUTH_CODE` (investigated 2026-12-04)

Confirmed by checking every downloaded `isd_config.ini`: `AUTH_CODE = 1` is present on **all 9 non-Thunder G6 firmwares** we have and on **none** of the 2022–23 pre-G6 models — exactly as doc 10 first noted, now with the full count. It sits in `[SYS_CFG_PARAM]`, the same section as `RESET` and `EX_FLASH`: this is a **burner/ISP-tool configuration field**, read by whatever programs the chip at manufacturing time, not something `app.bin` parses or enforces at runtime (no occurrence of the string in any `app.bin` we have; the whole `isd_config.ini` file is a sibling of `app.bin` inside the `.ufw`, not a part of it).

- Checked an independent, dedicated JieLi reverse-engineering reference (a community wiki covering this exact chip family's low-level ISP protocol) for what gates entry to the chip's USB/UART download mode. **It documents no password or challenge at the protocol level**: entry is a fixed physical "key" signal (a specific bit pattern, `0x16EF` for the USB case, sent over the data lines) that the mask-ROM bootloader recognises unconditionally; the site's cipher page describes only *obfuscation* (an XOR/CRC16 scrambler applied to responses and to loader binaries), not authentication.
- **Working inference, not proof:** the protocol itself appears open regardless of `AUTH_CODE`; the field most likely configures whether the *official JieLi burner software* additionally prompts for a password before it will act — a restriction in that one GUI tool, not in the chip. If that holds, a tool that speaks the raw ISP protocol directly (bypassing JieLi's own software) would not need whatever `AUTH_CODE` sets.
- **Still not confirmed:** this exact field's semantics are not documented anywhere found (JieLi does not publish `isd_config.ini`'s reference), and the wiki checked does not list the `JL701N`/G6 chip by name for its ISP command table — it is evidence from the same chip family's protocol layer, not a verified match for this exact chip.
- **What this means for the hardware lead (§2 above):** mildly encouraging, not settled. It raises confidence that the physical entry signal itself is not locked out, which is the first thing that would need to work; it does not confirm or rule out a password gate specific to the `JL701N`'s own ISP command set (read vs. write, in particular) once inside. Only trying it on a real, opened unit settles that.
- If real and unlocked, this bypasses the whole "no `.ufw` → no patch" wall: it is a path to the chip's own flash, independent of any brand's firmware. It needs a physical watch and a teardown, not more file analysis.

### 3. Dial render as an out-of-bounds read: confirmed in `jlufw-emu`, on the Thunder `[E]`
`0x6062F34` turned out to be a mis-identified target: it is called once per frame from the real `dial_draw` hook (`0x6063fc2`, the address `targets/thunder_v006.txt` actually names) with a single stack pointer argument, not a loop over the watchface's elements — it is a digit-formatting helper (hour/min/sec/date glyph strips), unrelated to the leak hypothesis.

The real element loop was found by searching the **whole app.bin** for the only two literal uses of `0x1616C0` (the RAM element table) and `1530` (`GUI+1530`, the element count) together — one is the copy loop in `dial_bin_load_header` (already documented), the other, at `0x6064cfe` (function `0x6064c66`, reached through its own `.data` hook slot, same mechanism as `dial_draw`'s slot), is a search routine: it walks the up to 24 loaded 20-byte entries, each masked `(entry[15] & 0x7F)`, and handles the one whose masked value matches. For that entry it reads **the raw 32-bit word at the entry's own offset `+0`** as a flash offset, plus `width`/`height` halfwords, and calls `fw_draw_image_at` (`0x600b150`), which calls a GPU-job builder (`0x600b0b8`) that computes `cpu_addr = offset + 0x4000000` (the external-flash CPU window) and queues the read.

**Built and ran this in `jlufw-emu`** (`crates/jlufw-emu/examples/dial_offset_check.rs`, booting the real Thunder `app.bin`, hooking the GPU-job builder at `0x600A_E68` the same way `examples/dials.rs` already does, and reading back each queued job's source address):
- **The masked type is `2` (`BACKGROUND`, exactly doc `05-WATCHFACE-DIAL.md` §2.1's code), not `1`** — my earlier hand-read guessed wrong; type `1` produces no job at all (consistent with `1` = `PREVIEW`, never rendered on the watch). Swept every masked type `0..44` with a fixed offset: `2` is the one that reliably queues exactly one job at the predicted address, several numeric/gauge types (`6`–`0x29` range) also hit it as expected for their own digit/gauge drawing, and a handful produce no job (consistent with codes not implemented in this firmware build).
- **With type `2`, the offset word is used completely unclamped.** Offsets `0x40` and `0x90000` (inside the documented 983,040 B slot) *and* `0xF0000`, `0x1F0000`, and `0xE4C000` (past the slot, the last one past the whole 16 MiB external-flash window) **all** produced a GPU job at exactly `0x4000000 + 0x4A4000 + offset` — the unchanged formula, with no clamp anywhere in between. Two much larger probes (`0xFFFFFF`, `0xFFFFFFF`) produced no job, so the effect does not reach arbitrarily far; what stops it there was not investigated.

**What this means:**
- A crafted dial `.bin` — valid enough to pass the two documented header checks (`byte[2]<25`, `byte[3]<=2`) — with one element's masked type byte set to `2` and its offset word set to point past the custom-dial slot makes the **stock, unpatched** Thunder firmware queue a GPU read of flash well outside the ~983 KB the phone wrote: confirmed reaching at least into where the font partition and the UI pack live (doc 01 §2), through the ordinary `0701` BLE write every phone app already uses. **No mod, no patch, no `.ufw` needed to attempt it on a model whose dial format matches.**
- The job's own format field confirmed the pixel encoding is **raw `RGB565`, uncompressed** (`kind=1`, `fmt=RGB565`, not RLE) for this probe: each 2 bytes at the target address become one pixel's colour, directly. Whatever is actually stored at an arbitrary flash address (code, structures, other partitions' headers) has no reason to decode as anything recognisable — the practical result on screen is a small block of close-to-random colour, not an image or text, and reading it back byte-accurate from a photograph of the screen is lossy (camera compression, colour space, panel response) in a way that breaks a binary patch's exact byte and CRC requirements. **Decided not to pursue this further as an extraction channel** — see the conversation this doc is drawn from for the reasoning; the leak itself stays documented and confirmed, the optical read-back does not.
- **Still does not solve the original problem** (a model with zero published firmware): this is Thunder-only. The same probe would need the equivalent slot/offsets re-derived per model (the way `tools/port/port.py` already re-derives other symbols) before it says anything about Quantum, KSIX, SmartX or anyone else — not attempted here, since `Watch::use_custom_dial` currently hardcodes the Thunder's `dial_bin_load_header` address.

### Priority if pursued
1. (1) and (3) are both closed for the Thunder now, with emulator evidence. (3) is not being developed further as an extraction method (noisy optical channel, see above); it stays as a documented firmware fact.
2. (2) is still the only lead for a watch with **zero** published firmware, and still needs the physical unit opened — a hardware step, not a software one.

## A cheaper identity check than any of the above: the watch's own self-reported flag

Before reaching for any of the three routes above to tell whether two watches could share a patch, the manufacturer's protocol already answers a narrower, much more useful question for free: **does this watch report the exact same `bleName`/`flag` as a model we already have a `.ufw` for?** Every SMA watch answers this on a plain, intended, zero-risk BLE read (the same fields the server itself keys firmware images by — doc 06 §13, doc 10 §1). If two units report the same flag, the manufacturer's own server would hand them byte-identical firmware, so they are guaranteed identical — no probing needed. If the flags differ, that alone proves nothing about the firmware either way; this project's own survey is what settles that (next paragraph).

**Has firmware incompatibility between models actually been proven, or only not yet disproven?** Two different claims, kept separate on purpose:
- **Proven, by direct comparison, for every file we've actually downloaded:** 27 `.ufw` files (14 JL701N 2022–24 + the 2024/2025–26 G6 set), and **none is byte-identical to any other, including within the same board family** (doc 10 §"Two generations", §"The G6 board family"). This is measured (CRC/disassembly), not inferred.
- **Not proven, and not provable without the file, for the other ~3,200 models the server lists** that were never downloaded (§1) — absence of evidence, not evidence of absence.
- **What "different firmware" does *not* mean:** it does not mean a mem-read patch is impossible on a sibling — the opposite is already demonstrated: `mem-read` was built and boot-tested in the emulator on **all 14** JL701N firmwares despite none sharing a byte-identical `app.bin`, by deriving each model's *own* patch (same logic, different addresses) rather than reusing one file. The real, currently-proven wall is narrower than "firmwares differ": it is **"there is no file to derive a per-model patch from at all,"** which is exactly and only the zero-published-firmware case (Trek, AuraFit Explorer, etc.) — not firmware differing between models that *do* publish one.
