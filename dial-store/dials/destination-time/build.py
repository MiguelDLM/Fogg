#!/usr/bin/env python3
"""Destination Time: the dial built from src/design.jpg (2048 x 2048). Run: python3 build.py -> build/dial.bin

Two time circuits (and a speedometer fixed at 88 MPH): the red row is the DESTINATION, the time of the first city of the watch's world
clock (second time zone, Fogg firmware 1.2.0); the green row is the present (the watch's own time).
The red date (month, day) is the watch's: the firmware has no date for the second zone, only whether it
is the day before or after, shown under the red AM/PM as "-1" / "+1".

The design is a flat picture, so each value it prints is removed from the background and drawn again
as an element. Coordinates in box_on_screen() / on_screen() calls are pixels of the 2048 px design;
everything else is screen pixels (466). Positions come from connected components of the lit red and
green segments and from polar statistics of the gauge bars around the centre (1024, 1024).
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
                     seg_geom, slant_frames, slant_step)

# The black tick ring ends at r = 900 px of the design: keep it as the screen edge.
CROP = (124, 124, 1924, 1924)
K = S / (CROP[2] - CROP[0])

MINT, MINT_GLOW, GHOST = (196, 255, 214), (60, 255, 140), (22, 40, 30)
RED, RED_GLOW, RED_GHOST = (255, 70, 60), (255, 20, 20), (50, 14, 12)
GREEN_BARS = ((236, 252, 232), (150, 225, 170), (90, 255, 160))
AMBER_BARS = ((255, 236, 190), (255, 170, 60), (255, 140, 20))
RED_BARS = ((255, 200, 190), (255, 70, 50), (255, 30, 20))


def on_screen(x, y):
    return ((x - CROP[0]) * K, (y - CROP[1]) * K)


def box_on_screen(x0, y0, x1, y1):
    a, b = on_screen(x0, y0)
    c, d = on_screen(x1, y1)
    return int(round(a)), int(round(b)), int(round(c)), int(round(d))


def colon(base, x, y, h, dots, col, glow):
    """A lit colon into the background: square dots at (dx, dy) from (x, y), italic like DSEG."""
    w = 14
    im = Image.fromarray(np.zeros((h * SS, w * SS), np.uint8))
    d = ImageDraw.Draw(im)
    for dx, dy, rr in dots:
        d.rectangle([(w / 2 + dx - rr) * SS, (dy - rr) * SS, (w / 2 + dx + rr) * SS, (dy + rr) * SS], fill=255)
    composite(base, down(glow_layer(np.asarray(im, float) / 255, col, glow, 1.0, 0.9)), int(round(x - w / 2)), y)


def main():
    src = os.path.join(HERE, "src", "design.jpg")
    big = np.asarray(Image.open(src).convert("RGB")).astype(int)
    base = design_crop(src, CROP)
    dial = Dial(HERE)

    # --- remove the printed values -----------------------------------------------------------------
    for b in ((480, 887, 975, 1036),       # red: month, day
              (1015, 887, 1572, 1036),     # red: hour, minutes, AM/PM
              (488, 1110, 1566, 1378),     # green: time, AM/PM, seconds
              (870, 1449, 1180, 1526),     # weekday
              (1160, 1602, 1298, 1708),    # pulse digits (the heart and BPM stay)
              (694, 1600, 870, 1730)):     # speedometer digits: drawn again as a fixed "88"
        coons_fill(base, box_on_screen(*b))

    # "88%" and "8,800": white print on metal, along the gauges (the shoe icon stays)
    R_, G_, B_ = big[..., 0], big[..., 1], big[..., 2]
    yy, xx = np.mgrid[0:big.shape[0], 0:big.shape[1]]
    r = np.hypot(xx - 1024, yy - 1024)
    white = (R_ > 150) & (G_ > 150) & (B_ > 150) & (np.abs(R_ - G_) < 40)
    t = np.zeros(big.shape[:2], bool)
    t[560:700, 540:680] = True
    t[555:705, 1365:1505] = True
    t[675:735, 1340:1430] = False                  # shoe
    t = nd.binary_dilation(t & white & (r < 625), iterations=6)
    inpaint(base, nd.binary_dilation(mask_to_screen(t, CROP), iterations=1), noise=5.0, smooth_start=True)

    # --- gauges: 13 bars over 39 degrees, between r = 633 and 694 px of the design --------------------
    rch, rbar = (625 * K, 702 * K), (633 * K, 694 * K)
    batt_arc = Arc((-155.5, -116.5), 13, rch, rbar)      # fills from its lower end
    steps_arc = Arc((-64.5, -25.5), 13, rch, rbar)       # fills from its upper end
    for arc in (batt_arc, steps_arc):
        arc.draw_background(base, channel=(14, 24, 18), rim=(70, 84, 74), unlit=(60, 72, 63))

    # --- geometry (screen px) ------------------------------------------------------------------------
    MS = 31                                   # red row: glyph height
    mw, mh = seg_geom(MS)
    red_y, month_x, day_x, zh_x, zm_x = 200, 97, 173, 235, 296
    RAP = 13                                  # red AM/PM and the day indicator under it
    rw, rh = seg_geom(RAP)
    rap_x, rap_y, rday_y = 349, 201, 219
    TS = 61                                   # green hours and minutes
    tw, th = seg_geom(TS)
    time_y, hour_x, min_x = 257, 100, 223
    APS = 18
    aw, ah = seg_geom(APS)
    ampm_x, ampm_y = 335, 263
    SECS = 28
    sw, sh = seg_geom(SECS)
    sec_x, sec_y = 326, 290
    WS, wcells = 15, 9                        # weekday: 9 cells fit WEDNESDAY
    ww, wh = seg_geom(WS)
    wday_x, wday_y = int(round(C - wcells * ww / 2)), 344
    HS = 21                                   # pulse, right-aligned
    hw, hh = seg_geom(HS)
    hr_right, hr_y = 301, 384

    ghost(base, "~~~", SEG14, MS, month_x, red_y, 3 * mw, mh, RED_GHOST)
    for x in (day_x, zh_x, zm_x):
        ghost(base, "88", SEG7, MS, x, red_y, 2 * mw, mh, RED_GHOST)
    ghost(base, "~~", SEG14, RAP, rap_x, rap_y, 2 * rw, rh, RED_GHOST)
    ghost(base, "~~", SEG14, RAP, rap_x, rday_y, 2 * rw, rh, RED_GHOST)
    ghost(base, "88", SEG7, TS, hour_x, time_y, 2 * tw, th, GHOST)
    ghost(base, "88", SEG7, TS, min_x, time_y, 2 * tw, th, GHOST)
    ghost(base, "~~", SEG14, APS, ampm_x, ampm_y, 2 * aw, ah, GHOST)
    ghost(base, "88", SEG7, SECS, sec_x, sec_y, 2 * sw, sh, GHOST)
    ghost(base, "~" * wcells, SEG14, WS, wday_x, wday_y, wcells * ww, wh, GHOST)
    ghost(base, "88", SEG7, HS, hr_right - 2 * hw, hr_y, 2 * hw, hh, RED_GHOST)

    # the speedometer always reads 88 MPH (static, lit white like the design's digits)
    PS = 27
    pw, ph = seg_geom(PS)
    composite(base, seg_frames(["88"], SEG7, PS, 2 * pw, ph, (232, 236, 230), (150, 175, 165))[0], 150, 384)

    # colons (measured dot centres; the lower dot sits left of the upper one: italic)
    colon(base, on_screen(1238, 0)[0], red_y, mh, ((1.0, 10.5, 2.4), (-1.0, 24.2, 2.4)), RED, RED_GLOW)
    colon(base, on_screen(926, 0)[0], time_y, th, ((1.6, 21.0, 4.0), (-1.6, 47.5, 4.0)), MINT, MINT_GLOW)

    # --- "TIME CIRCUITS ON" LED: off in the background, lit while the phone is connected -------------
    lx0, ly0, lx1, ly1 = box_on_screen(1232, 1740, 1280, 1786)
    led_on = base[ly0:ly1, lx0:lx1].copy()
    lum = led_on.mean(axis=2, keepdims=True)
    redness = np.clip((led_on[..., 0:1] - led_on[..., 1:2]) / 120, 0, 1)
    led_off = led_on * (1 - redness) + (lum * 0.35 + np.array([25, 8, 8])) * redness
    base[ly0:ly1, lx0:lx1] = led_off

    # --- flux capacitor: a pulse of light running down the arms to the hub ---------------------------
    fx0, fy0, fx1, fy1 = box_on_screen(872, 350, 1172, 690)
    fc = base[fy0:fy1, fx0:fx1].copy()
    v = fc.max(axis=2) / 255
    sat = (fc.max(axis=2) - fc.min(axis=2)) / 255
    emis = np.clip((v - 0.42) / 0.4, 0, 1) * np.clip(0.5 + sat, 0, 1.3)
    emis = np.clip(nd.gaussian_filter(emis, 1.2) * 1.4, 0, 1)
    dim = fc * (1 - 0.62 * emis[..., None])
    hub = on_screen(1020, 490)
    gy, gx = np.mgrid[0:fy1 - fy0, 0:fx1 - fx0]
    dist = np.hypot(gx + fx0 - hub[0], gy + fy0 - hub[1])
    n_anim = 8
    rmax = dist[emis > 0.2].max()
    flux = []
    for k in range(n_anim):
        rk = rmax * (1 - k / (n_anim - 1)) * 1.1
        pulse = np.exp(-((dist - rk) / 7.0) ** 2)
        core = np.exp(-(dist / 9.0) ** 2) * (0.6 + 0.4 * np.sin(np.pi * k / (n_anim - 1)))
        inten = 0.5 + 0.75 * pulse + 0.35 * core
        flux.append(np.clip(dim + (fc - dim) * inten[..., None], 0, 255))
    base[fy0:fy1, fx0:fx1] = flux[0]

    # --- elements, bottom to top -------------------------------------------------------------------------
    dial.add("BLK_BGIMG", base, 0, 0, "bg", alnx=0)
    dial.add("BLK_ANIM", flux, fx0, fy0, "flux", ctx=4)

    bars = [RED_BARS, AMBER_BARS] + [GREEN_BARS] * 4
    dial.add("BLK_BATTS", [batt_arc.lit(range(n), c) for n, c in zip([1, 3, 5, 8, 10, 13], bars)],
             *batt_arc.box[:2], "batt_arc")
    dial.add("BLK_PROG2", [steps_arc.lit(range(round(13 * k / 10)), GREEN_BARS) for k in range(11)],
             *steps_arc.box[:2], "steps_arc")

    digits = [str(i) for i in range(10)]
    months = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
    red_digits = seg_frames(digits, SEG7, MS, mw, mh, RED, RED_GLOW)
    # red row: the watch's date, then the destination (second zone) time
    dial.add("BLK_MONTH", seg_frames(months, SEG14, MS, 3 * mw, mh, RED, RED_GLOW), month_x, red_y, "month")
    dial.add("BLK_DAY", red_digits, day_x, red_y, "day")
    dial.add("BLK_ZONEH", red_digits, zh_x, red_y, "zone_hour")
    dial.add("BLK_ZONEM", red_digits, zm_x, red_y, "zone_min")
    dial.add("BLK_ZONEAP", seg_frames(["AM", "PM"], SEG14, RAP, 2 * rw, rh, RED, RED_GLOW), rap_x, rap_y, "zone_ampm")
    dial.add("BLK_ZONED", seg_frames(["-1", "!!", "+1"], SEG14, RAP, 2 * rw, rh, RED, RED_GLOW), rap_x, rday_y,
             "zone_day")

    # green row: present time
    dial.add("BLK_HOUR", seg_frames(digits, SEG7, TS, tw, th, MINT, MINT_GLOW), hour_x, time_y, "hour")
    dial.add("BLK_MIN", seg_frames(digits, SEG7, TS, tw, th, MINT, MINT_GLOW), min_x, time_y, "min")
    dial.add("BLK_SEC", seg_frames(digits, SEG7, SECS, sw, sh, MINT, MINT_GLOW), sec_x, sec_y, "sec")
    dial.add("BLK_AMPM", seg_frames(["AM", "PM"], SEG14, APS, 2 * aw, ah, MINT, MINT_GLOW), ampm_x, ampm_y, "ampm")

    days = ["SUNDAY", "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY"]
    padded = ["!" * ((wcells - len(n)) // 2) + n for n in days]   # '!' = blank DSEG cell
    dial.add("BLK_WEEKD", seg_frames(padded, SEG14, WS, wcells * ww, wh, MINT, MINT_GLOW), wday_x, wday_y, "weekday")
    dial.add("BLK_PULS", seg_frames(digits, SEG7, HS, hw, hh, RED, RED_GLOW), hr_right, hr_y, "pulse", alnx=12)

    # Battery % and steps along the gauges, as printed: anchored on the first glyph (measured centres
    # of the design's first "8"), reading up-right on the left, down-right on the right.
    pitch = 10.5
    for type_, chars, first, deg, name in (("BLK_BATTP", digits + ["%"], (574, 668), -48.0, "batt_pct"),
                                           ("BLK_STEPS", digits, (1391, 588), 50.0, "steps")):
        cx, cy = on_screen(*first)
        dx, dy = slant_step(pitch, deg)
        frames = slant_frames(print_frames(chars, 11, 18, 17), deg)
        side = frames[0].shape[1]
        dial.add(type_, frames, int(round(cx - side / 2)), int(round(cy)), name, alnx=1 | 16, ctx=dx, cty=dy)

    dial.add("BLK_CONN", [led_off, led_on], lx0, ly0, "led")
    dial.finish()


if __name__ == "__main__":
    main()
