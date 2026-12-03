#!/usr/bin/env python3
"""Packs a species' sprites for the phone app, which sends them to the watch's Mascota app.

    python3 pack_species.py magdymon "Magdymon"

Reads art/<species>/<sprite>.png (native pixel art, from extract_sheet.py) and writes, into
dial-sender/app/src/main/assets/pets/<species>/:
  <sprite>.png   the native image, for the phone's own screens;
  <sprite>.rle   the image scaled SCALE times (nearest neighbour) as RGBA5658-RLE, exactly as
                 apps/sdk/build.py encodes `rle` images: every row its own stream, in order, because the
                 watch's GPU reads them in sequence (AGENTS.md);
  species.json   id, name, scale, and per sprite w, h (scaled) and the RLE size in bytes.
The phone puts one .rle after the 128-byte header (mascota/main.c) and sends it as the app's data.
"""
import json
import sys
import tempfile
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent.parent / "sdk"))
import build  # noqa: E402  (apps/sdk/build.py: the RLE encoder)

SPRITES = ["egg", "baby", "baby_chubby", "child", "child_chubby",
           "teen_athletic", "teen_balanced", "teen_chubby",
           "adult_athletic", "adult_balanced", "adult_chubby"]
SCALE = 3
DATA_MAX = 32768 - 4 - 128      # the app's data area, less the length word and the header
OUT = HERE.parents[3] / "dial-sender" / "app" / "src" / "main" / "assets" / "pets"


def main(species, name):
    src = HERE / species
    out = OUT / species
    out.mkdir(parents=True, exist_ok=True)
    index = {"id": species, "name": name, "scale": SCALE, "sprites": {}}
    with tempfile.TemporaryDirectory() as tmp:
        for s in SPRITES:
            im = Image.open(src / f"{s}.png").convert("RGBA")
            im.save(out / f"{s}.png")
            big = im.resize((im.width * SCALE, im.height * SCALE), Image.NEAREST)
            path = Path(tmp) / f"{s}.png"
            big.save(path)
            w, h, blob = build.rgba5658_rle_blob(path)
            if len(blob) > DATA_MAX:
                sys.exit(f"{s}: {len(blob)} B do not fit the app's data ({DATA_MAX} B)")
            (out / f"{s}.rle").write_bytes(bytes(blob))
            index["sprites"][s] = {"w": w, "h": h, "size": len(blob)}
            print(f"{s:16s} {w}x{h}  {len(blob)} B")
    (out / "species.json").write_text(json.dumps(index, indent=1) + "\n")
    print(f"wrote {out}")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2])
