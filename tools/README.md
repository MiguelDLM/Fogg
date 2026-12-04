# BLE Read-Bounds Recovery Probe (G6 / JieLi / HK89)

## Purpose

This script is a **device recovery and remediation aid** for JieLi G6 smartwatches
for which the manufacturer publishes no firmware image. It probes READ commands
reachable over normal BLE to determine whether any returns flash contents to the
phone without validating the offset/length fields.

If such a path is found, the watch memory can be dumped locally using only
software — no physical access, no disassembly, and no prior firmware required.
The dumped memory can then be used to recover the UI pack, fonts, or other
factory resources needed to rebuild or repair the device.

This is intended for **repairing or recovering your own devices**, not for
accessing third-party devices without authorization.

## Requirements

- Python 3
- `bleak` (`pip install bleak`)
- On Linux, you may need `sudo` or `CAP_NET_RAW` for BLE scanning.

## Usage

```bash
# Probe a single command with border offset/length
python3 ble_fuzz.py --mac AA:BB:CC:DD:EE:FF --mode single --cmd 0x02 --key 0x3E \
    --offset 0xFFFFFFFF --len 0x0001

# Probe all keys (0x01..0xFF) under CMD 0x02
python3 ble_fuzz.py --mac AA:BB:CC:DD:EE:FF --mode range --cmd 0x02 --max 255

# Probe border offsets and lengths for a given command
python3 ble_fuzz.py --mac AA:BB:CC:DD:EE:FF --mode offsets --cmd 0x02 --key 0x3E --max 72

# Probe by device name instead of MAC
python3 ble_fuzz.py --name "Kronos Thunder" --mode single --cmd 0x07 --key 0x06 --offset 0x0 --len 1

# Preview exact frames without connecting over BLE
python3 ble_fuzz.py --dry-run --mode single --cmd 0x02 --key 0x3E --offset 0x0 --len 0x10

# Probe safe small offsets only and save replies to a JSONL log
python3 ble_fuzz.py --mac AA:BB:CC:DD:EE:FF --mode offsets --cmd 0x02 --key 0x3E \
    --safe-offsets --log probe_log.jsonl
```

## Modes

| Mode | What it does | Approx. time |
|------|--------------|--------------|
| `single` | Sends one READ with the chosen offset/length | ~2 s |
| `range` | Iterates KEY `0x01`–`0xFF` under a given CMD (offset `0`, length `1`) | ~2 min |
| `offsets` | Combines border offsets (`0xFFFFFFFF`, `0x7FFFFFFF`, …) with border lengths (`1`, `0x80`, `0x100`, `0xFFFF`, `0`, …) | ~40 s |

A line beginning with `>>> MEMORY_CANDIDATE` indicates a reply with a non-empty
body and no NACK — a possible memory-read path worth investigating.

## Safety / usage policy

- The script only sends `FLAG=READ` (`0x10`) for probes. It never writes or erases flash
  on purpose.
- A blocklist prevents known destructive or state-changing commands from being sent
  automatically (`0x0706` crash dump erase, `0x0222` shutdown, `0x024C` BLE address,
  `0x0242` BT name, `0x0609` factory test, `0x0101` OTA, `0x0102` XMODEM). These are
  printed at startup and skipped.
- `--mode range` refuses to sweep risky command groups (`0x01` OTA, `0x06` CONTROL,
  `0x07` IO) unless `--allow-risky` is explicitly passed.
- Use `--dry-run` to inspect frames before transmitting, `--safe-offsets` to avoid
  boundary/overflow probes (`0xFFFFFFFF` / `0xFFFF`), `--log <file.jsonl>` to record
  every probe/reply, and `--start-key` / `--start-index` to resume an interrupted scan.
- Do not force WRITE/CREATE commands (`--cmd`/`--key` with UPDATE or CREATE
  flags) unless you know exactly what they do on your model.
- Use only on devices you own or have explicit permission to recover.

## Files

- `ble_fuzz.py` — the probe script
- `README.md` — this file

## Related project

Fogg firmware mods: `firmware/mods/mem-read/` — once a memory-read path is
confirmed on a watch without firmware, this mod template can be adapted by
changing only the `target` in its `mod.txt`.
