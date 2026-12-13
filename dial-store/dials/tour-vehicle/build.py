#!/usr/bin/env python3
"""Tour Vehicle: the dial built from src/design.jpg (2048 x 2048). Run: python3 build.py -> build/dial.bin

The design's printed values (time, PM, date, battery, steps, pulse) are removed from the background
and drawn again as elements. Coordinates in on_screen() / box_on_screen() calls are pixels of the
2048 px design; everything else is screen pixels (466). Text positions come from connected components
of the dark pixels; the gauges from polar statistics around the centre (1024, 1024).
"""
import os
import sys

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage as nd

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tools"))
from dialkit import (ALN_CENTRE, FONTS, SS, Dial, Slot, slant_frames, slant_step, cap_frames, coons_fill, composite, design_crop,  # noqa: E402
                     down, inpaint, mask_to_screen)

CROP = (234, 234, 1814, 1814)          # r = 790: the yellow face and the inner edge of the black ring
K = 466 / (CROP[2] - CROP[0])
TIME_FONT = os.path.join(FONTS, "BarlowSemiCondensed-Bold.ttf")
TEXT_FONT = os.path.join(FONTS, "BarlowSemiCondensed-Bold.ttf")

INK, OUTLINE = (30, 31, 27), (247, 214, 96)
BLACK_BAR = (30, 30, 27)
RED_BAR = (196, 38, 28)
GROOVE, GROOVE_EDGE = (163, 162, 42), (128, 128, 30)


def on_screen(x, y):
    return ((x - CROP[0]) * K, (y - CROP[1]) * K)


def box_on_screen(x0, y0, x1, y1):
    a, b = on_screen(x0, y0)
    c, d = on_screen(x1, y1)
    return int(round(a)), int(round(b)), int(round(c)), int(round(d))


def main():
    src = os.path.join(HERE, "src", "design.jpg")
    big = np.asarray(Image.open(src).convert("RGB")).astype(int)
    dark = big.max(axis=2) < 70
    base = design_crop(src, CROP)
    dial = Dial(HERE)
    yy, xx = np.mgrid[0:big.shape[0], 0:big.shape[1]]
    r = np.hypot(xx - 1024, yy - 1024)
    th = np.degrees(np.arctan2(yy - 1024, xx - 1024))

    # --- remove the printed values -----------------------------------------------------------------
    coons_fill(base, box_on_screen(625, 1249, 1425, 1337))       # date, inside its panel
    coons_fill(base, box_on_screen(880, 1452, 1016, 1560))       # "72"

    m = np.zeros(big.shape[:2], bool)
    for x0, y0, x1, y1 in ((587, 892, 1459, 1158), (1484, 1109, 1566, 1158)):   # time, PM
        m[y0 - 12:y1 + 40, x0 - 30:x1 + 30] = True    # and the digits' drop shadow
    # the black gauge fills, and "88%" / "8,800" along them (BATTERY / STEPS stay)
    m |= dark & (r > 648) & (r < 700) & (((th > 120) & (th < 180)) | ((th > 0) & (th < 60)))
    m |= dark & (r > 580) & (r < 642) & (((th > 129) & (th < 142)) | ((th > 15) & (th < 30)))
    m = nd.binary_dilation(m, iterations=5)
    inpaint(base, nd.binary_dilation(mask_to_screen(m, CROP), iterations=1), iters=1500, noise=1.5, smooth_start=True)

    # --- gauges: a groove between r = 654 and 688 px of the design, from 127.4 to 175.3 degrees -------
    # (tip to tip; the round ends take 1.45 degrees each). Both fill from their lower end.
    rg = (654 * K, 688 * K)
    batt_slot = Slot((128.9, 173.8), rg, start="a0")
    steps_slot = Slot((6.2, 51.1), rg, start="a1")
    for sl in (batt_slot, steps_slot):
        sl.background(base, GROOVE, GROOVE_EDGE, edge_w=1.6)

    # --- time: black digits with a pale yellow outline -----------------------------------------------
    cap_t = int(round(266 * K))                     # 78 px
    tw, th_ = 61, cap_t + 10
    time_y = int(round(on_screen(0, 892)[1])) - 5
    hour_x, min_x = 98, 245
    digits = [str(i) for i in range(10)]
    tframes = cap_frames(digits, TIME_FONT, cap_t, tw, th_, INK, outline=OUTLINE, outline_w=2.2,
                         shadow=(120, 100, 20))

    # the colon: two rounded squares, static
    col = Image.new("L", (24 * SS, th_ * SS), 0)
    d = ImageDraw.Draw(col)
    for cy in (on_screen(0, 977)[1] - time_y, on_screen(0, 1105.5)[1] - time_y):
        d.rounded_rectangle([5 * SS, (cy - 6.5) * SS, 18 * SS, (cy + 6.5) * SS], radius=3 * SS, fill=255)
    cm = np.asarray(col, float) / 255
    om = nd.binary_dilation(cm > 0.5, iterations=int(1.6 * SS)).astype(float)
    lay = np.zeros(cm.shape + (4,))
    lay[..., :3] = cm[..., None] * np.array(INK, float) + (1 - cm[..., None]) * np.array(OUTLINE, float)
    lay[..., 3] = np.maximum(cm, om) * 255
    composite(base, down(lay), 233 - 12, time_y)

    # --- date row: the "·" separators are static --------------------------------------------------------
    cap_d = int(round(65 * K))                      # 19 px
    dh = cap_d + 8
    date_y = int(round(on_screen(0, 1260)[1])) - 4
    dots = Image.new("L", (110 * SS, dh * SS), 0)
    dd = ImageDraw.Draw(dots)
    for x in (4.0, 99.2):                           # screen x 180 and 275.2, from x0 = 176
        dd.ellipse([(x - 2.3) * SS, (dh / 2 - 2.3) * SS, (x + 2.3) * SS, (dh / 2 + 2.3) * SS], fill=255)
    dm = np.asarray(dots, float) / 255
    composite(base, down(np.dstack([np.zeros(dm.shape + (3,)) + INK, dm * 255])), 176, date_y)

    # --- heart icon: a beat (8 frames x 100 ms = 75 bpm) ---------------------------------------------
    hx0, hy0, hx1, hy1 = box_on_screen(846, 1562, 930, 1640)
    heart = base[hy0:hy1, hx0:hx1].astype(float)
    red = np.clip((heart[..., 0] - heart[..., 1] - 30) / 80, 0, 1)
    red = np.clip(nd.gaussian_filter(red, 0.7) * 1.3, 0, 1)[..., None]
    dim = heart * (1 - 0.45 * red) + np.array([40, 0, 0]) * 0.45 * red
    beat = [1.15, 0.8, 1.05, 0.75, 0.55, 0.45, 0.45, 0.55]
    hearts = [np.clip(dim + (heart - dim) * k + np.array([60, 10, 0]) * red * max(k - 1, 0) * 3, 0, 255)
              for k in beat]
    base[hy0:hy1, hx0:hx1] = hearts[0]

    # --- elements, bottom to top -------------------------------------------------------------------------
    dial.add("BLK_BGIMG", base, 0, 0, "bg", alnx=0)
    dial.add("BLK_ANIM", hearts, hx0, hy0, "heart", ctx=5)

    levels = (0.05, 0.2, 0.4, 0.6, 0.8, 1.0)
    dial.add("BLK_BATTS", [batt_slot.lit(f, RED_BAR if i < 2 else BLACK_BAR, inset=0.6) for i, f in enumerate(levels)],
             *batt_slot.box[:2], "batt_arc")
    dial.add("BLK_PROG2", [steps_slot.lit(k / 10, BLACK_BAR, inset=0.6) for k in range(11)],
             *steps_slot.box[:2], "steps_arc")

    dial.add("BLK_HOUR", tframes, hour_x, time_y, "hour")
    dial.add("BLK_MIN", tframes, min_x, time_y, "min")
    cap_pm = int(round(49 * K))
    dial.add("BLK_AMPM", cap_frames(["AM", "PM"], TEXT_FONT, cap_pm, 30, cap_pm + 6, INK, align="l"),
             int(round(on_screen(1484, 0)[0])), int(round(on_screen(0, 1109)[1])) - 3, "ampm")

    days = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"]
    months = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
    dial.add("BLK_WEEKD", cap_frames(days, TEXT_FONT, cap_d, 52, dh, INK), 146, date_y, "weekday", alnx=10)
    dial.add("BLK_DAY", cap_frames(digits, TEXT_FONT, cap_d, 14, dh, INK), 202, date_y, "day", alnx=10)
    dial.add("BLK_MONTH", cap_frames(months, TEXT_FONT, cap_d, 50, dh, INK), 243, date_y, "month", alnx=10)
    dial.add("BLK_YEAR", cap_frames(digits, TEXT_FONT, cap_d, 14, dh, INK), 286, date_y, "year")

    cap_b = int(round(85 * K))                      # 25 px
    dial.add("BLK_PULS", cap_frames(digits, TEXT_FONT, cap_b, 17, cap_b + 8, INK), 228,
             int(round(on_screen(0, 1464)[1])) - 4, "pulse", alnx=12)

    # Battery % and steps along their gauges, where the design prints them (r = 612 px of the design),
    # reading in the direction of the curved label. Anchored on the first digit, next to the label
    # (139.5 and 27.5 degrees), so longer values grow away from it. On a Fogg firmware the dial-slant
    # mod lays the digits along that line; a stock firmware shows the same turned digits side by side.
    cap_g, pitch = 13, 10.5
    for type_, chars, ang, deg, name in (("BLK_BATTP", digits + ["%"], 139.5, 46.0, "batt_pct"),
                                         ("BLK_STEPS", digits, 27.5, -67.0, "steps")):
        cx, cy = on_screen(1024 + 612 * np.cos(np.radians(ang)), 1024 + 612 * np.sin(np.radians(ang)))
        dx, dy = slant_step(pitch, deg)
        frames = slant_frames(cap_frames(chars, TEXT_FONT, cap_g, 11, cap_g + 6, INK), deg)
        side = frames[0].shape[1]
        # alnx 17 = left | vertical centre: the anchor is the first frame's left edge, at mid-height
        dial.add(type_, frames, int(round(cx - side / 2)), int(round(cy)), name, alnx=1 | 16, ctx=dx, cty=dy)

    dial.finish()


if __name__ == "__main__":
    main()
