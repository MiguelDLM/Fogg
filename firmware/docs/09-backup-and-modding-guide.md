# 09 — End-to-End Backup & Modding Guide

Step-by-step workflow for backing up a **Kronos Thunder V006** (`JL701N`) watch and building, testing, and flashing custom C mods safely.

---

## Prerequisites

1. **Rust toolchain** (stable) and **Linux/macOS/Windows** host with Bluetooth LE.
2. **`pi32v2` cross-compiler toolchain:**
   ```bash
   ./firmware/sdk-build/setup-toolchain.sh
   ```
3. **Your watch's OEM `.ufw` firmware file** (not distributed in this repository).
4. **Watch battery ≥ 20 %** (recommended ≥ 50 %). Close the phone companion app while using desktop BLE tools (the watch allows only one BLE connection at a time).

Build the desktop CLI and GUI:
```bash
cd firmware/customizer
cargo build --release --bin jlufw --bin jlufw-gui
```

---

## Step 1 — Verify BLE Connection (Read-Only)

```bash
./target/release/jlufw ble scan
./target/release/jlufw ble info <WATCH_MAC>
```

Confirm that the output shows your model (`G6_NEW_Kronos_Thunder`), firmware version (`0.0.6`), battery %, and `RCSP: autenticado`.

---

## Step 2 — Flash `mem-read` & Create a Complete Backup

1. Compile `mem-read` onto your OEM `.ufw`:
   ```bash
   ./target/release/jlufw mod build <path/to/oem.ufw> ../mods/mem-read -o mem_read.ufw
   ```
2. Flash `mem_read.ufw` (or do it from `jlufw-gui` → **Reloj**):
   ```bash
   ./target/release/jlufw ble update <WATCH_MAC> mem_read.ufw --yes
   ```
3. Dump both flash chips (resumable every 64 KB with auto-reconnect):
   ```bash
   ./target/release/jlufw ble backup <WATCH_MAC> ../dumps
   ```
   This saves:
   - `internal_flash_2mb.bin` (2 MB internal flash)
   - `external_flash_16mb.bin` (16 MB external flash)
   - Auto-extracted `ui_pack.bin` (CRC-verified), `fonts.bin`, `dial.bin`, `brand.bin`, `gps_fw.bin`

Keep a read-only copy of `firmware/dumps/` and your OEM `.ufw` as your recovery backup.

---

## Step 3 — Create a Base Project in `jlufw-gui`

1. Launch `./target/release/jlufw-gui`.
2. From the **Welcome** screen (or **File → New project from backup**), select your OEM `.ufw` and your `firmware/dumps/` folder.
3. The studio copies the assets into a new project folder under `firmware/projects/` and automatically boots the interactive **466×466 watch simulator** with your real UI pack and fonts.

---

## Step 4 — Build & Test a Custom Mod (Example: `static-image`)

The bundled [`firmware/mods/static-image`](../mods/static-image/) mod replaces the synthetic Blood Pressure app with an external-flash image viewer (`0xF00000`, up to `466×466`, 512 KB) that advertises `CAP_EXT_IMAGE` over `07FE` and receives `IMG1` uploads over `07F1`.

1. **Test in the emulator first:**
   ```bash
   cd firmware/customizer
   cargo test --release -p jlufw-emu --test ext_image
   ```
2. **Build the `.ufw`:**
   ```bash
   ./target/release/jlufw mod build <path/to/oem.ufw> ../mods/static-image -o custom_image.ufw
   ```
3. **Flash to the watch:**
   ```bash
   ./target/release/jlufw ble update <WATCH_MAC> custom_image.ufw --yes
   ```
4. **Verify capability announcement:**
   ```bash
   ./target/release/jlufw ble info <WATCH_MAC>
   # Should display: mods Fogg: ext-image (07F1) (0x00000002)
   ```
5. **Upload an image:**
   - **From Android (Fogg):** connect to the watch; the **Watch image** row appears automatically under *Screen & watch faces* with an interactive crop/zoom/rotate editor (`466×466` full-screen or `300×300` square).
   - **From CLI:**
     ```bash
     ./target/release/jlufw ble send <WATCH_MAC> image path/to/photo.png
     ```

---

## Restoring Stock Firmware

To return to stock firmware at any time, flash your original OEM `.ufw`:
```bash
./target/release/jlufw ble update <WATCH_MAC> <path/to/oem.ufw> --yes
```
