#!/usr/bin/env python3
"""Time Circuits: the dial built from src/design.jpg (2048 x 2048). Run: python3 build.py -> build/dial.bin

The design is a flat picture, so each value it prints (date, time, battery, steps, pulse) is
removed from the background and drawn again as an element the watch updates. Coordinates in
box_on_screen() calls are pixels of the 2048 px design; everything else is screen pixels (466).
"""
import os
import sys

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage as nd

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tools"))
from dialkit import (C, S, SEG7, SEG14, SS, Arc, Dial, coons_fill, composite, design_crop,  # noqa: E402
                     down, ghost, glow_layer, inpaint, mask_to_screen, print_frames, seg_frames,
                     seg_geom)

# The watch's black tick ring ends at r = 900 px of the design: keep it as the screen edge.
CROP = (124, 124, 1924, 1924)
K = S / (CROP[2] - CROP[0])

MINT, MINT_GLOW, GHOST = (196, 255, 214), (60, 255, 140), (24, 44, 33)
RED, RED_GLOW, RED_GHOST = (255, 70, 60), (255, 20, 20), (48, 16, 14)
GREEN_BARS = ((225, 255, 233), (120, 225, 160), (70, 255, 150))
AMBER_BARS = ((255, 236, 190), (255, 170, 60), (255, 140, 20))
RED_BARS = ((255, 200, 190), (255, 70, 50), (255, 30, 20))


def on_screen(x, y):
    return ((x - CROP[0]) * K, (y - CROP[1]) * K)


def box_on_screen(x0, y0, x1, y1):
    a, b = on_screen(x0, y0)
    c, d = on_screen(x1, y1)
    return int(round(a)), int(round(b)), int(round(c)), int(round(d))


def main():
    src = os.path.join(HERE, "src", "design.jpg")
    big = np.asarray(Image.open(src).convert("RGB")).astype(int)
    base = design_crop(src, CROP)
    dial = Dial(HERE)

    # --- remove the printed values -----------------------------------------------------------------
    for b in (box_on_screen(470, 884, 1582, 1036),     # date panel
              box_on_screen(468, 1106, 1582, 1378),    # time panel
              box_on_screen(800, 1449, 1248, 1521),    # weekday panel
              box_on_screen(1160, 1598, 1298, 1712)):  # pulse digits
        coons_fill(base, b)

    # White text on metal: "88%" and "8,800" (the steps shoe stays).
    R_, G_, B_ = big[..., 0], big[..., 1], big[..., 2]
    white = (R_ > 150) & (G_ > 150) & (B_ > 150) & (np.abs(R_ - G_) < 40)
    t = np.zeros(big.shape[:2], bool)
    t[600:705, 540:680] = True                         # 88%
    t2 = np.zeros_like(t)
    t2[555:712, 1360:1520] = True                      # 8,800
    t2[650:740, 1360:1458] = False                     # shoe icon
    t = nd.binary_dilation((t | t2) & white, iterations=6)
    inpaint(base, nd.binary_dilation(mask_to_screen(t, CROP), iterations=1), noise=5.0)

    # --- gauges: 14 bars over 41 degrees, between r = 630 and 715 px of the design -------------------
    batt_arc = Arc((-155.0, -114.0), 14, (161.0, 186.5), (164.0, 183.5))
    steps_arc = Arc((-66.0, -25.0), 14, (161.0, 186.5), (164.0, 183.5))
    batt_arc.draw_background(base)
    steps_arc.draw_background(base)

    # --- LCD geometry and unlit ("ghost") segments ---------------------------------------------------
    MS = 31                                   # date row: glyph height
    mw, mh = seg_geom(MS)
    date_y, month_x, day_x, year_x = 199, 97, 194, 266
    TS = 61                                   # hours and minutes
    tw, th = seg_geom(TS)
    time_y, hour_x, min_x = 256, 101, 222
    APS = 18
    aw, ah = seg_geom(APS)
    ampm_x, ampm_y = 333, 263
    SECS = 28
    sw, sh = seg_geom(SECS)
    sec_x, sec_y = 325, 290
    WS, wcells = 15, 9                        # weekday: 9 cells fit WEDNESDAY
    ww, wh = seg_geom(WS)
    wday_x, wday_y = int(round(C - wcells * ww / 2)), 344
    HS = 21                                   # pulse, right-aligned: 3 digits grow to the left
    hw, hh = seg_geom(HS)
    hr_right, hr_y = 302, 384

    ghost(base, "~~~", SEG14, MS, month_x, date_y, 3 * mw, mh, GHOST)
    ghost(base, "88", SEG7, MS, day_x, date_y, 2 * mw, mh, GHOST)
    ghost(base, "8888", SEG7, MS, year_x, date_y, 4 * mw, mh, GHOST)
    ghost(base, "88", SEG7, TS, hour_x, time_y, 2 * tw, th, GHOST)
    ghost(base, "88", SEG7, TS, min_x, time_y, 2 * tw, th, GHOST)
    ghost(base, "~~", SEG14, APS, ampm_x, ampm_y, 2 * aw, ah, GHOST)
    ghost(base, "88", SEG7, SECS, sec_x, sec_y, 2 * sw, sh, GHOST)
    ghost(base, "~" * wcells, SEG14, WS, wday_x, wday_y, wcells * ww, wh, GHOST)
    ghost(base, "88", SEG7, HS, hr_right - 2 * hw, hr_y, 2 * hw, hh, RED_GHOST)

    # The colon has no element: it is drawn lit into the background.
    cx0 = hour_x + 2 * tw
    colon_w = min_x - cx0
    im = Image.fromarray(np.zeros((th * SS, colon_w * SS), np.uint8))
    d = ImageDraw.Draw(im)
    for cy in (0.33, 0.70):
        yc = th * cy * SS
        xc = colon_w / 2 * SS - (cy - 0.5) * 4 * SS   # follow the italic slant
        rr = 3.2 * SS
        d.rectangle([xc - rr, yc - rr, xc + rr, yc + rr], fill=255)
    composite(base, down(glow_layer(np.asarray(im, float) / 255, MINT, MINT_GLOW, 1.0, 0.9)), cx0, time_y)

    # --- "TIME CIRCUITS ON" LED: off in the background, lit while the phone is connected -------------
    lx0, ly0, lx1, ly1 = box_on_screen(1232, 1740, 1280, 1786)
    led_on = base[ly0:ly1, lx0:lx1].copy()
    lum = led_on.mean(axis=2, keepdims=True)
    redness = np.clip((led_on[..., 0:1] - led_on[..., 1:2]) / 120, 0, 1)
    led_off = led_on * (1 - redness) + (lum * 0.35 + np.array([25, 8, 8])) * redness
    base[ly0:ly1, lx0:lx1] = led_off

    # --- flux capacitor: a pulse of light running down the arms to the hub ---------------------------
    fx0, fy0, fx1, fy1 = box_on_screen(876, 342, 1150, 656)
    fc = base[fy0:fy1, fx0:fx1].copy()
    v = fc.max(axis=2) / 255
    sat = (fc.max(axis=2) - fc.min(axis=2)) / 255
    emis = np.clip((v - 0.42) / 0.4, 0, 1) * np.clip(0.5 + sat, 0, 1.3)   # what glows
    emis = np.clip(nd.gaussian_filter(emis, 1.2) * 1.4, 0, 1)
    dim = fc * (1 - 0.62 * emis[..., None])
    hub = on_screen(1024, 481)
    yy, xx = np.mgrid[0:fy1 - fy0, 0:fx1 - fx0]
    dist = np.hypot(xx + fx0 - hub[0], yy + fy0 - hub[1])
    n_anim = 8
    rmax = dist[emis > 0.2].max()
    flux = []
    for k in range(n_anim):
        rk = rmax * (1 - k / (n_anim - 1)) * 1.1
        pulse = np.exp(-((dist - rk) / 7.0) ** 2)
        core = np.exp(-(dist / 9.0) ** 2) * (0.6 + 0.4 * np.sin(np.pi * k / (n_anim - 1)))
        inten = 0.5 + 0.75 * pulse + 0.35 * core
        flux.append(np.clip(dim + (fc - dim) * inten[..., None], 0, 255))
    base[fy0:fy1, fx0:fx1] = flux[0]   # the background matches the first frame

    # --- elements, bottom to top -------------------------------------------------------------------------
    dial.add("BLK_BGIMG", base, 0, 0, "bg", alnx=0)
    dial.add("BLK_ANIM", flux, fx0, fy0, "flux", ctx=4)            # 4 x 20 ms per frame

    bars = [RED_BARS, AMBER_BARS] + [GREEN_BARS] * 4
    dial.add("BLK_BATTS", [batt_arc.lit(range(n), c) for n, c in zip([1, 3, 6, 8, 11, 14], bars)],
             *batt_arc.box[:2], "batt_arc")
    # the steps arc fills from its lower end upwards, mirroring the battery arc
    dial.add("BLK_PROG2", [steps_arc.lit(range(14 - round(14 * k / 10), 14), GREEN_BARS) for k in range(11)],
             *steps_arc.box[:2], "steps_arc")

    months = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
    digits = [str(i) for i in range(10)]
    dial.add("BLK_MONTH", seg_frames(months, SEG14, MS, 3 * mw, mh, MINT, MINT_GLOW), month_x, date_y, "month")
    dial.add("BLK_DAY", seg_frames(digits, SEG7, MS, mw, mh, MINT, MINT_GLOW), day_x, date_y, "day")
    dial.add("BLK_YEAR", seg_frames(digits, SEG7, MS, mw, mh, MINT, MINT_GLOW), year_x, date_y, "year")
    dial.add("BLK_HOUR", seg_frames(digits, SEG7, TS, tw, th, MINT, MINT_GLOW), hour_x, time_y, "hour")
    dial.add("BLK_MIN", seg_frames(digits, SEG7, TS, tw, th, MINT, MINT_GLOW), min_x, time_y, "min")
    dial.add("BLK_SEC", seg_frames(digits, SEG7, SECS, sw, sh, MINT, MINT_GLOW), sec_x, sec_y, "sec")
    dial.add("BLK_AMPM", seg_frames(["AM", "PM"], SEG14, APS, 2 * aw, ah, MINT, MINT_GLOW), ampm_x, ampm_y, "ampm")

    days = ["SUNDAY", "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY"]
    # DSEG's '!' is a blank cell: pad each name so it sits centred on whole ghost cells
    padded = ["!" * ((wcells - len(n)) // 2) + n for n in days]
    dial.add("BLK_WEEKD", seg_frames(padded, SEG14, WS, wcells * ww, wh, MINT, MINT_GLOW), wday_x, wday_y, "weekday")
    dial.add("BLK_PULS", seg_frames(digits, SEG7, HS, hw, hh, RED, RED_GLOW), hr_right, hr_y, "pulse", alnx=12)

    # Battery % and steps are printed white on metal, centred so 1 to 5 digits stay in place.
    dial.add("BLK_BATTP", print_frames(digits + ["%"], 11, 18, 17), 125, 128, "batt_pct", alnx=10)
    dial.add("BLK_STEPS", print_frames(digits, 10, 17, 16), 333, 122, "steps", alnx=10)
    dial.add("BLK_CONN", [led_off, led_on], lx0, ly0, "led")

    dial.finish()


if __name__ == "__main__":
    main()
