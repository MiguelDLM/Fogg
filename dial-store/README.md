# Fogg dial store

Dials published to the phone app's **Dial store** (Dials → store icon). Each one is built from source here,
signed in CI and served from `https://migueldlm.github.io/Fogg/dials/`.

| Path | What |
|---|---|
| [`ARTWORK.md`](ARTWORK.md) | **How to ask an image generator for a dial's artwork**: the prompt, the three images, the delivery |
| [`GUIDE.md`](GUIDE.md) | **How to make a dial**: elements, design conversion, fonts, animations, size, checking, publishing |
| `dials/<id>/` | One dial: `dial.txt`, `build.py`, `src/`, `preview.png` |
| `tools/dialkit.py` | Shared drawing and packaging code the dials' `build.py` use |
| `tools/render.py` | Draws a dial with the real Thunder firmware in jlufw-emu; makes `preview.png` |
| `tools/store.py` | Builds every dial and the (signed) `index.json` |
| `fonts/` | Fonts licensed for bundling (OFL), with their sources |

| Dial | Version | Elements | Size |
|---|---|---|---|
| `time-circuits` | 1 | 17 (animated flux capacitor, battery and steps gauges, 7/14-segment date and time, pulse, connection LED) | 852 228 B (87 % of the slot) |

Requirements: Python 3.12 with Pillow, NumPy and SciPy (CI pins the versions in
`.github/workflows/dial-store-pages-deploy.yml`). `render.py` also needs the local firmware files listed in its help.
