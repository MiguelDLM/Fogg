# `jlufw` — Rust Firmware Customizer Workspace

Workspace containing the `.ufw` container library, CLI, desktop GUI studio, `pi32v2` emulator, BLE client, C mod builder, and decompiler.

---

## Crates

| Crate | Purpose |
|---|---|
| `jlufw` | `.ufw` container parser/packer (XOR cipher, CRC-16, byte-identical round-trip), UI pack (`UI\0`) codec, watchface `.bin` parser, firmware UI tables |
| `jlufw-cli` | `jlufw` CLI binary (`info`, `unpack`, `pack`, `diff`, `uipack`, `mod`, `ble`) |
| `jlufw-gui` | Desktop studio (`egui`): Welcome assistant, Projects manager, interactive `466×466` watch simulator, UI pack viewer, C mod builder, and BLE watch tab |
| `jlufw-emu` | `pi32v2` CPU interpreter running real `app.bin` firmware (GPU rendering, internal/external flash, hardware CRC, `doe` cipher, timers, sensors, SMA + RCSP BLE) |
| `jlufw-ble` | Host BLE client for SMA (`6E400001`) and RCSP (`AE00`), including direct Linux L2CAP ATT transport (`l2cap.rs`) for dual-mode watches |
| `jlufw-mods` | Compiles C mods with `pi32v2` clang/lld, trims unused language pools to create code caves, patches `.data` hooks, and rebuilds valid `.ufw` images |
| `jlufw-decomp` | `pi32v2`-to-C decompiler verified against `jlufw-emu` (`check.sh`) |

---

## Build & Test

```bash
cd firmware/customizer

# Run all unit and emulator tests
cargo test --release

# Build release binaries
cargo build --release --bin jlufw --bin jlufw-gui
```

## Common CLI Commands

```bash
# Inspect or unpack a .ufw
jlufw info <fw.ufw>
jlufw unpack <fw.ufw> <out_dir>

# Inspect or edit a dumped UI pack
jlufw uipack info ui_pack.bin
jlufw uipack dump ui_pack.bin <out_dir>
jlufw uipack replace ui_pack.bin <index> <icon.png> -o ui_pack_mod.bin

# Build a C mod into a new .ufw
jlufw mod build <oem.ufw> ../mods/static-image -o custom.ufw

# Talk to the watch over BLE
jlufw ble scan
jlufw ble info <WATCH_MAC>
jlufw ble backup <WATCH_MAC> ../dumps
jlufw ble send <WATCH_MAC> image <photo.png>
jlufw ble update <WATCH_MAC> <fw.ufw> --yes
jlufw ble repair <fw.ufw> --yes
```
