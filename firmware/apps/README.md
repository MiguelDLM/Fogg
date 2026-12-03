# Fogg apps (`firmware/apps/`)

Apps installed and removed over Bluetooth, with no firmware flash, through the `app-host` mod
([`../mods/app-host/`](../mods/app-host/)). The mod is flashed once. It takes the **Cycle tracking**
slot of the menu (row 20) as the **Apps** launcher, so the image viewer (Blood Pressure) and Doom
(Stock Market) stay.

Status: verified end to end in `jlufw-emu` `[T]` (`tests/app_host.rs`), and **on the watch `[H]`** (2026-12-01): installed from the phone, from the published store, listed and removed. Opening the app on the watch has not been checked yet.

```bash
python3 sdk/build.py notas                   # -> notas/build/notas.fapp
python3 sdk/build.py notas --android         # and into the phone app's catalog
jlufw fapp notas/build/notas.fapp            # what is inside; with "0xADDR out.bin", the 07F4 blob
jlufw ble apps <MAC> mem                     # store, free space, PSRAM
jlufw ble apps <MAC> install notas/build/notas.fapp
jlufw ble apps <MAC> list
jlufw ble apps <MAC> remove 0xf81000 --yes
```

## In the phone app (`dial-sender`)
- **Where:** *Dispositivo → Apps del reloj* (`AppStoreActivity`). The row appears only when the watch answers a `07F4` `MEM` query: stock firmware answers empty, so the row stays hidden there.
- **Memory card:**
  - the store's use as a bar, with KB used, total and free;
  - the largest app that fits now;
  - PSRAM free, or "not measured" when the screen is off, and the RAM limit per app;
  - a warning while an app is open on the watch.
- **Installed:** each app with version, size and RAM, and **Quitar** (asks first).
- **Available:** the store published from this repository (below); the bundled catalog (`assets/apps/*.fapp`, filled by `build.py --android`) when the store has nothing newer or there is no connection; and **Instalar desde archivo**.
  - Each app shows **Instalar**, **Actualizar** (the watch has an older version: it is removed, with what it kept, then the new one is installed), **Instalada**, or why it cannot be installed now.
  - Each app shows **Instalar**, **Instalada** (same `app_id`), or why it cannot be installed now, from the same validator as the watch (`FoggApps.Memory.refuse`).
- **Install flow:** `ALLOC` → relocate to that address → `07F4` file with progress → the list again.
  - `ALLOC` reserves the place in the watch's state word (`fw_bp_ram[0]`), and the blocks must land there, in order.
  - The block handler reads no flash: on the watch that hung it (AGENTS.md).
  - An image whose CRC does not match is never run: the launcher checks it before opening the app. A cut transfer leaves nothing installed.
- **Code:** `ble/FoggApps.java` (port of `jlufw::fapp`) and the `07F4` query queue in `BleManager` (`queryAppStore`, one query in flight, 6 s timeout).
- **Tests:** `FoggAppsTest` checks that the Java install blob of `notas.fapp` is byte-for-byte the one the Rust tool makes (`jlufw fapp notas.fapp 0xF83000 out.bin`), which the emulator test installs and runs. It also covers CRC, header, validator and answers `[T]`.
- **Seen on a phone `[H]`:** Galaxy A55 with the Thunder, 2026-12-01: memory card, store list, install and the installed list.

## Apps with a phone side (companions)

An app whose content comes from the phone (Notas: the notes) has two halves, shipped together:
- **on the watch**, the app (ABI 2) with a data area: `data 16384` in `app.txt`, whole 4 KB sectors;
- **in the phone app**, its companion screen, registered by app id in `FoggCompanions.java`. The store shows **Gestionar** on the installed app.

How the data gets there:
1. The companion encodes the data in the app's own format; Notas' is in `notas/main.c`.
2. It sends it with `FoggAppData`:
   - it finds the app in the store (`CMD_LIST`);
   - `CMD_DATA` (5) checks the app and its data area, and reserves it;
   - the bytes go as a `07F4` file: a u32 length, then the data.
3. On the watch, `app-host` only erases and writes them, as with an install.
4. The app reads them with `data_size()` / `data_read()` (`sdk/fapp.h`) from the UI task, where flash reads work.

- **The phone is the source:** each change sends all of the app's data again. The watch keeps the last copy, so the app works without the phone.
- **From the PC:** `jlufw ble apps <MAC> data <address> <file>`.
- **Compatibility:** an ABI 1 app still runs (no data). An ABI 2 app needs a watch whose `app-host` reports ABI 2 (`CMD_MEM`); the phone refuses it otherwise.
- `[T]`: `app_host.rs` sends Notas two notes, opens it, and checks that it read them. `FoggNotesTest` checks the bytes.

## Publishing: the store is this repository

Adding an app, or a new version of one, is a change under `firmware/apps/` merged into `main`:

1. The app's folder with its `app.txt` (`name`, `id`, `version`, `about`, `about_es`). For a new version, raise `version`.
2. GitHub Actions (`.github/workflows/store-pages-deploy.yml`) runs `sdk/store.py`:
   - it builds every app;
   - it writes `index.json`: id, name, version, size, RAM, description and SHA-256 of each `.fapp`;
   - it signs the index.
3. The result goes to GitHub Pages: `https://migueldlm.github.io/Fogg/store/`.

```bash
python3 sdk/store.py out/ --key key.pem --previous https://migueldlm.github.io/Fogg/store/index.json
```

**The build stops if:**
- two apps share an id or a name;
- an app's version goes down;
- an app changed without a new version.

**Signing:**
- The index is signed with ECDSA P-256 / SHA-256 (`openssl dgst -sha256 -sign`).
- The private key is the repository secret `STORE_SIGNING_KEY`.
- The public key is `sdk/store_public.pem`, and the phone app carries a copy (`FoggStore.PUBLIC_KEY`).
- `FoggStoreTest` checks that the two copies are the same key, and the workflow checks that the secret matches it.
- An unsigned index is never published.

**On the phone** (`ble/FoggStore.java`), nothing from the network is used until:
- the signature verifies;
- the index's `serial` is not lower than the last one this phone accepted, so an old index cannot be replayed;
- each `.fapp` hashes to its SHA-256 and has the id and version the index lists.

The last checked index and its packages are cached for use offline. The download is a plain GET of public files: nothing about the user or the watch is sent.

`[T]`: `FoggStoreTest`, including an index made by `store.py` and signed by `openssl`.
Published 2026-12-01 (index serial 1) and used from the phone with the watch `[H]`.

## Writing an app

The contract is [`sdk/fapp.h`](sdk/fapp.h); [`notas/`](notas/) is the example.

- **Descriptor:** the image starts with `FAPP_DESCRIPTOR = { FAPP_MAGIC, FAPP_ABI, 0, sizeof(state), open, close, draw, input, timer }`.
- **Watch access:** only through the `fapp_host_t` table:
  - drawing: rectangle, UTF-16 text, the watch's digits, the app's own images;
  - one-shot timer, clock, battery and vibration;
  - keep-awake, and exit back to the launcher.
- **State:** no writable globals; `build.py` refuses them. State lives in `ram` (`ram_size` bytes of PSRAM, zeroed on open, at most 256 KB).
- **Images:** `image NAME file.png` in `app.txt` gives `const fapp_image_t NAME` (RGB565) in `gen_images.h`.
  - `image NAME file.png rle` stores it as **RGBA5658-RLE** (descriptor kind `0x31`): the PNG's alpha is kept and runs are compressed. A flat 240×280 silhouette with anti-aliased edges takes 10–14 KB, against 134 KB uncompressed `[T]` (`omnitrix_app.rs`).
  - The kind is the firmware descriptor's code: bit 5 alpha, bits 3–4 RLE (`0x01`, `0x11`, `0x21`, `0x31`) `[L]` (`draw_image_at` `0x600B150`). The UI pack container's `0x02` / `0x12` are not: `0x12` is drawn as RGB565-RLE, and the image is missing `[E]`.
- **RLE rows are read in sequence `[H]`:** the watch's GPU decodes an RLE image row after row from the first stream; it does not follow the row table. Rows cannot share a stream (tried 2026-12-03: the image came out squashed to the number of distinct rows). The emulator follows the table, so it cannot catch this.
- **Drawing cost:** each `fill_rect` and `image` is one GPU job. The firmware allocates it with `malloc` (`imb_malloc` `0x60091D8`, 184 B) and **resets the watch if the allocation fails** `[L]`. Keep the calls per frame bounded: draw shapes as images, not row by row.
- **Input:** tap, press, move and release with coordinates; crown ±1; back. Returning 0 to back leaves the app.

`build.py` links the app twice, 64 KB apart. Every 32-bit word that moves by exactly that much is an absolute address: pi32v2 loads addresses as `rX = imm32` `[L]`. The package lists those offsets, and the image is stored as if linked at 0. Any other difference between the two links stops the build.

## ABI 3: keys, sensors and tones `[T]` in the emulator, not yet on the watch
- **`FAPP_KEY`** (`input(ev = 7, a = key, b = event)`): every key event the firmware sends to the open window, before the crown (26/27) and back (21) are turned into `FAPP_CROWN` / `FAPP_BACK`. Returning 1 consumes it. An app declares the ABI it needs (`FAPP_ABI`; Notas declares `FAPP_ABI_DATA` = 2 and still runs on a watch whose host is ABI 2). The phone and `jlufw` refuse an app newer than the watch's host.
- **`mag(on)` / `sensors(&s)`**: starts and stops the magnetometer as the compass window does, and reads `fapp_sensors_t` (docs/05). The host stops it when the app closes or the screen goes off.
- **`tone(id)`**: one of the firmware's own tones (`FAPP_TONE_*`); it returns the firmware's error code (0: started).
- **Diagnostico** (`diag/`, `dev` in `app.txt`: `store.py` never publishes it): shows each key event the window gets (key, event, count), crown and touch, the magnetometer (`kind/state/fusion`), the fusion output, the field and the accelerometer, and plays tones and the vibration. All keys are consumed: leave with the **SALIR** button or after 3 minutes without input.
  ```bash
  jlufw mod build <oem.ufw> kronos_thunder_v006_fogg_diag.ufw mem-read static-image app-host --keep EN,ES
  # flash it (needs a recovery path), then:
  python3 sdk/build.py diag
  jlufw ble apps <MAC> install diag/build/diag.fapp
  ```
  Read from the watch (and write into docs/05 with `[H]`): which physical button sends which key and event (also long presses), whether the middle one reaches the app as `FAPP_KEY` or only as the crown, `mag` type and state, whether `az` follows the wrist, and what each tone does.

## ABI 4: images in the app's data `[T]` in the emulator, `[H]` on the watch (2026-12-03)
- **`data_image(x, y, anchor, &img)`**: draws an image that the phone sent in the app's data. `img.data` is not a pointer but the image's offset in the data (as `data_read` counts it, 4-byte aligned). The GPU reads it from the external flash like the app's own images.
- **Bounds:** nothing is drawn unless the whole image lies in the data that was sent (RLE: `kind_size >> 8` bytes; raw: rows padded to 4 bytes). The GPU never reads into the next app.
- **What it is for:** sprites that change without reinstalling the app (Mascota: only the current stage's sprite is on the watch).
- **ABIs:** the host reports 4 and runs every older app. An app declares the lowest ABI whose functions it calls (`FAPP_ABI_DATA` 2, `FAPP_ABI_KEYS` 3, `FAPP_ABI` 4); a higher one would be refused by an older host for nothing.

## Mascota (`mascota/`, in the store from version 2)
The virtual pet that the phone app raises with the user's steps (dial-sender, package `pet`). The watch only shows it.
It needs a watch whose `app-host` is ABI 4 (the Fogg patches since 2026-12-03): on an older one the phone refuses it and says why. Its phone screen opens with **Gestionar** in *Apps del reloj*.
- **Data** (sent by the phone, at most once a day plus the user's changes, only when the bytes change): a 128-byte header (`pet_hdr_t`: state, name, label already translated, where the sprite is) and the current sprite, RGBA5658-RLE scaled ×3. `data 32768`.
- **Screen:** two pages turned with the crown. The pet (name, stage, sprite, streak) and its stats (mood, weight, strength, best streak, age). Grey background so the sprite's black outline shows. Animation in code: hop, breathing, sinking when sad, still at night, the egg wobbles, a tap makes it jump.
- **Text:** a line of the watch's font takes ~50 px (34 px of glyph); boxes under 50 px clip accents and descenders `[H]`.
- **Art:** `art/extract_sheet.py` extracts a species' sprites from its evolution sheet pixel for pixel (grid fitted per sprite, phase by the most uniform cells); `art/pack_species.py` packs them for the phone (`assets/pets/<species>/`). First species: Magdymon (11 sprites).
- **Test:** `tests/mascota_app.rs`: no data (message), the sprite drawn from the data area pixel for pixel, the stats page, an image that does not fit refused, and data sent with the launcher open.

## Omnitrix (`omnitrix/`) `[T]` in the emulator, not yet on the watch
Green silhouettes on black, picked with the crown, with an hourglass transition and a transformation flash. No text and no vibration.

- **Controls:**
  - logo → press the crown (key 23), tap or turn it: the first silhouette opens;
  - **crown**: the hourglass closes over the silhouette, it changes, and the hourglass opens again. Steps that come during a transition add up, so a fast turn skips several;
  - **press or tap**: transformation (the hourglass fills the screen with green, a flash, a fade) and back to the logo;
  - **back**: from a silhouette to the logo; from the logo, out of the app. After 20 s without input, back to the logo.
- **Silhouettes:** SVG in `omnitrix/siluetas/`. `render.py` turns them into green PNGs with alpha (Inkscape at 4×, averaged down), and `app.txt` packs them with `rle`. The PNGs are committed, so CI needs no Inkscape. The six bundled ones are original placeholders; 240×280, centred on the screen.
- **Drawing:** a silhouette is one image, so one GPU job. The hourglass is a black mask over it, in bands of rows sized so the edge never steps more than 8 px. At most 117 jobs per frame (closing); 2 at rest `[E]`.
- **Size:** image 83 KB (7 RLE images of 10–14 KB). Without anti-aliasing (alpha 0 / 255) they would take about 6–8 KB each.
- **In the store** from version 1, or `jlufw ble apps <MAC> install omnitrix/build/omnitrix.fapp`.
- **Pending on the watch `[H]`:**
  - the frame rate (30 ms timer; the animations are timed by `ticks_ms`, so a slow frame skips ahead rather than slowing down);
  - whether 117 jobs per frame fit in the heap;
  - how many events one crown detent sends;
  - whether key 23 arrives with event 1 on a click.
- **Test:** `tests/omnitrix_app.rs`. `OMNITRIX_FRAMES=1` saves the whole sequence every 30 ms in `$TMPDIR/omnitrix/seq/`.

## Package (`.fapp`)
| Offset | Field |
|---|---|
| 0 | `"FPK1"` |
| 4 | `u16` ABI, `u16` version |
| 8 | `u32` app id |
| 12 | `u32` RAM size |
| 16 | `u32` image length |
| 20 | `u32` relocation count |
| 24 | `u16 name[12]` (UTF-16) |
| 48 | 16 bytes, 0 |
| 64 | `u32` relocation offsets, then the image (linked at 0) |

## The store on the watch
- **Location:** external flash `0xF81000..0xFE0000` (380 KB). It is part of the free tail after the OEM UI pack (`0xFF` on the watch `[H]`). The tail also holds `static-image` before the store, and `xip-probe` and the menu icons after it (doc 01).
- **Layout:** each app is a 64-byte header at a 4 KB-aligned address, followed by its image (`fapp_store_hdr_t`). The image is relocated to `0x4000000 + address + 64` and runs in place.
- **Header state:** `PENDING` (`FFFFFFFF`, as written), `VALID` (`APOK`, checked) or `DELETED` (0). Changing state only clears bits, so no erase is needed.

## BLE key `07F4`
**Queries** are op `10`, data = command:

| Cmd | Request | Answer (big-endian) |
|---|---|---|
| 1 `MEM` | — | status, ABI, store start, store end, used, largest gap, apps, PSRAM free, PSRAM minimum, RAM per app max, app running (u8) |
| 2 `LIST` | first index (u8) | status, number of apps, then up to 6 × (address, total, RAM, id, version u16, name 24 B UTF-16LE) |
| 3 `ALLOC` | total u32, RAM u32 | status (0, 3 no space, 4 too much RAM, 7 bad), address, largest gap |
| 4 `REMOVE` | address u32, `A5` | status (0, 5 not found, 6 running, 7 bad), address |

**Install** is a `07F4` file: the 64-byte header in state `PENDING`, then the relocated image. Block acks:
- `00` ok;
- `12` does not fit, or overlaps an installed app;
- `13` block without an install in progress;
- `14` an app is running;
- `15` flash write or CRC failure;
- `16` bad header.

## Memory monitor and validator
- **What `MEM` reports:**
  - used and free space in the store;
  - the **largest app that can be installed now**, as whole sectors in the largest gap;
  - PSRAM free and its minimum, which are only measured with the screen on;
  - the RAM limit per app.
- **Checks, in three places:**

| Where | What is checked |
|---|---|
| Phone, before sending (`fapp::Memory::refuse`) | Space, RAM, and whether an app is running |
| Watch, at `ALLOC` | Space and RAM |
| Watch, on the first block | Space and RAM again, against the header |

- **Display:** the launcher footer shows the free space, e.g. "Libre: 364 KB · 2 apps".
- **At open:** if the PSRAM is short, the app does not open ("Sin memoria para abrir la app").

## Safety `[T]` unless stated
- **Health data, steps, settings and OEM resources are never written.** Every erase and write of the mod goes through `store_erase` / `store_write`, which refuse anything outside `[0xF81000, 0xFE0000)`. Compile-time checks keep the store inside the free tail.
  - The emulator test logs every flash write and erase while installing, failing, opening, removing and filling the store to the last sector (47 apps).
  - All of them fall inside the store or the menu icons.
  - Contacts, GPS track, health history (`0x22000..0x42000`) and the OEM resources stay byte-for-byte the same.
- **Interrupted transfers:**

| What happens | Result |
|---|---|
| A transfer is cut | The `PENDING` entry is never shown, and counts as free space |
| The image is corrupt | Refused by CRC on the last block |
| Header aimed outside the store, at a misaligned address, or over an installed app | Refused on the first block, before any erase |

- **Nothing runs at boot.** `tests/boot_safety.rs` counts 0 instructions of any mod during boot and the following 60 s, with `app-host` included.
- **Running an app:**
  - Apps run only while open, inside `xip()`: the PC limit is opened per call, as in Doom.
  - Before an app opens, its CRC, ABI and callbacks (inside its own image) are checked.
  - Installs and removals are refused while an app is running.
- **PSRAM:** the app's block is freed on close and within 100 ms of the screen leaving "on". The firmware frees its screen buffers 500 ms later with no app block live (doc 01 §5).
- **Risks still open:**
  - **XIP during a firmware flash write (on the watch):** if the firmware erases or writes the external flash from another task while an app executes from it, the app could crash. That would be a reset, not a brick. Doom has the same exposure and was not seen to fail.
  - **Hangs:** a hung app does not reset the watch by itself. Holding the top button ~8 s does (doc 07).
