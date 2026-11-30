# Doom on the Kronos Thunder (`firmware/doom/`)

Status: **verified on the reference watch (`Kronos Thunder V006`) `[H]`** — Stock Market slot (row 19), no boot-time changes, installed over BLE (`07F2`) and playable with full-screen touch controls and back-key exit. Also tested end to end in `jlufw-emu` `[T]`.

The engine is [fm1doom](https://github.com/zvenson/fm1doom) (doomgeneric / Chocolate Doom trimmed for a
JieLi AC791N, GPL-2.0-or-later), built with the same `pi32v2` toolchain as the C mods. The data is one FreeDM
arena (Freedoom project, BSD-3-Clause). No id Software data is used. Neither is committed: `fetch.sh` downloads
them into `vendor/` (pinned commit, SHA-256-checked zip).

```bash
./fetch.sh                 # vendor/fm1doom, vendor/freedm-0.13.0
python3 build.py           # build/doom.img (sent over 07F2), doom.elf, doom.syms, layout.txt
cd ../customizer
cargo test --release --test doom -- --nocapture       # stage A: the engine alone, frames in $TMPDIR/doom-emu
cargo test --release --test doom_app -- --nocapture   # stage B: the mod in the OEM firmware, $TMPDIR/doom-app
```

## Pieces

| Piece | What |
|---|---|
| `watch_glue.c`, `doom_jmp.S` | doomgeneric's platform: virtual game clock (one tic per call so slow frames slow down instead of starving input), picture as a GPU pixel callback, full-screen touch controls, `step_ms` / `cycle_ms` timing, `I_Error` returns to the caller |
| `doom_api.h` | the contract (v5): the image starts with `doom_api_t`, ends with `"DOOMEND2"`; the mod passes `doom_host_t` |
| `build.py` | mini-WAD (fm1doom's `mkwad.py`), engine link at fixed addresses, `doom.img` |
| `../mods/doom/` | the mod: BLE `07F2` receiver, Stock Market's window (open / close / keys / raw touch / swipe / keep-awake, and its RAM widget filled with the mod's draw and click), PSRAM block from the firmware allocator, 192 MHz CPU clock request (`id 5`) while running, PC limit opened per call, the picture's pixel callback, one-shot re-armed timer (`fw_timer_restart`, ≥5 ms gap between steps), HUD and diagnostic `step_ms` / `cycle_ms` with the firmware's digits |

## Layout (default build)

| What | Where | Size |
|---|---|---|
| engine (code, rodata, `.data` image) | external flash `0x4A4000`, run in place at CPU `0x44A4000` | 244 KB |
| WAD, **uncompressed**, read in place | external flash `0x4E0000` | 467 KB |
| `doom.img` (+ padding, trailer) | `0x4A4000..0x558000`, the custom-watchface slot | 720 KB |
| `.data` 18 KB, `.bss` 191 KB, heap 8 KB, zone 103 KB | PSRAM `0x21A9828..0x21F9828`, a block of the firmware's allocator | 320 KB |
| menu icon | external flash `0xFF9000` | — |

Why uncompressed: with fm1doom's per-lump deflate, the zone keeps purging and re-inflating textures and
sprites. At 147 KB of zone that cost ~6 M instructions a tic (~250 M a second). Read in place, nothing is
inflated: `init` drops from 90.9 M to 4.6 M instructions, the worst tic from 3.4–6.3 M to 0.9 M, and the zone
can shrink to 81 KB (69 KB fails). The cost is flash: the image no longer fits the free tail, so it takes the
custom-watchface slot. The firmware then loads 0 dial elements from that slot (header check, `0x60551EC` [L]).
Sending a dial over `0701` overwrites Doom.

## Controls
Touch works across the entire `466×466` round screen — including the black borders around the `384×240` viewport — so you can play from the rim without covering the picture:
- **Hold or drag (anywhere on screen):** turn left (`x < 155`) or right (`x ≥ 311`); walk forward in the middle upper half (`y < 233`, including the top black strip) or back in the middle lower half (`y ≥ 233`, including the bottom black strip). A press becomes movement after 150 ms, and dragging changes direction.
- **Tap:**
  - middle band (`113 ≤ y < 353`, picture + side black edges): fire;
  - bottom black strip (`y ≥ 353`): use (doors, switches; also respawn after dying);
  - top black strip (`y < 113`): next weapon (fist, pistol, shotgun).
- **Back key:** leave. Swipes do nothing while playing.

## HUD & Diagnostics
- **Top strip:** `step_ms` (left) and `cycle_ms` (right) in `12×24` digits above the weapon ammo (`18×28`).
- **Bottom strip:** health (left) and armour (right) in `18×28` digits.

## Measured in the emulator `[E]`
- The image goes over BLE `07F2` in 725 blocks. A wrong size is refused, and an incomplete transfer is never taken as complete (the trailer sector is erased first).
- `init` takes 4.6 M instructions.
- 3 s of play give 105 tics (35/s) and 114 frames at ~52 M instructions a second. Most of it is rendering; the pixel callback costs 0.56 M per frame.
- Stack used: 2.3 KB.
- The screen stays on past the backlight timeout, and the timer stops on close.

## Hardware notes `[H]`
Design rule: nothing changes at boot (doc 07, brick risk). Everything below happens only while Doom is open.

1. **Executing from external flash (`0x4000000`) `[H]`.**
   - The full 244 KB engine executes in place on the reference watch (`Kronos Thunder V006`). The mod opens range 0 of the current core only for each call into the engine (`xip()`), and the firmware's drawing task never runs engine code: the mod draws from `doom_frame_t` itself `[T]`.
   - Still open: if the UI task moved to the other core in the middle of a call, that core's limit would fault (reset, not a brick).
2. **PSRAM `[T/H]`.**
   - The block is taken from the firmware's allocator on open and given back on close (`fw_psram_alloc` / `fw_psram_free`). It lands at `0x21A9828`, after the screen buffers, which is where the engine is linked. If it lands anywhere else, the mod frees it and refuses ("Sin memoria para Doom").
   - The game ends when the screen is no longer on (the firmware frees its buffers 500 ms after screen off), so no block is live then (doc 01 §5). A tap starts it again.
3. **Input responsiveness & clock `[H]`.**
   - Virtual game time advances one tic per call (no multi-tic catch-up loops), the timer is one-shot and re-armed after each step with at least a 5 ms gap (`fw_timer_restart`), and the mod requests 192 MHz (`fw_clock_add(5)`) only while Doom is running (`fw_clock_remove(5)` on close, stop, or screen off).
4. **Slot.** Doom takes Stock Market (row 19), so `static-image` keeps Blood Pressure; both are built and tested together `[T/H]`.
