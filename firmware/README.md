# Fogg Firmware Toolkit (`JL701N` / `br28`)

Reverse-engineered toolchain, pi32v2 emulator, BLE client, desktop studio, and C mod injection kit for JieLi `JL701N` (`br28`) smartwatches.

All addresses, memory maps, and bundled mods in this directory use the **Kronos Thunder V006** (`G6_NEW_Kronos_Thunder`, `466×466` AMOLED) as the reference target.

> **Bring Your Own Firmware (BYOF):** This repository contains zero proprietary binaries, OEM firmwares, flash dumps, or decompiled vendor code. You supply your own OEM `.ufw` and dump your own watch's flash memory.

---

## Architecture

| Directory | Purpose |
|---|---|
| [`customizer/`](customizer/README.md) | Rust workspace (`jlufw`, `jlufw-cli`, `jlufw-gui`, `jlufw-emu`, `jlufw-ble`, `jlufw-mods`, `jlufw-decomp`) |
| [`mods/`](mods/README.md) | Injectable C mods (`mem-read`, `static-image`, `hello-app`, `second-timezone`, `my-qr`) + target symbols (`targets/fogg.h`, `targets/thunder_v006.txt`) |
| [`projects/`](projects/README.md) | Self-contained workspace projects (`project.txt`) for `jlufw-gui` |
| [`sdk-build/`](sdk-build/README.md) | Setup scripts for the `pi32v2` cross-compiler toolchain |
| [`tools/`](tools/) | Standalone Python `.ufw` inspection utility (`jl_ufw.py`) |
| [`docs/`](docs/) | Technical reference manuals (memory, sensors, dials, BLE, OTA, UI, modding guide) |

---

## Quick Start

### 1. Install the `pi32v2` Toolchain

```bash
./firmware/sdk-build/setup-toolchain.sh
```

### 2. Build the Rust Tools

```bash
cd firmware/customizer
cargo build --release --bin jlufw --bin jlufw-gui
```

### 3. First-Time Backup & Modding Workflow

Launch the desktop studio (`./target/release/jlufw-gui`) and follow the **Welcome** assistant, or use the CLI:

1. **Inspect your watch (read-only):**
   ```bash
   ./target/release/jlufw ble scan
   ./target/release/jlufw ble info <WATCH_MAC>
   ```
2. **Build and flash `mem-read`** (adds read-only BLE key `07F0` to dump flash):
   ```bash
   ./target/release/jlufw mod build <oem.ufw> firmware/mods/mem-read -o mem_read.ufw
   ./target/release/jlufw ble update <WATCH_MAC> mem_read.ufw --yes
   ```
3. **Create a complete backup** (2 MB internal flash + 16 MB external flash, auto-extracts `ui_pack.bin`, `fonts.bin`, `dial.bin`, `brand.bin`, `gps_fw.bin`):
   ```bash
   ./target/release/jlufw ble backup <WATCH_MAC> firmware/dumps
   ```
4. **Build and test custom mods** in the emulator (`jlufw-gui` or `cargo test --release`) before flashing.

See [`docs/09-backup-and-modding-guide.md`](docs/09-backup-and-modding-guide.md) for the full step-by-step guide.

---

## Technical Reference Index

| Document | Topics |
|---|---|
| [01 — Flash Memory & Config](docs/01-flash-memory-and-config.md) | RAM layout, 2 MB internal & 16 MB external flash maps, `CFG` struct, health ring buffers |
| [02 — Health & Sensors](docs/02-health-and-sensors.md) | Heart rate, SpO₂, BP & stress formulas, pedometer, sleep classifier, workouts |
| [03 — Watchfaces](docs/03-watchfaces.md) | `.bin` dial format, element types, factory dials, `0x4A4000` partition |
| [04 — BLE Protocol](docs/04-ble-protocol.md) | SMA framing, 85 keys, `07xx` file transfers, custom `07FE` caps & `07F1` image protocol |
| [05 — System & Hardware](docs/05-system-and-hardware.md) | 1 Hz tick, reminders, power, timers, tasks, sensor drivers (`SC7A20`, `VC30F-S`, etc.) |
| [06 — Modding & Code Caves](docs/06-modding-and-code-caves.md) | Language pool trimming, hook slots, external-flash icons, replaceable stock features |
| [07 — OTA & Updates](docs/07-ota-and-updates.md) | `.ufw` container, XOR cipher, RCSP E1 auth, 2-phase `JLOTA`, AGPS, GPS firmware, `mem-read` |
| [08 — UI & Windows](docs/08-ui-and-windows.md) | Window structs, navigation stack, callbacks, 5 main menu layouts |
| [09 — Backup & Modding Guide](docs/09-backup-and-modding-guide.md) | End-to-end user guide for backups, projects, emulation, and flashing |
