#!/usr/bin/env python3
"""SVG silhouettes -> green PNGs with alpha, what `build.py` packs as RGBA5658-RLE images.

    python3 apps/omnitrix/siluetas/render.py            # every *.svg here -> *.png next to it

The shape is whatever the SVG fills (any colour); only its coverage is used. Inkscape rasterizes it at
4x and the result is averaged down, so the edges get alpha (anti-aliasing) and the silhouette blends
with the black screen. The PNGs are committed: the store's CI builds the app without Inkscape.
"""
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
GREEN = (0x46, 0xFF, 0x5A)
SS = 4


def render(svg: Path):
    w, h = (int(float(v)) for v in (attr(svg, "width"), attr(svg, "height")))
    with tempfile.TemporaryDirectory() as t:
        big = Path(t) / "big.png"
        subprocess.run(["inkscape", str(svg), "--export-type=png", f"--export-filename={big}",
                        f"--export-width={w * SS}", f"--export-height={h * SS}",
                        "--export-background-opacity=0"], check=True, capture_output=True)
        alpha = Image.open(big).convert("RGBA").getchannel("A").resize((w, h), Image.Resampling.BOX)
    # Alpha below 1/16 adds literal runs to the RLE and is invisible on the AMOLED: dropped.
    alpha = alpha.point(lambda a: 0 if a < 16 else (255 if a > 239 else a))
    out = Image.new("RGBA", (w, h), GREEN + (0,))
    out.putalpha(alpha)
    dst = svg.with_suffix(".png")
    out.save(dst)
    print(f"{dst.name}: {w}x{h}")


def attr(svg: Path, name: str) -> str:
    import re
    m = re.search(rf'<svg[^>]*\s{name}="([0-9.]+)"', svg.read_text())
    if not m:
        sys.exit(f"{svg.name}: <svg> needs a numeric {name}")
    return m.group(1)


if __name__ == "__main__":
    for s in sorted(HERE.glob("*.svg")):
        render(s)
