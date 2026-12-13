#!/usr/bin/env python3
"""Sentinel: the dial built from src/design.jpg (2048 x 2048). Run: python3 build.py -> build/dial.bin

The printed values (time, PM, date, pulse, battery %, steps) are removed from the brushed-metal face
and drawn again as elements. Coordinates in on_screen() / box_on_screen() calls are pixels of the
2048 px design; everything else is screen pixels (466). Positions come from connected components of
the light pixels and from polar statistics around the centre (1024, 1024).
"""
import os
import sys

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage as nd

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tools"))
from dialkit import (FONTS, SS, Dial, Slot, cap_frames, composite, design_crop, down,  # noqa: E402
                     inpaint, mask_to_screen, slant_frames, slant_step)

CROP = (334, 334, 1714, 1714)          # r = 690: the face and its tick ring, inside the riveted bezel
K = 466 / (CROP[2] - CROP[0])
REGULAR = os.path.join(FONTS, "Lato-Regular.ttf")

SILVER, SHADOW = (238, 238, 235), (18, 18, 16)
CREAM, CREAM_DIM = (230, 225, 215), (205, 199, 188)
BAR, BAR_LOW, BAR_EMPTY = (203, 188, 168), (226, 120, 60), (210, 70, 50)
GROOVE, GROOVE_EDGE = (68, 68, 64), (150, 141, 124)


def on_screen(x, y):
    return ((x - CROP[0]) * K, (y - CROP[1]) * K)


def polar(th, r):
    """Screen point of the design point at angle th (degrees) and radius r around the centre."""
    return on_screen(1024 + r * np.cos(np.radians(th)), 1024 + r * np.sin(np.radians(th)))


def main():
    src = os.path.join(HERE, "src", "design.jpg")
    big = np.asarray(Image.open(src).convert("RGB")).astype(int)
    R, G, B = big[..., 0], big[..., 1], big[..., 2]
    light = (R > 150) & (G > 140) & (B > 120)
    base = design_crop(src, CROP)
    dial = Dial(HERE)
    yy, xx = np.mgrid[0:big.shape[0], 0:big.shape[1]]
    r = np.hypot(xx - 1024, yy - 1024)

    # --- remove the printed values -----------------------------------------------------------------
    m = np.zeros(big.shape[:2], bool)
    for x0, y0, x1, y1 in ((660, 870, 1390, 1085),     # time and colon
                           (975, 1104, 1072, 1148),    # PM
                           (730, 1178, 1315, 1236),    # date
                           (955, 1304, 1025, 1358)):   # "72"
        m[y0:y1, x0:x1] = True
    g = np.zeros_like(m)
    g[630:800, 640:800] = True                         # "88%" along the battery slot
    g[610:800, 1250:1430] = True                       # "8,800" along the steps slot
    m = (m | (g & (r > 395) & (r < 448))) & light
    m = nd.binary_dilation(m, iterations=7)
    inpaint(base, nd.binary_dilation(mask_to_screen(m, CROP), iterations=1), iters=1200, noise=3.0,
            smooth_start=True)

    # --- the heart icon moves 30 px of the design to the left, so "105" fits before "BPM" -------------
    hx0, hy0 = [int(v) for v in on_screen(886, 1302)]
    hx1, hy1 = [int(np.ceil(v)) for v in on_screen(948, 1361)]
    heart = base[hy0:hy1, hx0:hx1].copy()
    hm = np.zeros(big.shape[:2], bool)
    hm[1306:1357, 890:944] = True
    hm &= light
    inpaint(base, nd.binary_dilation(mask_to_screen(nd.binary_dilation(hm, iterations=4), CROP), iterations=1),
            iters=600, noise=3.0, smooth_start=True)
    shift = int(round(30 * K))
    hl = heart.mean(axis=2)
    alpha = np.clip((hl - 110) / 60, 0, 1)[..., None]          # the light heart, not its dark surround
    dest = base[hy0:hy1, hx0 - shift:hx1 - shift]
    base[hy0:hy1, hx0 - shift:hx1 - shift] = dest * (1 - alpha) + heart * alpha

    # --- gauges: a slot between r = 468 and 518 px of the design, a bar between 480 and 505 ----------
    left_span, right_span = (-163.5, -118.5), (-61.5, -16.5)
    rg, rb = (468 * K, 518 * K), (480 * K, 505 * K)
    for span in (left_span, right_span):
        Slot(span, rg).background(base, GROOVE, GROOVE_EDGE, edge_w=1.2)
    batt_bar = Slot(left_span, rb, start="a0")     # fills from the bottom, as in the design
    steps_bar = Slot(right_span, rb, start="a0")   # fills from the top

    # --- time: light silver digits ---------------------------------------------------------------------
    cap_t = int(round(191 * K))                     # 64 px
    tw, th_ = 55, cap_t + 10
    time_y = int(round(on_screen(0, 880)[1])) - 5
    hour_x, min_x = 112, 245
    digits = [str(i) for i in range(10)]
    tframes = cap_frames(digits, REGULAR, cap_t, tw, th_, SILVER, shadow=SHADOW)
    col = Image.new("L", (466 * SS, 466 * SS), 0)
    d = ImageDraw.Draw(col)
    for cy in (199.9, 233.7):
        cx, rr = 232.8, 5.6
        d.ellipse([(cx - rr) * SS, (cy - rr) * SS, (cx + rr) * SS, (cy + rr) * SS], fill=255)
    cm = np.asarray(col, float) / 255
    composite(base, down(np.dstack([np.zeros(cm.shape + (3,)) + SILVER, cm * 255])), 0, 0)

    # date separators
    cap_d = 15
    dh = cap_d + 8
    date_y = int(round(on_screen(0, 1184)[1])) - 4
    dots = Image.new("L", (466 * SS, 466 * SS), 0)
    dd = ImageDraw.Draw(dots)
    for x in (186.7, 271.5):
        cy = date_y + dh / 2
        dd.ellipse([(x - 1.7) * SS, (cy - 1.7) * SS, (x + 1.7) * SS, (cy + 1.7) * SS], fill=255)
    dm = np.asarray(dots, float) / 255
    composite(base, down(np.dstack([np.zeros(dm.shape + (3,)) + CREAM_DIM, dm * 255])), 0, 0)

    # --- the lens: its blue light breathes (10 frames x 120 ms) -------------------------------------
    lx0, ly0 = [int(v) for v in on_screen(1022 - 92, 621 - 92)]
    lx1, ly1 = [int(np.ceil(v)) for v in on_screen(1022 + 92, 621 + 92)]
    lens = base[ly0:ly1, lx0:lx1].astype(float)
    blue = np.clip((lens[..., 2] - lens[..., 0] - 30) / 120, 0, 1) * np.clip((lens.max(axis=2) - 60) / 140, 0, 1)
    blue = np.clip(nd.gaussian_filter(blue, 1.2) * 1.4, 0, 1)[..., None]
    dim = lens * (1 - 0.6 * blue)
    breath = [0.62 + 0.55 * (1 - np.cos(2 * np.pi * k / 10)) / 2 for k in range(10)]   # 0.62 .. 1.17
    lens_frames = [np.clip(dim + (lens - dim) * k, 0, 255) for k in breath]
    base[ly0:ly1, lx0:lx1] = lens_frames[0]

    # --- elements, bottom to top -------------------------------------------------------------------------
    dial.add("BLK_BGIMG", base, 0, 0, "bg", alnx=0)
    dial.add("BLK_ANIM", lens_frames, lx0, ly0, "lens", ctx=6)

    levels = (0.05, 0.2, 0.4, 0.6, 0.8, 1.0)
    colours = (BAR_EMPTY, BAR_LOW, BAR, BAR, BAR, BAR)
    dial.add("BLK_BATTS", [batt_bar.lit(f, c, inset=0.3) for f, c in zip(levels, colours)],
             *batt_bar.box[:2], "batt_bar")
    dial.add("BLK_PROG2", [steps_bar.lit(k / 10, BAR, inset=0.3) for k in range(11)], *steps_bar.box[:2], "steps_bar")

    dial.add("BLK_HOUR", tframes, hour_x, time_y, "hour")
    dial.add("BLK_MIN", tframes, min_x, time_y, "min")
    dial.add("BLK_AMPM", cap_frames(["AM", "PM"], REGULAR, 11, 30, 15, CREAM_DIM), 233,
             int(round(on_screen(0, 1110)[1])) - 2, "ampm", alnx=10)

    days = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"]
    months = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
    dial.add("BLK_WEEKD", cap_frames(days, REGULAR, cap_d, 44, dh, CREAM), 157, date_y, "weekday", alnx=10)
    dial.add("BLK_DAY", cap_frames(digits, REGULAR, cap_d, 12, dh, CREAM), 206, date_y, "day", alnx=10)
    dial.add("BLK_MONTH", cap_frames(months, REGULAR, cap_d, 44, dh, CREAM), 243, date_y, "month", alnx=10)
    dial.add("BLK_YEAR", cap_frames(digits, REGULAR, cap_d, 12, dh, CREAM), 281, date_y, "year")

    cap_b = 14
    dial.add("BLK_PULS", cap_frames(digits, REGULAR, cap_b, 11, cap_b + 8, CREAM), 231,
             int(round(on_screen(0, 1310)[1])) - 4, "pulse", alnx=12)

    # Battery % and steps along their slots, as printed in the design: anchored on the first glyph
    # (measured centres), reading up-right on the left and down-right on the right.
    cap_g, pitch = 13, 12.0
    for type_, chars, first, deg, name in (("BLK_BATTP", digits + ["%"], (686.2, 771.2), -47.0, "batt_pct"),
                                           ("BLK_STEPS", digits, (1293.0, 702.0), 47.0, "steps")):
        cx, cy = on_screen(*first)
        dx, dy = slant_step(pitch, deg)
        frames = slant_frames(cap_frames(chars, REGULAR, cap_g, 11, cap_g + 6, CREAM), deg)
        side = frames[0].shape[1]
        dial.add(type_, frames, int(round(cx - side / 2)), int(round(cy)), name, alnx=1 | 16, ctx=dx, cty=dy)

    dial.finish()


if __name__ == "__main__":
    main()
