# 04 — BLE Protocol (Firmware Side)

SMA dispatcher: `0x60478D4`. Unlisted keys return an empty ACK — **an ACK does not prove a key is implemented**.

---

## 1. SMA Frame Format
```text
AB | flags (1) | len (u16 BE) | crc16 (u16 BE) | key (u16 BE) | op (1) | payload
```
- `len = payload.len() + 3`
- `crc16`: CRC-16/Modbus (table `0x6092A90`) starting at `key`
- `flags & 0x10`: reply bit
- Operations (`op`): `00` write · `10` read · `20` create · `30` delete
- Before session creation (`0302`), only factory test key `0609` is answered `[T]`.

---

## 2. Settings Keys (`01xx` / `02xx`)

| Key | Name | Ops | Format & Notes |
|---|---|---|---|
| `0101` | `OTA` | W | Prepares OTA; replies `0` |
| `0201` | `TIME` | W | `yy mm dd hh mm ss` (ignored if unpaired) |
| `0202` | `TIME_ZONE` | RW | Quarter-hours |
| `0203` | `POWER` | R | Battery %: below 10 reads 10, above 95 reads 100, otherwise rounded down to tens (doc 05 §3) |
| `0204` | `FIRMWARE_VERSION` | R | 3 bytes (e.g. `00 00 06`) |
| `0205` | `BLE_ADDRESS` | R | 6 bytes |
| `0206` | `USER_PROFILE` | RW | 11 B (see doc 01 §3) |
| `0207` | `STEP_GOAL` | RW | `u32 BE` |
| `0208` | `BACK_LIGHT` | RW | Seconds |
| `0209` | `SEDENTARINESS` | RW | `on<<7\|days, sh, sm, eh, em, mins` |
| `020A` | `NO_DISTURB` | RW | 16 B; enabling also disables vibration (`020B`) and updates `020C` |
| `020B` | `VIBRATION` | RW | `0..3` |
| `020C` | `GESTURE_WAKE` | RW | `on, sh, sm, eh, em` |
| `020E` | `HOUR_SYSTEM` | RW | **`0` = 24h, `1` = 12h** `[T]` |
| `020F` | `LANGUAGE` | RW | Language code (§6) |
| `0210` | `ALARM` | R/W/C/D | 28 B, max 12; read `FF` = all |
| `0211` | `UNIT_SET` | RW | `0` metric, `1` imperial |
| `0213` | `FIND_PHONE` | RW | Watch-initiated ring |
| `0214` | `NOTIFICATION_REMINDER` | RW | `u32` — **written BE, read LE** `[T]` (§7) |
| `0215` | `ANTI_LOST` | RW | Alerts 10 min after disconnect |
| `0216` | `HR_MONITORING` | RW | `on, sh, sm, eh, em, mins` |
| `0217` | `UI_PACK_VERSION` | R | 3 B from installed pack (`30 30 30` if missing) |
| `0219` | `SLEEP_QUALITY` | R | Deep, light, total (`3 × u16 LE`) |
| `021A` | `GIRL_CARE` | RW | 10 B |
| `021D` | `TEMPERATURE_UNIT` | RW | `0` °C, `1` °F |
| `021E` | `DATE_FORMAT` | RW | `1` = swap day/month |
| `0220` | `AGPS_PREREQUISITE` | W | `lon f32, lat f32, alt i16` (LE) `[T]`; watch also requests with `op 10` |
| `0221` | `DRINK_WATER` | RW | Same layout as `0209` |
| `0222` | `SHUTDOWN` | W | **Only `0` powers off**; non-zero is ACKed and ignored `[T]` |
| `0223` | `APP_SPORT_DATA` | W | 28 B LE phone-driven workout update `[T]` |
| `0225` | `BLOOD_OXYGEN_SET` | RW | Same layout as `0216` |
| `0235` | `PASSWORD` | RW | `on` + 4 digits |
| `0239`/`023A`/`023B` | Goals | RW | Calories `u32`, meters `u32`, sleep mins `u16` (BE) |
| `023E` | `DEVICE_INFO` | R | V2 identity strings |
| `023F` | `HR_WARNING` | RW | `on, max, on, min` |
| `0241` | `STANDBY_SET` | RW | AOD mode (`3` = custom `.bin` dial) |
| `0242` | `BT_NAME` | W | Writes BLE name in brand partition and reboots |
| **`024C`** | `BLE_ADDRESS_SET` | W | **Dangerous:** overwrites MAC, unpairs, and reboots |
| `0251` | `GAME_TIME` | RW | `on, mins` |
| `0260` | `SCREEN_BRIGHTNESS` | RW | `1..5` |
| `0263` | `EARPHONE_CALL` | RW | `0`/`1` |
| `0264` | `GPS_FIRMWARE_VERSION` | R | 3 B from `0xC3000` (`FF FF FF` if missing) |
| `02FE` | `RAW_SLEEP` | R | 900 B night motion array (20:00→11:00) `[T]` |

Keys that store values with no watch behavior: `021B` (temp), `0226` (wash hands), `0228`/`0229`/`0236`, `0234` (find watch), `0238`, `024E` (SOS), `0403` (schedule).

---

## 3. Session, Content & Control (`03xx` / `04xx` / `06xx`)

| Key | Op | Behavior |
|---|---|---|
| `0301` | R / C / D | V1 capability block (177 B `[T]`) / pair / unpair |
| `0302` | C | Open session (replies `0301 op 30` if unpaired) |
| `0401` / `040A` | W / D | Notification (short / long with 32 B phone number) |
| `0402` | RW | Music metadata & watch playback buttons |
| `0404` = `040C` | RW | Current weather (always 92 B `[T]`; never send a 16 B V1 frame afterward) |
| `0405` = `040D` | RW | Forecast (always 212 B) |
| `0407` / `0408` | C/R/D | World clock / stock quotes |
| `0409` | C | SMS quick replies (`op 20`, max 5 × 61 B `[T]`; reply comes back on `0607`) |
| `0601` | W | Remote camera shutter |
| `0602` | C | Phone GPS point during workout |
| `0603` | W | Incoming call control (`0` = hang up) |
| `0604` | W | Phone-driven workout control (`sport, 1 start / 2 resume / 3 pause / 4 stop`) `[T]` |
| `0609` | W | Factory test (works without session `[T]`). **`0609 85` = factory reset & power off** |

**Important (`0506` vs `050E`) `[T]`:** Both read the same flash area (`0x32000`). Always read `050E` (128 B full records) instead of `0506` (48 B legacy slices).

---

## 4. File Transfers (`07xx`, `0x6055242`) `[T]`
- Payload: `0x00 | total u32 BE | offset u32 BE | bytes (<= 1018 B)`
- Reply (9 B): `status (1) | total u32 BE | received u32 BE`
- Status codes: `00` OK · `11` unsupported key · `12` too large · `13` out of order · `14` watch window busy · `15` flash error
- `0706` read (`op 10`/`11`): reads and **erases** the 4 KB crash dump (`mnt/sdfile/app/debug`) `[L]`.

---

## 5. Custom Fogg Protocol Extensions (`07F0`, `07F1`, `07FE`)

Implemented by optional C mods in `firmware/mods/`:

### `07FE` — Custom Capability Discovery (`op 10`) `[E/T/H]`
- **Stock firmware:** replies empty (`0` bytes).
- **Custom Fogg firmware:** replies 17 bytes:
  ```text
  0..4    "FOGG" (46 4F 47 47)
  4       version (u8 = 1)
  5..9    caps_mask (u32 BE)
            bit 0 (0x01): mem-read (07F0)
            bit 1 (0x02): ext-image (07F1)
            bit 2 (0x04): second-tz
            bit 3 (0x08): my-qr
  9..11   max_w (u16 BE, e.g. 466)
  11..13  max_h (u16 BE, e.g. 466)
  13..17  max_bytes (u32 BE, e.g. 0x00080000 = 512 KB)
  ```

### `07F1` — External-Flash Image Upload (`static-image` mod) `[E/T/H]`
Uses standard `07xx` 1018-byte block transfer to write an `IMG1` container to external flash `0xF00000` (up to 512 KB):
```text
0..4    "IMG1" (49 4D 47 31)
4..6    width (u16 LE, 1..466)
6..8    height (u16 LE, 1..466)
8..12   kind_size (u32 LE) = kind | (blob.len() << 8)   [0x11 = RGB565-RLE]
12..16  reserved (0u32)
16..    RLE row table (h * 4 B) + compressed scanlines
```

### `07F0` — Raw Memory Read (`mem-read` mod) `[E/T/H]`
- Request (`op 10`): `region u8 (0=ext flash, 1=int flash, 2=RAM/CPU) | addr u32 BE | len u16 BE (<= 1000)`
- Reply: `status u8 | region u8 | addr u32 BE | len u16 BE | data`

### `07F5` — Cards beside the watch face (`cards` mod) `[E/T/H]`
- Request (`op 10`): empty or `00` = read; `01 | n u8 | 9 card ids` = show the first `n` of this order (the firmware's 9 ids, `0x60F4200`, each once).
- Reply: `status u8 (0 ok, 1 unknown request, 2 invalid list) | format (1) | n | 9 | the 9 ids kept`. A set writes `CFG+5792` and saves the config to flash at once (`0x6004B36`, as the watch's own editor does); docs/08.
- On the reference watch (2026-12-07, hand-built Fogg with the 5 mods): `jlufw ble read <MAC> 0x07F5 00` → `00 01 05 09 01 04 00 03 05 02 06 08 09` `[H]`.
- Stock firmware and Fogg builds without the mod: the key reaches `0x605510E`, which only handles `0706`; nothing happens.

---

### `07F7` — The watch's own dials (`dial-slots` mod) `[E/T]`
Several `.bin` dials stored in place of the factory ones (doc 03 §5). Queries and commands are reads (`op 10`, data = command); answers start with a status (0 OK, 1 bad, 2 no space, 3 not found, 4 full, 5 not ready, 6 flash).
- `01` INFO → version, flags (1 = factory dials' region, 2 = CJK region), count, active, max (16), 1 if no font the firmware loaded has CJK glyphs (its RAM copy, so after a restart), `CFG+1336`. The phone works out the free room from LIST and the regions (`0x9F5000..0xCBB000`, `0x1AD000..0x464000`).
- `02 start` LIST → count, active, then up to 8 entries: index, then the table entry as stored: address, size, fingerprint (CRC-32 of the first 4 KB XOR the size; little-endian), name (20 B UTF-8).
- `03 size` ALLOC → address; the dial then goes as a `07F7` file (blocks only erase and write, AGENTS.md) into that place; `04 addr size name` COMMIT checks it and lists it (the same dial twice: the first entry).
- `05 index A5` REMOVE (not the last one; the active one is replaced at the next draw); `06 n order…` ORDER (a permutation); `07 index` SELECT (shown at the next draw: the copy into `0x4A4000` runs in the UI task).
- `08 flags A5` ENABLE (sets `CFG+1336` to 7 first; region 2 only once no loaded font has CJK glyphs); `09 A5` FONT: the next `07F7` file is the font's header sector (`0x12D000`, 4 KB, must start `UFL`), which the phone makes from its backup's font without the CJK section (and can always send again). The firmware reads the section table at boot only: a restart is needed before region 2 can be used.
- `tests/dial_slots.rs` `the_phone_manages_the_store`. Not tried on the watch yet.

### `07F6` — Main menu list (`menu` mod) `[E/T/H]`

- Request (`op 10`): empty or `00` = read; `01 n {ref u32 BE, app_id u32 BE} × n` = save (`n` 1–37); `02` = erase (back to the list built into the mod).
- `ref < 0x100` is a firmware `app_id` (one of the 37 in the menu's two row tables, `app_id` field 0). Otherwise it is the store header address of an app installed by `app-host` (sector-aligned, inside `0xF81000..0xFE0000`), with that app's `app_id`; the watch checks the header (magic, `APOK`, address, `app_id`) before it accepts the list.
- Reply: `status u8` (0 ok, 1 unknown or malformed request, 2 invalid list: nothing written) | `format u8 (1)` | `n u8` | `source u8` (1 saved list, 0 built-in) | `n × (ref u32 BE, app_id u32 BE)`. At most 300 B.
- Storage: one sector of external flash, `0xFE6000` (`"FMN1"`, count, format, a checksum, then the entries). Saving only opens, erases, writes and closes the flash in the BLE handler (§ pitfalls in AGENTS.md); the menu reads it from the UI task.
- A store row is drawn with the app's own icon (from its image, `loc = 0xFFFFFFFF` so the firmware scales it, nothing copied) and its name. A tap writes `HOST_TAG | sector << 8 | MODE_LAUNCH (4)` into `fw_bp_ram[0]` (only when it is 0) and opens app-host's window, which opens that app. Back from it returns to the menu. A row whose app is no longer installed draws and opens as the launcher (`app_id` 35).
- `tests/menu_store.rs`: list refused or saved, the 5 styles draw and open both store apps and go back to the menu, a removed app falls back to the launcher, erase restores the built-in list; at most 89 menu flash reads per frame (the firmware's own frame does up to 248).
- On the reference watch (2026-12-07, hand-built Fogg 1.1.0 installed from the phone app): a store app pinned from the phone shows in the menu, opens directly and returns to it `[H]` (user report).

## 6. Language Codes (`020F`)
`01` EN · `04` RU · `05` ES · `10` JA · `16` DE · `17` FR · `18` IT · `1B` PT · `1C` PL · `1D` TR · `1E` NL · `24` EL · `25` CS · `28` AR · `29` TH · `30` VI · `31` ID · `00` ZH.

## 7. Notification Filter Bitmask (`0214`) `[T]`
Table at `0x60FCEF8` (bit `n+1` = entry `n`). Only filters categories `1` (calls) and `2`; category `127` (generic messages) always passes:
`1` Calls · `2` SMS · `3` Mail · `4` Skype · `5` Facebook · `6` WhatsApp · `7` LINE · `8` Instagram · `9` KakaoTalk · `10` Gmail · `11` Twitter · `12` LinkedIn · `13` Weibo · `14` QQ · `15` WeChat · `16` Messenger · `17` Telegram · `18` Couple · `19` Naver Café · `20` YouTube · `21` Netflix · `22` TikTok · `23` Snapchat · `24` Amazon · `25` Uber (iOS) · `26` Lyft/Uber · `27` Google Maps · `28` Slack · `29` Discord · `30–31` TikTok(2)/Band.

## 8. RCSP Channel (`AE00`)
JieLi RCSP runs on GATT service `AE00` (`AE01` write-no-response, `AE02` notify; dispatcher `0x604A696`). Requires E1 authentication before any command (see doc 07).
