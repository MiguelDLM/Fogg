# Making dials for the Fogg dial store (guide for agents)

This guide takes you from a design to a dial in the phone app's **Dial store**. It is based on
building `dials/time-circuits/`, the reference dial: read its `build.py` next to this guide.
`dials/police-box/` is a second example: upright DSEG, two animations (a rotating crop and a light
pulse), numbers moved off a curved gauge, and a sign that lights up while connected (`BLK_CONN`).
Evidence tags follow `AGENTS.md`: **[E]** means checked in `jlufw-emu` with the stock Thunder V006
firmware, **[H]** means seen on the watch.

## 1. What a dial is

| Limit | Value | Source |
|---|---|---|
| Screen | 466 × 466 round AMOLED (Kronos Thunder) | firmware doc 03 |
| Size | **983 040 B** (`0xF0000`), the one custom slot at `0x4A4000` | firmware doc 03 §5 |
| Elements | at most **24**, including the preview | firmware doc 03 §3 |
| Frames per element | at most **24** | `DIAL_FORMAT_GUIDE.md` §3.1 |
| Preview | 280 × 280, element 0, shown in the watch's dial picker | |

A dial is one `.bin` file: a header, one 20-byte descriptor per element, a frame-size table, then
RLE-compressed frames. `dial-designer/public/comp_decomp.py` compiles it from PNGs plus
`dial_desc.json`; `dialkit` writes both for you. Sending a dial replaces the watch's custom dial,
because there is only one slot.

## 2. Workflow

```bash
cp -r dial-store/dials/time-circuits dial-store/dials/my-dial    # or start from scratch
$EDITOR dial-store/dials/my-dial/{dial.txt,build.py}
python3 dial-store/dials/my-dial/build.py                        # -> build/dial.bin + size report
python3 dial-store/tools/render.py dial-store/dials/my-dial -o /tmp/a.png time=2026-01-05T09:07:03 steps=0 hr=105 batt=4
python3 dial-store/tools/render.py dial-store/dials/my-dial --preview   # writes preview.png, rebuilds
python3 dial-store/tools/store.py /tmp/store-out                  # what CI will publish (unsigned)
```

To publish, push to `main`. The workflow `.github/workflows/dial-store-pages-deploy.yml` builds every
dial, signs the index and deploys it to `https://migueldlm.github.io/Fogg/dials/`.

A dial directory holds:

| File | Committed | What |
|---|---|---|
| `dial.txt` | yes | `id` (`[a-z0-9-]`, never changes), `name`, `version`, `author`, `screen`, `about`, `about_es`; optionally `family`, `variant`, `variant_es` for variants of one design (all three; at least two dials per family): the app shows them as one tile with a selector of the variant labels (`time-lord` / `time-lord-dual`: "1 zone" / "2 zones"). |
| `build.py` | yes | Makes the layers with `dialkit` and calls `Dial.finish()`. It must be deterministic: no clock, no unseeded randomness. |
| `src/` | yes | Design and other sources. Only what you have the right to publish (§10). |
| `preview.png` | yes | 280 × 280, made by `render.py --preview`. CI cannot run the emulator, so it is committed. |
| `build/` | no | Layers, `dial_desc.json`, `dial.bin` |

A dial with a `BLK_ANIM` / `BLK_ANIMPART` also gets an animated preview (`<id>-<version>.webp`, `preview_anim` in the index), which the app plays in the store. `store.py` builds it from `preview.png` and the animation frames in the `.bin`, so there is nothing to commit for it. It is only right if `preview.png` shows the animation on frame 0, which it does when the background matches frame 0 (§6).

## 3. Elements (`Dial.add(type, frames, x, y, name, alnx, ctx)`)

Elements are drawn **in the order they are added; the first is at the bottom**. `finish()` puts the
preview first. Use this order: background → animations → gauges → numbers and text → small icons.

| Type | Frames | Behaviour |
|---|---|---|
| `BLK_BGIMG` | 1 | 466 × 466 at (0, 0), RGB. Everything static goes here, including labels and the hour colon. |
| `BLK_HOUR` / `BLK_MIN` / `BLK_SEC` | 10 (digits 0–9) | [E] Two digits with a leading zero. The hour follows the watch's 12/24 h setting. |
| `BLK_AMPM` | 2 (AM, PM) | [E] Not drawn in 24 h mode, so draw an unlit version in the background. |
| `BLK_DAY` | 10 | [E] Two digits, leading zero. |
| `BLK_MONTH` | 10 or **12** | [E] With 12 frames it is the month **name**, frame 0 = January. With 10 it is two digits. |
| `BLK_YEAR` | 10 | [E] **Four** digits. |
| `BLK_WEEKD` | 7 | Frame 0 = **Sunday** (firmware doc 03). jlufw-emu always showed frame 4, so this is not checked in the emulator. |
| `BLK_STEPS` | 10 | [E] No leading zeros, 1 to 5+ digits. |
| `BLK_PULS` | 10 | [E] 1 to 3 digits; `0` when there is no reading. |
| `BLK_BATTP` (0x26) | 11 (0–9, `%`) | [E] "NN%", 1 to 4 characters. Use it for the battery number. `BLK_BATTN` (0x12) did not draw the percentage in the emulator (one frame for 88 %); avoid it. |
| `BLK_BATTS` | 6 | [E] Battery level: ≤5, ≤20, ≤40, ≤60, ≤80, ≤100 %. |
| `BLK_PROG2` | 11 | [E] Steps against the daily goal: frame = 10 % steps, capped at 10. `BLK_PROG3` is distance, `BLK_PROG1` calories. |
| `BLK_CONN` | 2 | 0 = disconnected, 1 = connected (format guide). jlufw-emu did not change frame when connected: check on the watch. |
| `BLK_ANIM` | 2–24 | Loops continuously. `ctx` = frame time in **20 ms** units; **0 draws nothing** (doc 05). |
| `BLK_ARMH` / `BLK_ARMM` / `BLK_ARMS` | 1 | [E] A hand pointing up (RGBA, `comp=0`), rotated by the firmware about (`posx`, `posy`) = (233, 233). The pivot inside the image is **`cty` = its x from the left edge, `ctx` = rows from it to the last row, `h − 1 − y`** (not x / y from the top-left; `h − y` puts the hand 1.3 px off). The rotation is not antialiased. jlufw-emu showed the second hand at a fixed angle. Example: `dials/time-lord/build.py` `add_hand`. |
| `BLK_BIGYO` | 1 | The centre cap, drawn above the hands when it comes after them. |
| `BLK_WEAT`, `BLK_TEMP`, `BLK_CALOR`, `BLK_DIST`, … | see `DIAL_FORMAT_GUIDE.md` | Not used by a store dial yet: check them in the emulator before relying on them. |

**Numbers** are drawn as one frame per character, side by side, with **no spacing**: the pitch is
the frame width. `alnx` anchors the group:

| `alnx` | `x` is the group's |
|---|---|
| `9` or `0` | left edge |
| `10` | centre |
| `12` | right edge |

Use the right edge or the centre for any value whose length changes (steps, pulse, battery), and
check the longest value fits (`100%`, `12345`, `105`).

**RGBA vs RGB.** An RGBA array becomes RGBA5658 and is blended over whatever is below. An RGB array is
opaque RGB565. Use RGB for anything that covers a full rectangle (background, animation crops,
LEDs), because it is smaller and has no edge artefacts.

The stock firmware **never rotates or scales** number elements: it lays the frames out in one row
(firmware doc 03 §6 [L]).

**Inclined numbers (Fogg firmware).** When a design prints a value along a gauge or at an angle, keep
it there:

```python
from dialkit import slant_frames, slant_step
dx, dy = slant_step(pitch, deg)          # deg: reading direction, 0 = right, positive = clockwise
frames = slant_frames(cap_frames(chars, FONT, cap, w, h, INK), deg)   # glyphs turned in their frames
dial.add("BLK_BATTP", frames, ax, ay, "batt_pct", alnx=1 | 16, ctx=dx, cty=dy)
```

- Only steps, pulse, calories and battery % (`SLANT_TYPES`). The `dial-ext` mod of the Fogg
  firmware draws glyph `i` at `anchor + (i − k) × (ctx, cty)`.
- `alnx` picks `k`: first glyph (1, left), middle (2) or last (4); add 16 to anchor at mid-height.
  Anchor the first glyph next to a label so longer values grow away from it (Tour Vehicle).
- They keep their place in the dial's order: elements listed after them (hands, centre cap) are drawn
  over them. (Fogg firmware up to 1.2.0 drew them after the whole dial, over the hands.)
- A stock firmware shows the same turned glyphs side by side, one frame width apart. The dial still
  works, but it looks best on Fogg firmware.
- `render.py` adds `mods=dial-ext` by itself for such a dial, and the emulator then runs 92 s
  before drawing, past the mod's quiet period after boot.

**Second time zone (Fogg firmware 1.2.0).** A dial can show the time of the **first city of the
watch's world clock** (the user adds it in the app: World clock). There is no choice of city in the
dial: it is always that one. A stock or older firmware draws none of these elements, so put nothing
in the background that only makes sense with them (a label such as "TOKYO" is the name element's
job).

| Type | Frames | Behaviour |
|---|---|---|
| `BLK_ZONEH` | 10 | [E/T] The city's hour, two digits with a leading zero, in the watch's 12/24 h. |
| `BLK_ZONEM` | 10 | [E/T] The city's minutes. |
| `BLK_ZONEAP` | 2 | [E/T] 0 = AM, 1 = PM; not drawn in 24 h mode, like `BLK_AMPM`. |
| `BLK_ZONED` | 3 | [E/T] The city's day against yours: 0 = the day before, 1 = the same day, 2 = the day after ("-1", "", "+1"). |
| `BLK_ZONEARMH` / `BLK_ZONEARMM` | 1 | [E/T] Hour / minute hand with the city's time, as `BLK_ARMH` / `BLK_ARMM` (same image rules and pivot). Without a city they show the watch's own time. **Fogg 1.3.0.** Keep `BLK_ARMS` for the seconds (the same in every zone). Example: `dials/time-lord-dual`. |
| `BLK_ZONEN` | 1 | [E/T] The city's name, in the watch's **system font** (one size: capitals 26 px, line 51 px; no colour but one, no styling). Add it with `dial.zone_name(x, cap_y, w, color, alnx=10)`. |

```python
small = cap_frames(digits, FONT, 34, 28, 44, ORANGE)
dial.add("BLK_ZONEH", small, 170, 260, "zone_hour")      # same placement rules as BLK_HOUR
dial.add("BLK_ZONEM", small, 240, 260, "zone_min")
dial.add("BLK_ZONED", cap_frames(["-1", "", "+1"], FONT, 14, 24, 20, ORANGE), 300, 262, "zone_day")
dial.zone_name(233, 322, 220, ORANGE, alnx=10)           # centred at x 233, capitals from y 322
```

- Nothing of the second zone shows while the world clock has no city, nor in the first 90 s after
  the watch starts (the mod's quiet period).
- `render.py` adds `mods=dial-ext` and a city by itself: `tz=4` (the watch at UTC+1) and
  `zone=36:Tokyo` (UTC+9). Check other cases with `zone=-20:New York`, `h12=0`, `time=…`.
- `store.py` marks such a dial `"fogg": "1.2.0"`, and the app warns before sending it to an older
  watch.

## 4. From a flat design to layers

Better than converting a flat design: ask the image generator for an empty background and a sheet of
separate parts, as [`ARTWORK.md`](ARTWORK.md) explains (the prompt, the files, how to cut them). This
section is for when only a flat design exists.

Designers (and image generators) give a flat picture with sample values printed in it. For each
value:

1. **Crop to the screen.** Find the circle that should be the screen edge and crop to its bounding
   box. Time Circuits keeps the tick ring and drops the metal bezel, because the watch already has
   one: `CROP = (124, 124, 1924, 1924)` of a 2048 px picture. Then use `design_crop()`.
2. **Erase the printed value.**
   - LCD panels and other smooth areas: `coons_fill(base, box)` builds a surface from the box border.
     It ignores glow touching the border.
   - Text on texture (metal, photos): build a mask of the glyph pixels on the full-size design,
     dilate it, map it with `mask_to_screen()`, then call `inpaint(base, mask, noise=5)`. Exclude
     icons that must stay (the shoe next to the steps).
3. **Draw the unlit state into the background**: ghost segments (`ghost()`), dark gauge bars
   (`Arc.draw_background`), an LED turned off. Then a missing value (24 h AM/PM, 1-digit steps)
   still looks like the device.
4. **Draw the lit state as the element**, in exactly the same geometry as the ghost, so the lit
   segments cover it.
5. **Measure, don't eyeball.** Read positions off a grid overlay of the design, then convert:
   `screen = (design − crop) × 466 / crop_size`. To find a gauge's angles and radii, use polar
   statistics of its pixels around the screen centre. Time Circuits' arcs are 41°, not the 60° a quick
   look suggested.

## 5. Typography

- **Use only fonts under a licence that allows bundling, and commit them to `dial-store/fonts/`**
  with their licence (`fonts/README.md`). A font on your machine (Arial, Helvetica…) is not
  automatically free to publish. Good sources:
  - [DSEG](https://github.com/keshikan/DSEG) (OFL): 7- and 14-segment, already here.
  - Google Fonts / [Noto](https://github.com/notofonts) (OFL): Noto Sans Bold is already here.
- **Match the design's slant.** DSEG comes italic (`SEG7`, `SEG14`) and upright (`SEG7_UP`, `SEG14_UP`).
  Same advance and glyph height in both. Time Circuits is italic; Police Box is upright.
- **DSEG specifics:**
  - The advance is **0.816 × the size**, and glyphs fill the cell; `seg_geom(size)` returns the frame.
  - `8` (DSEG7) and `~` (DSEG14) light every segment: use them for the ghost.
  - `!` is a blank cell: pad names (`"!" + "MONDAY"`) so they sit on whole ghost cells.
  - The italic glyphs touch the cell edges, so keep the glow small (radius about 0.9 px).
- **Size:** glyphs under about 15 px tall (weekday names) are the smallest that stay readable on the
  watch. Below that, use plain uppercase sans text.
- **Printed numbers:** use `print_frames()` with tabular digits (all the same width), a 0.8 px shadow,
  and `%` scaled to 0.8.
- **Character sets:** month and weekday names are ASCII uppercase in Time Circuits. For Spanish
  names, add the frames (`ENE … DIC`, `DOMINGO … SÁBADO`) as a separate dial or a variant. The watch's
  language does not switch dial frames.

## 6. Animations

- **Animate a small region.** Crop the region from the finished background (Time Circuits: 72 × 82)
  and make every frame from that crop, so the edges match. **Set the background's region to frame 0**,
  so the dial looks right before the first tick and the frames never show a seam.
- **Animate light, not geometry.** Split the crop into what emits light (bright, saturated pixels,
  blurred) and the rest. Build a dim base, then per frame `dim + (original − dim) × intensity(x, y, k)`.
  Moving the intensity along a path (distance from a hub) reads as motion.
- **Timing:** 8 frames × `ctx = 4` (80 ms) is a 0.64 s loop. Smooth effects need 6–12 frames.
- **Cost:** every frame is stored. A 72 × 82 RGB frame is about 11 KB after RLE.
  - Full-screen animations do not fit the slot.
  - The battery cost of continuous redraws on the watch has not been measured.

## 7. Size budget

The RLE compresses only runs of **identical** RGB565 pixels (3 or more). Noise, gradients and soft
glow make every pixel a literal (about 2 B/px for RGB, 3 B/px for RGBA, plus row headers).
`Dial.finish()` prints the bytes of each element. Time Circuits, v1:

| Element | Bytes | Why |
|---|---|---|
| background 466² (RGB, photographic) | 304 588 | texture: few runs |
| preview 280² | 111 044 | photographic |
| flux animation, 8 frames of 72 × 82 | 90 400 | photographic crop |
| month names, 12 frames | 68 864 | glow around every segment |
| steps arc, 11 RGBA frames | 52 532 (120 772 in the first build) | the per-pixel radial gradient and the wide glow were removed |
| hours / minutes, 10 frames of 50 × 65 each | 41 504 each | the same digits are stored twice: the format cannot share frames between elements |
| total | 852 228 (87 %) | |

What helps:
- Flat colour inside shapes, with only a 1–1.5 px edge ramp.
- A glow that is short, with its faint tail cut (`ga > 0.08`).
- Fewer animation frames.
- Opaque RGB for crops.

Smoothing or posterising a noisy background also helps. Keep about 5 % headroom below the slot.

## 8. Checking it

`tools/render.py` runs `firmware/customizer/crates/jlufw-emu/examples/dial_render.rs`: the real
firmware draws the `.bin` and the frame is saved as a PNG. It needs the local, uncommitted Thunder V006
`.ufw`, the pi32v2 toolchain and the G6 UI pack (see the script's help).

Render at least these states and look at each one:

| State | Catches |
|---|---|
| `h12=1` and `h12=0`, `time=…T23:59:59` and `T00:00:00` | AM/PM handling, widest hour |
| `steps=0`, `steps=12345` | empty gauge, longest number against neighbours |
| `batt=4`, `batt=17`, `batt=100` | low-battery colours, "100%" width |
| `hr=0`, `hr=105` | missing and 3-digit pulse |
| a long month name (`MAY` in DSEG14 looks odd) and every weekday frame (look at `build/weekday.png`) | glyph shapes |
| `ticks=0`, `ticks=1000`, `ticks=1500` | the animation advances and has no seam. The emulator's animation steps are coarse: `ticks=160` showed no change on either reference dial, `1000` did. Compare the animation's box between renders rather than looking. |

Emulator caveats:
- The weekday frame is stuck.
- `conn=` does not change `BLK_CONN`.
- `dial_render` sets `GUI+976 = 1` itself; without it every colour comes out blue or black (`AGENTS.md`).
- The first time a dial is on the watch, note what it shows **[H]**: weekday, connection LED, colours,
  readability.

## 9. Publishing

1. Set `dial.txt`. **Raise `version` whenever the `.bin` or `preview.png` changes.** CI stops when
   the version went down or `preview.png` changed without a new version. With the same version, CI
   keeps the published `.bin` (downloaded and checked against the previous index) and only warns if
   its rebuild differs: a rebuild is not bit-identical across CI machines, because Pillow and NumPy
   round differently on different CPUs. So an unversioned change is never published.
2. Run `render.py --preview` after the last visual change, then `store.py` locally.
3. Push to `main`. The workflow:
   - pins Pillow, NumPy and SciPy;
   - builds every dial and signs `index.json` with `STORE_SIGNING_KEY`, the same key as the app store;
   - deploys to `gh-pages:/dials`.
4. In the phone app, open Dials: the Store tab (`DialStorePane`) shows two dials per row, animated
   when they have an animation; tapping one shows it large.
   - The app verifies the signature, the serial, the `"kind": "dials"`, and each file's SHA-256 and
     dial header.
   - **Download** keeps the dial in the Dials list (`files/user_dials/<name>.bin`).
   - **Send to watch** also sends it over key 0701.

Index format and checks: `tools/store.py` docstring and `ble/DialStore.java`.

A dial can also arrive outside the store. **Share** a `.bin` to Fogg, or **Open with** Fogg, from a chat or a file manager: `OpenFileActivity` recognises it by its bytes (`ble/FoggFile.java`: dial header and descriptors, `.ufw` header CRCs, `FPK1` for apps), keeps it in Dials and offers to send it. Firmware goes to the Device screen's update check, and apps to the app store.

## 10. Rules

- **No blurry patches:** never leave a smeared or blurred area where a value or a part was
  removed. Recreate the area (§4, step 3) or ask for clean artwork ([`ARTWORK.md`](ARTWORK.md)).
- **Licences:** only fonts and artwork you may publish. A design based on a film, brand or game may
  be fine for personal use but not for a public store. Ask the user before publishing it.
- **Personal data:** none in designs (photos, names, QR codes, real MACs).
- **Vendor dials:** never commit vendor dials (`*.bin` is gitignored) or vendor UI captures as sources.
- **`comp_decomp.py` under NumPy 2:** before 2026-12-13 it lost red and green (`uint8 << 11`), so
  every dial compiled with NumPy ≥ 2 came out blue. The three copies are fixed. Check: a decompiled
  then recompiled OEM dial must be byte-identical.
- **Don't trust the format guide's numbers blindly:** several of its frame counts were wrong
  (`DIAL_FORMAT_GUIDE.md` §3.1). Check new element types in the emulator and add what you learn to
  §3 of this guide.

## 11. Checklist

- [ ] `dial.txt` complete, `id` new and stable, `version` raised
- [ ] `build.py` runs from any working directory and is deterministic
- [ ] ≤ 24 elements, ≤ 24 frames each, `.bin` ≤ 95 % of the slot
- [ ] Every printed value removed from the background; unlit state drawn
- [ ] Longest and shortest values rendered; 12 h and 24 h rendered
- [ ] Animation background = frame 0; `ctx > 0`
- [ ] `preview.png` from the emulator, after the last change
- [ ] Fonts and artwork licensed for publishing; licence files committed
- [ ] `store.py` builds the index locally without errors
