#!/usr/bin/env python3
"""Restricted Area: the dial built from src/design.jpg (2048 x 2048). Run: python3 build.py -> build/dial.bin

The printed values (time, PM, date, pulse, battery %, steps, the gauges' fill and "ONLINE") are removed
from the background and drawn again as elements. Coordinates in on_screen() calls are pixels of the
2048 px design; everything else is screen pixels (466). Positions come from connected components of
the amber / cream / green pixels and from polar statistics around the centre (1024, 1024).
"""
import os
import sys

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage as nd

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tools"))
from dialkit import (FONTS, SEG7_UP, SS, Dial, Slot, cap_frames, cap_mask, composite, coons_fill,  # noqa: E402
                     design_crop, down, ghost, inpaint, mask_to_screen, seg_frames, seg_geom,
                     slant_frames, slant_step)

CROP = (204, 204, 1844, 1844)          # r = 820: the face and the black tick ring
K = 466 / (CROP[2] - CROP[0])
BOLD = os.path.join(FONTS, "BarlowSemiCondensed-Bold.ttf")
HEAVY = os.path.join(FONTS, "BarlowSemiCondensed-ExtraBold.ttf")

AMBER, AMBER_GLOW, GHOST = (250, 186, 30), (255, 140, 0), (44, 56, 32)
CREAM = (239, 227, 183)
YELLOW, YELLOW_LOW = (247, 190, 28), (226, 70, 50)
GROOVE, GROOVE_EDGE = (17, 49, 32), (30, 62, 44)
RED_TEXT, GREEN_DIM = (226, 72, 64), (40, 70, 44)


def on_screen(x, y):
    return ((x - CROP[0]) * K, (y - CROP[1]) * K)


def main():
    src = os.path.join(HERE, "src", "design.jpg")
    big = np.asarray(Image.open(src).convert("RGB")).astype(int)
    R, G, B = big[..., 0], big[..., 1], big[..., 2]
    amber = (R > 190) & (G > 110) & (B < 90) & (R - G > 30)
    cream = (R > 200) & (G > 185) & (B > 120) & (B < 220)
    green = (G > 150) & (R < 170) & (G - R > 40) & (G - B > 30)
    base = design_crop(src, CROP)
    dial = Dial(HERE)
    yy, xx = np.mgrid[0:big.shape[0], 0:big.shape[1]]
    r = np.hypot(xx - 1024, yy - 1024)

    # --- remove the printed values -----------------------------------------------------------------
    m = np.zeros(big.shape[:2], bool)
    box = np.zeros_like(m)
    box[1065:1125, 1430:1520] = True                        # PM
    m |= box & amber
    box[:] = False
    box[1185:1245, 675:1370] = True                         # date
    m |= box & cream
    box[:] = False
    box[1280:1460, 460:620] = True                          # "88%"
    box[1260:1450, 1420:1600] = True                        # "8,800"
    m |= box & cream & (r > 540) & (r < 640)
    m = nd.binary_dilation(m, iterations=5)
    inpaint(base, nd.binary_dilation(mask_to_screen(m, CROP), iterations=1), iters=1200, noise=2.5,
            smooth_start=True)

    # The LCD and the pulse panel are flat: rebuild them from their borders (lit and unlit segments go).
    coons_fill(base, tuple(int(round(v)) for v in (*on_screen(618, 845), *on_screen(1428, 1134))))
    coons_fill(base, tuple(int(round(v)) for v in (*on_screen(956, 1505), *on_screen(1094, 1622))))

    # --- gauges: a groove between r = 648 and 680 px of the design; both fill from their top end ------
    rg = (646 * K, 682 * K)
    batt_slot = Slot((125.5, 163.0), rg, start="a1")
    steps_slot = Slot((17.0, 54.5), rg, start="a0")
    for sl in (batt_slot, steps_slot):
        sl.background(base, GROOVE, GROOVE_EDGE, edge_w=1.2)

    # --- time: amber 7-segment digits over their unlit segments --------------------------------------
    # The design's digits are 145 x 250 px (x 640..1415, y 862..1112, 184 px apart): narrower than
    # DSEG, so DSEG is drawn at the height and squeezed to the width.
    TS = int(round(250 * K))                                # 71 px
    sw, sh = seg_geom(TS)
    gw = int(round(145 * K))                                # 41 px
    pitch = int(round(184 * K))                             # 52 px
    time_y = int(round(on_screen(0, 862)[1])) - 2
    hour_x, min_x = 124, 250

    def squeeze(img):
        """An RGBA frame of DSEG width, squeezed to the design's glyph width in a pitch-wide frame."""
        im = Image.fromarray(np.clip(img, 0, 255).astype(np.uint8), "RGBA").resize((gw, sh), Image.LANCZOS)
        out = np.zeros((sh, pitch, 4))
        out[:, :gw] = np.asarray(im, float)
        return out

    frames_t = [squeeze(f) for f in seg_frames([str(i) for i in range(10)], SEG7_UP, TS, sw, sh, AMBER, AMBER_GLOW)]
    ghost_f = squeeze(seg_frames(["8"], SEG7_UP, TS, sw, sh, GHOST, GHOST)[0])
    for x in (hour_x, hour_x + pitch, min_x, min_x + pitch):
        composite(base, ghost_f, x, time_y)
    col = Image.new("L", (466 * SS, 466 * SS), 0)
    d = ImageDraw.Draw(col)
    for cy in (210.6, 241.4):                               # the colon: two lit squares, static
        cx, hw = 233.7, 4.9
        d.rectangle([(cx - hw) * SS, (cy - hw) * SS, (cx + hw) * SS, (cy + hw) * SS], fill=255)
    cm = np.asarray(col, float) / 255
    composite(base, down(np.dstack([np.zeros(cm.shape + (3,)) + AMBER, cm * 255])), 0, 0)

    # --- date separators ---------------------------------------------------------------------------------
    cap_d = 14
    dh = cap_d + 8
    date_y = int(round(on_screen(0, 1194)[1])) - 4
    dots = Image.new("L", (466 * SS, 466 * SS), 0)
    dd = ImageDraw.Draw(dots)
    for x in (186.3, 269.8):
        cy = date_y + dh / 2
        dd.rectangle([(x - 1.8) * SS, (cy - 1.8) * SS, (x + 1.8) * SS, (cy + 1.8) * SS], fill=255)
    dm = np.asarray(dots, float) / 255
    composite(base, down(np.dstack([np.zeros(dm.shape + (3,)) + CREAM, dm * 255])), 0, 0)

    # --- "SYSTEM STATUS: ONLINE": ONLINE and its green LED while connected, OFFLINE in red when not ----
    sx0, sy0 = [int(v) for v in on_screen(1104, 1308)]
    sx1, sy1 = [int(np.ceil(v)) for v in on_screen(1296, 1356)]
    status_on = base[sy0:sy1, sx0:sx1].astype(float).copy()
    off = status_on.copy()
    t = np.zeros(big.shape[:2], bool)
    t[1310:1352, 1108:1240] = True
    tm = mask_to_screen(nd.binary_dilation(t & green, iterations=4), CROP)[sy0:sy1, sx0:sx1]
    inpaint(off, nd.binary_dilation(tm, iterations=1), iters=600, noise=1.5, smooth_start=True)
    cap_s = 28 * K
    tw, th_ = sx1 - sx0, sy1 - sy0
    ty = on_screen(0, 1318)[1] - sy0                        # cap top of the status text
    txt = cap_mask("OFFLINE", BOLD, cap_s, tw, th_, align="l")
    txt = nd.shift(txt, ((ty + cap_s / 2 - th_ / 2) * SS, (on_screen(1114, 0)[0] - sx0) * SS), order=1)
    lay = np.dstack([np.zeros(txt.shape + (3,)) + RED_TEXT, txt * 255])
    composite(off, down(lay), 0, 0)
    lx0, ly0 = [int(v) - sx0 if i == 0 else int(v) - sy0 for i, v in enumerate(on_screen(1263, 1318))]
    lx1, ly1 = [int(np.ceil(v)) - sx0 if i == 0 else int(np.ceil(v)) - sy0 for i, v in enumerate(on_screen(1291, 1346))]
    led = off[ly0:ly1, lx0:lx1]
    g_amt = np.clip((led[..., 1] - led[..., 0] - 20) / 80, 0, 1)[..., None]
    off[ly0:ly1, lx0:lx1] = led * (1 - g_amt) + np.array(GREEN_DIM, float) * g_amt
    status_off = off

    # --- heart: a beat (8 frames x 100 ms = 75 bpm) ------------------------------------------------------
    hx0, hy0 = [int(v) for v in on_screen(1140, 1508)]
    hx1, hy1 = [int(np.ceil(v)) for v in on_screen(1202, 1562)]
    heart = base[hy0:hy1, hx0:hx1].astype(float)
    red = np.clip((heart[..., 0] - heart[..., 1] - 50) / 90, 0, 1)
    red = np.clip(nd.gaussian_filter(red, 0.7) * 1.3, 0, 1)[..., None]
    dim = heart * (1 - 0.5 * red)
    hearts = [np.clip(dim + (heart - dim) * k, 0, 255) for k in (1.2, 0.8, 1.1, 0.75, 0.55, 0.5, 0.5, 0.55)]
    base[hy0:hy1, hx0:hx1] = hearts[0]

    # --- elements, bottom to top -------------------------------------------------------------------------
    dial.add("BLK_BGIMG", base, 0, 0, "bg", alnx=0)
    dial.add("BLK_ANIM", hearts, hx0, hy0, "heart", ctx=5)

    levels = (0.05, 0.2, 0.4, 0.6, 0.8, 1.0)
    dial.add("BLK_BATTS", [batt_slot.lit(f, YELLOW_LOW if i < 2 else YELLOW, inset=2.0) for i, f in enumerate(levels)],
             *batt_slot.box[:2], "batt_bar")
    dial.add("BLK_PROG2", [steps_slot.lit(k / 10, YELLOW, inset=2.0) for k in range(11)], *steps_slot.box[:2], "steps_bar")

    dial.add("BLK_HOUR", frames_t, hour_x, time_y, "hour")
    dial.add("BLK_MIN", frames_t, min_x, time_y, "min")
    cap_pm = int(round(43 * K))
    dial.add("BLK_AMPM", cap_frames(["AM", "PM"], BOLD, cap_pm, 26, cap_pm + 6, AMBER, align="l"),
             int(round(on_screen(1439, 0)[0])), int(round(on_screen(0, 1075)[1])) - 3, "ampm")

    digits = [str(i) for i in range(10)]
    days = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"]
    months = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
    dial.add("BLK_WEEKD", cap_frames(days, HEAVY, cap_d, 44, dh, CREAM), 156, date_y, "weekday", alnx=10)
    dial.add("BLK_DAY", cap_frames(digits, HEAVY, cap_d, 11, dh, CREAM), 205, date_y, "day", alnx=10)
    dial.add("BLK_MONTH", cap_frames(months, HEAVY, cap_d, 42, dh, CREAM), 242, date_y, "month", alnx=10)
    dial.add("BLK_YEAR", cap_frames(digits, HEAVY, cap_d, 12, dh, CREAM), 279, date_y, "year")

    cap_b = int(round(85 * K))                              # 24 px: "72" is y 1522..1607
    dial.add("BLK_PULS", cap_frames(digits, HEAVY, cap_b, 16, cap_b + 8, CREAM), 250,
             int(round(on_screen(0, 1522)[1])) - 4, "pulse", alnx=12)

    # Battery % and steps along their gauges, as in the design: anchored on the first glyph (measured
    # centres), reading down-right on the left and up-right on the right.
    cap_g, pitch_g = 13, 14.0
    for type_, chars, first, deg, name in (("BLK_BATTP", digits + ["%"], (506.0, 1322.0), 56.6, "batt_pct"),
                                           ("BLK_STEPS", digits, (1453.0, 1425.0), -57.7, "steps")):
        cx, cy = on_screen(*first)
        dx, dy = slant_step(pitch_g, deg)
        frames = slant_frames(cap_frames(chars, BOLD, cap_g, 12, cap_g + 6, CREAM), deg)
        side = frames[0].shape[1]
        dial.add(type_, frames, int(round(cx - side / 2)), int(round(cy)), name, alnx=1 | 16, ctx=dx, cty=dy)

    dial.add("BLK_CONN", [status_off, status_on], sx0, sy0, "status")
    dial.finish()


if __name__ == "__main__":
    main()
