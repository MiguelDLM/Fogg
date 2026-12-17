#!/usr/bin/env python3
"""Mirada: empties the eyes of src/original.jpg -> src/background.png (932 x 932).

The picture's eyes have their iris and pupil drawn in. Each eye opening is bounded by the upper lid's
grey band (its lower edge) and the lower black line, both straight. Their edges are measured in the
clean part of the eye (the white away from the iris), fitted as lines and followed to the inner corner;
every column on the iris side is repainted with the clean reference column's own profile (shade under
the lid, white, the edge of the lower line), shifted along the lid line. Nothing is blurred: every
repainted pixel is a copy of one of the picture's own pixels.
"""
import os

import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
W = 932                                  # 2 x the screen, so the drawn pupils stay sharp
SRC = 420                                # the coordinates below are in px of the 420 px original
SOURCE = "traced.png"                    # vector.svg (VectorCraft trace of original.jpg, 6 colours) at 932
FADE = 1                                 # working px; flat colours need no fade (a fade leaves a soft patch)
LID_PX = 7                               # working px of the lid band repainted above its edge

# per eye: clean columns (picture px of original.jpg) where the white has no iris, the reference
# column, and the side of the iris (+1 = towards larger x)
EYES = [dict(clean=(92, 118), ref=118, side=+1, xmax=178),
        dict(clean=(300, 324), ref=318, side=-1, xmax=228)]


def edges(lum, x):
    """In column x: the lid band's lower edge (first rise above 180 below the band) and the lower
    line's top edge (last pixel above 200 before the line), picture px of the working size."""
    col = lum[:, x]
    y = int(np.argmax(col > 240))       # some white in the eye
    t = y
    while t > 0 and col[t - 1] > 180:
        t -= 1
    b = y
    while b < len(col) - 1 and col[b + 1] > 200:
        b += 1
    return t, b + 1


def main():
    k = W / SRC
    im = Image.open(os.path.join(HERE, SOURCE)).convert("RGB").resize((W, W), Image.BICUBIC)
    p = np.asarray(im, float)
    lum = p.mean(axis=2)
    out = p.copy()
    for e in EYES:
        xs = np.arange(int(e["clean"][0] * k), int(e["clean"][1] * k) + 1)
        # rows of the eye only: look between y 175 and 230 of the original
        sub = lum[int(175 * k):int(232 * k)]
        tb = np.array([edges(sub, x) for x in xs], float) + int(175 * k)
        lt = np.polyfit(xs, tb[:, 0], 1)
        lb = np.polyfit(xs, tb[:, 1], 1)
        ref = int(e["ref"] * k)
        rt, rb = np.polyval(lt, ref), np.polyval(lb, ref)
        x = ref - FADE * e["side"]              # fade in over FADE columns of the clean part: no seam
        end = int(e["xmax"] * k)
        while (x - end) * e["side"] <= 0:
            t, b = np.polyval(lt, x), np.polyval(lb, x)
            if b - t < 1:
                break
            for y in range(int(np.floor(t)) - LID_PX, int(np.ceil(b)) + 2):
                # the reference column's pixel at the same place relative to the lid and line; above
                # the lid edge, the band itself (it covers what was left of the iris under it)
                if y < t:
                    yr = rt + (y - t)
                else:
                    yr = rt + (y - t) / (b - t) * (rb - rt)
                y0 = int(np.floor(yr))
                w = yr - y0
                c = p[y0, ref] * (1 - w) + p[y0 + 1, ref] * w
                # coverage of the row by the opening (soft at the lid edge and the line)
                a = np.clip(b - y, 0, 1) * min(1.0, ((x - ref) * e["side"] + FADE) / FADE)
                out[y, x] = out[y, x] * (1 - a) + c * a
            x += e["side"]
        print(f"eye: lid y = {lt[0]:.3f} x + {lt[1]:.1f}, line y = {lb[0]:.3f} x + {lb[1]:.1f}, "
              f"repainted to x {x} (working px)")
    Image.fromarray(np.clip(out, 0, 255).astype(np.uint8)).save(os.path.join(HERE, "background.png"))


if __name__ == "__main__":
    main()
