# 07 — OTA Firmware Updates, Recovery & GPS

Reference target: **Kronos Thunder V006** (`JL701N`).

---

## 1. Transfer Channels

| Payload | Channel | External / Internal Dest | Watch Validation |
|---|---|---|---|
| Watchface (`.bin`) | SMA `0701` | Ext `0x4A4000` | Size |
| AGPS (`.pgl`) | SMA `0702` | Ext `0x043000` | Size; parsed when GPS starts |
| Fonts (`UFL`) | SMA `0703` | Ext `0x12D000` | Size |
| UI Pack (`UI\0`) | SMA `0705` | Ext `0x594000` | Size + header `UI\0` & `version_build` (`0x6037F98`) |
| Brand (`BR`) | SMA `0708` | Ext `0x119000` | Size; reboots |
| GPS Firmware | SMA `070E` | Ext `0x0C3000` | Size; header checked on GPS boot |
| Custom Image (`IMG1`) | SMA `07F1` *(mod)* | Ext `0xF00000` | Size ≤ 512 KB |
| **Full Firmware (`.ufw`)** | **RCSP `AE00`** | **Internal 2 MB flash** | Battery ≥ 20 % + CRC-16 (no signature) |

All `07xx` transfers open directly with offset `0` (no preamble) `[T]`.

---

## 2. AGPS (`0702`) & GPS Firmware (`070E`)
- **AGPS:** Watch advertises AGPS type `9` (`0301`) — Rx Networks `.pgl` format (~113 KB, 7-day ephemeris for GPS/BeiDou/QZSS) `[T]`. Companion app sends position via `0220` (`lon f32, lat f32, alt i16 LE`) → `$AIDPOS` `[T]`.
- **GPS Firmware:** Loaded into the GPS chip over UART (XMODEM-1K, CRC-16) from `0xC3000` on every GPS boot (`0x602D576`) `[L]`. 16-byte LE header: `total_size, loader_size, version, 0`. Current version is reported via `0264`.

---

## 3. `.ufw` Firmware Container & Validation
- Encrypted with a repeating XOR key (`0xB165` on `JL701N`) and checked strictly by **CRC-16** — there is **no cryptographic signature** `[T]`.
- Before flashing, both `UfwFile` (Android) and `jlufw-ble` validate:
  1. Container header, directory table, and per-member CRC-16.
  2. Target chip (`JL701N`) and chip XOR key (`0xB165`).
  3. `app.bin` CRC-16.
  4. **Model mark** inside `app.bin` (e.g. `G6_NEW_Kronos_Thunder`) — critical because sibling models such as Kronos 2 (`AM18_KRONOS_2`) share the same chip and XOR key `[L]`.

---

## 4. RCSP Protocol (`AE00`) & 2-Phase `JLOTA` `[T/H]`

### Transport & Framing
- Service `AE00`: `AE01` (write without response), `AE02` (notify).
- Frame: `FE DC BA | flags | op | len u16 BE | payload | EF` (`flags` bit 7 = command, bit 6 = wants reply).
- **Important `[H]`:** The watch retains the last RCSP sequence number (`sn`) across BLE disconnects; repeating the previous `sn` causes commands to be silently ignored. Always randomize the initial `sn`.

### Mandatory E1 Authentication
Before any RCSP command is accepted, both sides perform Bluetooth E1 (SAFER+) challenge-response using key `06775f87918dd423005df1d8cf0c142b` and address `112233332211` `[T]`:
1. Host → Watch: `00` + 16 random bytes; Watch → Host: `01` + `E1(rand)`
2. Host → Watch: `02 "pass"`; Watch → Host: `00` + 16 random bytes
3. Host → Watch: `01` + `E1(rand)`; Watch → Host: `02 "pass"`

### Phase 1 (Running Firmware) `[T/H]`
1. `03 FFFFFFFF` (device info: single-backup, needs loader), `E1` (file mark), `E2 00` (can update: checks battery ≥ 20 %).
2. Watch pulls `ota.bin` chunks via `E5 (offset, len)`, extracts `ble_app_ota.bin` (`0xE8C3` B) to internal flash `0x1ED020`, writes an 80-byte OTA record at `0x1FBF00`, replies `E6 80`, and reboots into the loader (`0B 00 01`).

### Phase 2 (`JLOTA` Loader) `[H]`
1. Loader advertises manufacturer data `0x05D6` + `"ATOLJ"` (`"JLOTA"` reversed) + `01` + BLE MAC.
2. Host reconnects, completes E1 auth, sends `03`, `E1`, `E2`, `E3`, serves `E5` blocks of `flash.bin` (written back-to-front so the header is written last), receives `E6 00`, and sends `E7 00` (reboot).
3. If an update is interrupted mid-phase-2 while the watch is still advertising `JLOTA`, use `jlufw ble repair <fw.ufw> --yes` or **Repair interrupted update** in the Android app.

> **Warning:** `JLOTA` repair only recovers an interrupted OTA. A firmware that flashes cleanly but crashes during boot will not advertise `JLOTA` and would require wired UART/USB recovery. Always test custom firmware in `jlufw-emu` first.

---

## 5. Dumping Flash Memory (`mem-read`) `[T/H]`
Stock firmware has no BLE command to read raw flash (`RCSP 1A` is unimplemented; `0706` only reads and erases the 4 KB crash dump) `[L]`.

Installing `firmware/mods/mem-read` adds read-only BLE key `07F0`, enabling full resumable dumps of:
- Region `0`: 16 MB external flash (`0x000000..0x1000000`)
- Region `1`: 2 MB internal flash (`0x000000..0x200000`)
- Region `2`: RAM (`0x100000..0x200000`) / CPU-mapped flash

---

## Brick Risk of Custom Firmware (review of 2026-11-30)

There is no wired recovery for the reference watch. A firmware is lost only if it stops the watch **before Bluetooth and RCSP are up, on every boot**. Each case:

| Case | Outcome | Evidence |
|---|---|---|
| Recovering the original firmware | The phone app downloads it from the manufacturer's server (docs/protocols/06 §13) and flashes it over RCSP, also in *Repair*; a copy is kept for offline repair | `[H]` (download verified byte-for-byte; flashing it is the same path as any update) |
| OTA interrupted in phase 2 | Watch stays in the `JLOTA` loader; `ble repair` | `[H]` loader reached on 4 updates; repair itself not exercised |
| Mod code runs during boot | **None does**: no mod instruction runs in the UI start-up and 60 s of timers, with `static-image`, `mem-read`, `xip-probe` and `doom` | `[T]` `tests/boot_safety.rs` |
| Hook slots | Function pointers in `.data` for BLE keys, menu open and the Blood Pressure window: called only on request | `[L/T]` |
| Dropped UI languages | Their texts point at English | `[L]` `jlufw-mods/src/lang.rs` |
| Data read at boot: `CFG` | Bad magic or model mark resets it to defaults | `[E]` doc 01 §3 |
| Data read at boot: custom dial slot | Doom's image there loads 0 elements; the face draws empty, also always-on | `[T]` `tests/boot_safety.rs` |
| A mod crashes when used | CPU exception, reset, normal boot (nothing starts a mod on its own) | `[L]` |
| A mod hangs when used | Not certain to reset: the watchdog (`wdt_init(14)`) is fed by screen drawing (`0x600E886`) and the power-down path (`0x17569C`), not by the UI task. Holding the top button about 8 s powers off (`[H]`; software, doc 05 §3 "Buttons", so it needs the main app task alive), or the battery runs out; the next boot is normal | `[L/H]` |
| `dial-slant` hooks the face's drawing, which runs at boot | For its first 90 s after boot it only compares the uptime and calls the firmware's own drawing: 12 instructions, no reads of the dial (`[T]` `tests/dial_slant.rs`). Its drawing runs later, when the phone can already connect and replace the dial | `[T]` |
| Apps of the app store (`app-host`) | Run only when opened from the launcher; nothing at boot (`[T]` `boot_safety.rs` with `app-host`). A bad app is refused before running (CRC, ABI, callbacks in range); one that crashes resets the watch, which boots normally | `[T]` |
| Patching OEM code that runs at boot (`debug_init`, heap set-up) | **Could stop every boot**. Not done; avoid | — |

Not established: whether the chip has a hardware long-press reset as well as the software power-off on the top button (`0xF2C11C` is written 23 in `maskrom_init` and 0 in the board set-up; their order was not traced), and whether the UI task can move between the two cores.
