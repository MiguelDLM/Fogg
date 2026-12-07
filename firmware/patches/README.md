# Fogg patches (`firmware/patches/`)

These patches let anyone on stock firmware move to Fogg with only the phone app. No manufacturer binary is distributed.

The app downloads the user's own original firmware from the manufacturer's server (`VendorFirmware`, docs/protocols/06 §13). It applies a patch from here (`FoggPatch`), checks the result, and flashes it with the usual update. *Download the original* in the same app goes back.

## Published
| Patch | For (OEM SHA-256) | Languages | Mods |
|---|---|---|---|
| `thunder_v006/intl` | Kronos Thunder `0.0.6` (`a99d72f1…`) | EN ES PT FR DE IT NL PL TR RU CS ID VI EL | `mem-read`, `static-image`, `app-host` |
| `thunder_v006/es-en` | same | EN ES | same |

The firmware each patch gives is in `index.json` (`result_sha256`). The phone refuses anything else.

## Versions and updates
Every Fogg firmware has a version, `MAJOR.MINOR.PATCH`, in `VERSION`, with its notes in `CHANGES.md`. `make.py` compiles it into the firmware, and the watch announces it in its `07FE` reply with the variant's code (`intl` 1, `es-en` 2; 0 = built by hand). The phone app shows it in the «Firmware Fogg» row and offers a newer one.

- **Major** changes when the app ABI changes, **minor** with new functions, **patch** with fixes.
- Do not change the watch's `0204` version (`0.0.6`): the manufacturer's server and app use it to offer their own updates.

To make one, on your PC (nothing is compiled on GitHub):
```bash
# 1. Notes first: a "## 1.1.0" section at the top of firmware/patches/CHANGES.md
firmware/patches/release.sh 1.1.0          # builds, checks in the emulator, commits
git push origin main                       # publishes it
```
`release.sh` stops if a test fails or is skipped. On the push, `firmware-pages-deploy.yml` runs `publish.py`, which compiles nothing. It signs `index.json` with the store's key, gives it the next serial and refuses a version that goes back. It publishes to `https://migueldlm.github.io/Fogg/firmware/`. The app (`FoggPatches`) checks the signature and the serial and uses the newest version of each patch: the downloaded one, or the one it carries when they are equal. It then checks the patch's SHA-256 and that the result is the exact firmware tested.

## After migrating
The first thing to do is **Device → Watch backup**: it copies the font and the UI pack to the phone and verifies them (doc 09, "From the phone"). The manufacturer does not publish either. The app offers nothing that frees flash until that backup exists.

## Guarantees `[T]`
- **No manufacturer bytes.**
  - The patch is made on the decrypted `app.bin`. OEM bytes, including text that the language trim moves, are `COPY` operations (offsets).
  - Only Fogg's own code, hooks and patched pointer tables are literal.
  - Checked: no literal run of 8 bytes or more exists in the OEM image.
- **Reproducible:** `make.py` gives the same patches byte for byte.
- **Exact:** `jlufw fpatch make` refuses a patch that does not rebuild the very `.ufw`.
  - `tests/patches.rs` (Rust) applies every published patch to the OEM file. It checks the result's SHA-256 and boots it in `jlufw-emu`: 0 patch instructions run during boot and 60 s.
  - It then checks the answers to `07F0` (mem-read, for backups), `07FE` (`FOGG`) and `07F4` (app store).
  - `FoggPatchTest` (Java) rebuilds the same SHA-256 on the phone side.

## Format (`.fpatch`, little-endian)
`"FPT1"`, u16 version 1, u16 0, OEM `.ufw` SHA-256 (32), result `.ufw` SHA-256 (32), u32 `app.bin` length, u32 operation count, variant name (32, ASCII). Then the operations:
- `01 src:u32 len:u32` copies from the OEM `app.bin`;
- `02 len:u32 bytes` is a literal.

The phone re-encrypts the `.ufw` and fixes its CRCs exactly as `jlufw::repack_app` does.

## Making them
```bash
cd firmware/customizer && cargo build --release && cd ../..
python3 firmware/patches/make.py <your OEM .ufw>   # also copies them into the phone app's assets
```
`make.py` knows the OEM files that have a verified target (`TARGETS`, by SHA-256) and ignores the rest.

## Other models
Each model and firmware version needs its own target and patch; a universal patch is not safe. See `firmware/docs/10-other-models.md`.
