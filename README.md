# Fogg — Smartwatch Toolkit

![Android](https://img.shields.io/badge/Android-API%2024%2B-3DDC84?style=flat-square&logo=android&logoColor=white)
![Platform](https://img.shields.io/badge/platform-JieLi%20JL701N%20%2F%20HK89-0D1117?style=flat-square)
![License](https://img.shields.io/badge/license-MIT-blue?style=flat-square)
![Devices](https://img.shields.io/badge/devices-1013%2B%20supported-FF9800?style=flat-square)
![Languages](https://img.shields.io/badge/languages-EN%20%7C%20ES-7E57C2?style=flat-square)
[![Downloads](https://img.shields.io/github/downloads/MiguelDLM/Fogg/total?label=Downloads)](https://github.com/MiguelDLM/Fogg/releases)

An open-source companion app, watchface designer, and firmware research/modding toolkit for smartwatches based on the **JieLi (`JL701N` / `br28`) / SMA / HK89** platform (sold under OEM brands such as Kronos, CoFit, SMA, X-View, and others).

---

## Repository Structure

| Component | Description | Tech |
|---|---|---|
| [`dial-sender/`](dial-sender/) | Android companion app — BLE sync, health tracking, dial transfer, RCSP OTA, UI/font/GPS packs, and custom firmware image editor (`07FE`/`07F1`) | Android (Java), Chaquopy |
| [`dial-designer/`](dial-designer/) | Cross-platform desktop watchface editor — visual canvas for `.bin` dials | Tauri + React + TypeScript |
| [`firmware/`](firmware/) | Firmware toolkit — `.ufw` packer/unpacker, pi32v2 emulator, BLE CLI/GUI, C mod compiler, and technical documentation (reference target: **Kronos Thunder V006**) | Rust, C (`pi32v2`), Python |
| [`docs/protocols/`](docs/protocols/) | Reverse-engineered BLE protocol documentation (SMA + RCSP) | Markdown |
| [`docs/ui_packages/`](docs/ui_packages/) | `UI\0` graphical pack container and RLE pixel codec reference | Markdown |
| [`comp_decomp.py`](comp_decomp.py) | Watchface `.bin` compiler / decompiler shared by the app and designer | Python |
| [`AGENTS.md`](AGENTS.md) | Engineering conventions, build/test commands, and hardware safety rules for contributors and AI agents | Markdown |

---

## Android Companion App — `dial-sender`

### Features

- **BLE Connection** — auto-reconnect with back-off, multi-device picker, Nordic UART (`6E400001` and `...9f` variants), and RCSP (`AE00`)
- **Dial Transfer** — sends custom `.bin` watchfaces over `0701` with progress tracking
- **Firmware & Resource Packs** — validates and flashes `.ufw` firmware via 2-phase RCSP OTA (plus interrupted-update `JLOTA` repair), AGPS (`0702`), GPS firmware (`070E`), fonts (`0703`), and UI packs (`0705`)
- **Custom Firmware Integration (`07FE` / `07F1`)** — queries `07FE` on connect; when a custom Fogg firmware announces `CAP_EXT_IMAGE`, unlocks an interactive **Watch Image** editor (pan, pinch-to-zoom, rotate, full-screen `466×466` circular or `300×300` square crop, black/white background) and sends `RGB565-RLE` (`IMG1`) directly over BLE
- **Health Sync & Charts** — steps, calories, distance, heart rate, blood pressure, SpO₂, sleep stages + night movement (`02FE`), stress, HRV, GPS routes, workouts (`050E`)
- **Notifications & Quick Replies** — app filter (`0214`), call control (`0603`), SMS quick replies (`0409`/`0607`), weather sync, world clock, stock quotes, watch debug log (`050B`)
- **Data Export / Import** — ZIP with per-metric CSV files; BLE log, SQLite, CSV, or ZIP import
- **Multilanguage** — English and Spanish, switchable at runtime

### Requirements & Build

- Android 7.0+ (API 24+), Bluetooth LE

```bash
cd dial-sender
./gradlew testDebugUnitTest assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

Over **1,013 device models** use the JieLi/SMA chipset — see [`devices_supported.csv`](devices_supported.csv).

---

## Desktop Watchface Designer — `dial-designer`

A Tauri + React desktop app for composing watchface layers and compiling them to `.bin`.

```bash
cd dial-designer
npm install
npm run tauri dev      # development
npm run tauri build    # production bundle
```

---

## Firmware Customizer & Emulator — `firmware`

A **Bring-Your-Own-Firmware (BYOF)** Rust + C (`pi32v2`) toolkit for inspecting, emulating, backing up, and modding JieLi `JL701N` watch firmware without redistributing any vendor binaries.

- **No proprietary assets included:** users supply their own OEM `.ufw` and dump their own watch flash using the bundled `mem-read` mod.
- **Reference target:** **Kronos Thunder V006** (`G6_NEW_Kronos_Thunder`, `JL701N`, `466×466` AMOLED).
- See [`firmware/README.md`](firmware/README.md) for architecture, quick start, and full technical documentation.

```bash
cd firmware/customizer
cargo test --release
cargo build --release --bin jlufw --bin jlufw-gui
```

---

## Protocol Documentation

The [`docs/protocols/`](docs/protocols/) directory documents the BLE protocols:

| Document | Contents |
|---|---|
| [01 — BLE Communication](docs/protocols/01-BLE-COMMUNICATION.md) | GATT services/characteristics, connection flow |
| [02 — Command Protocol](docs/protocols/02-COMMAND-PROTOCOL.md) | Packet framing, BleKey codes, flags |
| [03 — Health Data](docs/protocols/03-HEALTH-DATA.md) | Binary layouts for all sensor records |
| [04 — Notifications](docs/protocols/04-NOTIFICATIONS.md) | Notification forwarding and app filter bits |
| [05 — Watchface / Dial](docs/protocols/05-WATCHFACE-DIAL.md) | `.bin` watchface format and layer encoding |
| [06 — OTA Firmware](docs/protocols/06-OTA-FIRMWARE.md) | RCSP authentication and 2-phase `JLOTA` flow |
| [07 — Privacy Analysis](docs/protocols/07-PRIVACY-ANALYSIS.md) | Vendor cloud traffic analysis |
| [08 — Data Sync](docs/protocols/08-DATA-SYNC.md) | Sync sequence, AGPS, weather |
| [09 — Supported Platforms](docs/protocols/09-SUPPORTED-PLATFORMS.md) | OEM brand & platform matrix |
