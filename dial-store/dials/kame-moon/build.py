#!/usr/bin/env python3
"""Kame Moon: the dial built from src/design.jpg (2048 x 2048). Run: python3 build.py -> build/dial.bin

The printed values (time, PM, date, battery %, pulse, steps) are removed from the night sky and drawn
again as elements. Coordinates in on_screen() / box_on_screen() calls are pixels of the 2048 px design;
everything else is screen pixels (466). Positions come from connected components of the cream and
orange pixels (centre of the face: 1024, 1024; bezel inner edge r = 862).

The design's small text (date 10 px, values 7 px on the watch) is drawn a little larger so it reads on
the watch: date 12 px, values 10 px.
"""
import os
import sys

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage as nd

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tools"))
from dialkit import (FONTS, SS, Dial, cap_frames, cap_mask, coons_fill, composite, design_crop,  # noqa: E402
                     down)

CROP = (168, 168, 1880, 1880)          # r = 856: the face and its tick ring, inside the bezel
K = 466 / (CROP[2] - CROP[0])
FONT = os.path.join(FONTS, "Montserrat-Regular.ttf")

CREAM, CREAM_DIM = (240, 234, 222), (196, 190, 180)
ORANGE, LOW = (228, 130, 74), (226, 56, 40)
SKY = (9, 9, 11)
GLINT = (255, 196, 120)


def on_screen(x, y):
    return ((x - CROP[0]) * K, (y - CROP[1]) * K)


def box_on_screen(x0, y0, x1, y1):
    a, b = on_screen(x0, y0)
    c, d = on_screen(x1, y1)
    return int(np.floor(a)), int(np.floor(b)), int(np.ceil(c)), int(np.ceil(d))


def fill_box(base, box, col=SKY):
    x0, y0, x1, y1 = box
    base[y0:y1, x0:x1] = col


def static_text(base, text, cap, x, y, col, align="l", w=80):
    """Text drawn into the background; (x, y) is the top-left of a w x (cap + 8) box (align in it)."""
    h = cap + 8
    m = cap_mask(text, FONT, cap, w, h, align)
    composite(base, down(np.dstack([np.zeros(m.shape + (3,)) + col, m * 255])), int(x), int(y))


def light_frames(crop, emit, gains):
    """Animate light only: the glowing part of the crop scaled by each gain, the rest unchanged."""
    emit = emit[..., None]
    dim = crop * (1 - 0.7 * emit)
    return [np.clip(dim + (crop - dim) * g, 0, 255) for g in gains]


def main():
    src = os.path.join(HERE, "src", "design.jpg")
    big = np.asarray(Image.open(src).convert("RGB")).astype(int)
    base = design_crop(src, CROP)
    dial = Dial(HERE)

    # --- remove the printed values (the sky behind them is flat) ----------------------------------------
    for b in ((712, 1350, 1410, 1542),       # time, colon, PM
              (770, 1552, 1280, 1616),       # date row
              (778, 1712, 1280, 1762)):      # 88%, 72 BPM, 8,800
        coons_fill(base, box_on_screen(*b))
    fill_box(base, box_on_screen(799, 1671, 848, 1697), (14, 8, 6))   # battery cavity (refilled per level)

    # --- time: cream digits, a round colon -------------------------------------------------------------
    cap_t = 44                                  # 1366..1528 px of the design
    tw, th = 40, cap_t + 10                     # digit pitch 146 px of the design
    time_y = int(round(on_screen(0, 1366)[1])) - 5
    hour_x, min_x = 150, 238
    digits = [str(i) for i in range(10)]
    tframes = cap_frames(digits, FONT, cap_t, tw, th, CREAM)

    col = Image.new("L", (466 * SS, 466 * SS), 0)
    d = ImageDraw.Draw(col)
    cx = on_screen(1034, 0)[0]
    for cy in (on_screen(0, 1418)[1], on_screen(0, 1514.5)[1]):
        rr = 3.4
        d.ellipse([(cx - rr) * SS, (cy - rr) * SS, (cx + rr) * SS, (cy + rr) * SS], fill=255)
    cm = np.asarray(col, float) / 255
    composite(base, down(np.dstack([np.zeros(cm.shape + (3,)) + CREAM, cm * 255])), 0, 0)

    # --- date row: SUN · 13 DEC · 2026, centred ----------------------------------------------------------
    cap_d, dh = 12, 20
    date_y = int(round(on_screen(0, 1584)[1] - dh / 2))
    wd_c, dot1, day_c, mon_c, dot2, year_x = 171, 195.5, 212, 248, 274.5, 281
    dots = Image.new("L", (466 * SS, 466 * SS), 0)
    dd = ImageDraw.Draw(dots)
    for x in (dot1, dot2):
        cy = date_y + dh / 2
        dd.ellipse([(x - 1.6) * SS, (cy - 1.6) * SS, (x + 1.6) * SS, (cy + 1.6) * SS], fill=255)
    dm = np.asarray(dots, float) / 255
    composite(base, down(np.dstack([np.zeros(dm.shape + (3,)) + CREAM_DIM, dm * 255])), 0, 0)

    # --- values row under the icons (battery, heart, shoe at x = 825, 1024, 1219 px of the design) ------
    cap_v, vh = 10, 18
    val_y = int(round(on_screen(0, 1737)[1] - vh / 2))
    pulse_r = 228                                     # "72" ends here, " BPM" follows
    static_text(base, "BPM", cap_v, pulse_r + 3, val_y - (cap_v + 8 - vh) / 2, CREAM)

    # --- the 悟 emblem glows (8 frames x 120 ms) -----------------------------------------------------------
    R, G, B = big[..., 0], big[..., 1], big[..., 2]
    red = np.zeros(R.shape, bool)
    red[250:420, 930:1120] = ((R > 110) & (R - G > 60) & (R - B > 60))[250:420, 930:1120]
    ys, xs = np.nonzero(red)
    ex, ey = (xs.min() + xs.max()) / 2, (ys.min() + ys.max()) / 2
    er = max(xs.max() - xs.min(), ys.max() - ys.min()) / 2 + 30          # with its halo
    gx0, gy0, gx1, gy1 = box_on_screen(ex - er, ey - er, ex + er, ey + er)
    emb = base[gy0:gy1, gx0:gx1].astype(float)
    glow = np.clip((emb[..., 0] - emb[..., 2] - 20) / 90, 0, 1)
    glow = np.clip(nd.gaussian_filter(glow, 1.0) * 1.3, 0, 1)
    pulse = [0.75 + 0.45 * (1 - np.cos(2 * np.pi * k / 8)) / 2 for k in range(8)]   # 0.75 .. 1.2
    emblem = light_frames(emb, glow, pulse)
    base[gy0:gy1, gx0:gx1] = emblem[0]

    # --- the sea glitters: the moonlit ripples brighten and fade in waves (8 frames x 140 ms) --------------
    wx0, wy0, wx1, wy1 = box_on_screen(600, 1168, 1450, 1340)
    sea = base[wy0:wy1, wx0:wx1].astype(float)
    lum = sea.mean(axis=2)
    hi = np.clip((lum - nd.uniform_filter(lum, 9) - 4) / 30, 0, 1) * np.clip((lum - 40) / 60, 0, 1)
    hi = np.clip(nd.gaussian_filter(hi, 0.6) * 1.5, 0, 1)
    yy, xx = np.mgrid[0:wy1 - wy0, 0:wx1 - wx0]
    phase = 0.55 * yy + 0.045 * xx
    sea_frames = []
    for k in range(8):
        w = np.sin(phase - 2 * np.pi * k / 8)[..., None] * hi[..., None]      # -1 .. 1 where it glitters
        up = sea + np.maximum(w, 0) * 0.55 * (np.array(GLINT, float) - sea)     # towards a warm glint,
        sea_frames.append(np.clip(up * (1 + 0.4 * np.minimum(w, 0)), 0, 255))   # not a clipped green
    base[wy0:wy1, wx0:wx1] = sea_frames[0]

    # --- battery icon: the fill follows the level ---------------------------------------------------------
    bx0, by0, bx1, by1 = box_on_screen(797, 1669, 850, 1699)
    fx0, fy0 = on_screen(802, 1676)
    fx1, fy1 = on_screen(846, 1692)
    icon = base[by0:by1, bx0:bx1].astype(float)

    def battery(frac, colour):
        im = Image.new("L", ((bx1 - bx0) * SS, (by1 - by0) * SS), 0)
        x1 = fx0 + (fx1 - fx0) * frac
        ImageDraw.Draw(im).rectangle([(fx0 - bx0) * SS, (fy0 - by0) * SS, (x1 - bx0) * SS, (fy1 - by0) * SS], fill=255)
        a = down(np.dstack([np.zeros((im.size[1], im.size[0], 3)) + colour, np.asarray(im, float)]))
        al = a[..., 3:4] / 255.0
        return icon * (1 - al) + a[..., :3] * al

    levels = (0.08, 0.25, 0.45, 0.65, 0.85, 1.0)
    batt = [battery(f, LOW if i == 0 else ORANGE) for i, f in enumerate(levels)]

    # --- elements, bottom to top ---------------------------------------------------------------------------
    dial.add("BLK_BGIMG", base, 0, 0, "bg", alnx=0)
    dial.add("BLK_ANIM", sea_frames, wx0, wy0, "sea", ctx=7)
    dial.add("BLK_ANIM", emblem, gx0, gy0, "emblem", ctx=6)
    dial.add("BLK_BATTS", batt, bx0, by0, "batt_icon")

    dial.add("BLK_HOUR", tframes, hour_x, time_y, "hour")
    dial.add("BLK_MIN", tframes, min_x, time_y, "min")
    cap_pm = 8
    pm_x, pm_y = int(round(on_screen(1344, 0)[0])), int(round(on_screen(0, 1528)[1] - cap_pm - 3))
    dial.add("BLK_AMPM", cap_frames(["AM", "PM"], FONT, cap_pm, 20, cap_pm + 6, CREAM, align="l"), pm_x, pm_y, "ampm")

    days = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"]
    months = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
    dial.add("BLK_WEEKD", cap_frames(days, FONT, cap_d, 46, dh, CREAM_DIM), wd_c, date_y, "weekday", alnx=10)
    dial.add("BLK_DAY", cap_frames(digits, FONT, cap_d, 10, dh, CREAM_DIM), day_c, date_y, "day", alnx=10)
    dial.add("BLK_MONTH", cap_frames(months, FONT, cap_d, 42, dh, CREAM_DIM), mon_c, date_y, "month", alnx=10)
    dial.add("BLK_YEAR", cap_frames(digits, FONT, cap_d, 10, dh, CREAM_DIM), year_x, date_y, "year")

    vw = 8
    pct = cap_frames(digits + ["%"], FONT, cap_v, vw + 2, vh, CREAM)    # one width for all frames
    dial.add("BLK_BATTP", pct, int(round(on_screen(825, 0)[0])), val_y, "batt_pct", alnx=10)
    dial.add("BLK_PULS", cap_frames(digits, FONT, cap_v, vw, vh, CREAM), pulse_r, val_y, "pulse", alnx=12)
    dial.add("BLK_STEPS", cap_frames(digits, FONT, cap_v, vw, vh, CREAM), int(round(on_screen(1219, 0)[0])),
             val_y, "steps", alnx=10)

    dial.finish()


if __name__ == "__main__":
    main()
