# Fogg patches (`firmware/patches/`)

These patches let anyone on stock firmware move to Fogg with only the phone app. No manufacturer binary is distributed.

The app downloads the user's own original firmware from the manufacturer's server (`VendorFirmware`, docs/protocols/06 §13). It applies a patch from here (`FoggPatch`), checks the result, and flashes it with the usual update. *Download the original* in the same app goes back.

## Published
| Patch | For (OEM SHA-256) | Languages | Mods |
|---|---|---|---|
| `thunder_v006/intl` | Kronos Thunder `0.0.6` (`a99d72f1…`) | EN ES PT FR DE IT NL PL TR RU CS ID VI EL | `mem-read`, `static-image`, `app-host` |
| `thunder_v006/es-en` | same | EN ES | same |

The firmware each patch gives is in `index.json` (`result_sha256`). The phone refuses anything else.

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
