#!/usr/bin/env python3
"""Police Box: the dial built from src/design.jpg (2048 x 2048). Run: python3 build.py -> build/dial.bin

The design is a flat picture with sample values printed in it (date, time, battery, steps, pulse).
Each one is removed from the background and drawn again as an element the watch updates.
Coordinates in box_on_screen() / on_screen() calls are pixels of the 2048 px design; everything else
is screen pixels (466). Positions were measured on the design (cyan pixel runs, polar statistics of
the gauge bars around the centre), not estimated by eye.
"""
import os
import sys

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage as nd

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tools"))
from dialkit import (C, S, SEG7_UP, SEG14_UP, SS, Arc, Dial, coons_fill, composite,  # noqa: E402
                     design_crop, down, ghost, glow_layer, inpaint, mask_to_screen, seg_cell,
                     seg_frames, seg_geom)

# The bronze ring at r = 905 px of the design is the screen edge; the riveted bezel outside is dropped
# (the watch has its own).
CROP = (119, 119, 1929, 1929)
K = S / (CROP[2] - CROP[0])

CYAN, CYAN_GLOW, GHOST = (172, 242, 252), (40, 190, 245), (26, 56, 74)
AMBER, AMBER_GLOW = (240, 204, 128), (210, 140, 40)
CYAN_BARS = ((196, 248, 255), (120, 222, 244), (60, 200, 255))
AMBER_BARS = ((255, 236, 190), (255, 170, 60), (255, 140, 20))
RED_BARS = ((255, 200, 190), (255, 70, 50), (255, 30, 20))


def on_screen(x, y):
    return ((x - CROP[0]) * K, (y - CROP[1]) * K)


def box_on_screen(x0, y0, x1, y1):
    a, b = on_screen(x0, y0)
    c, d = on_screen(x1, y1)
    return int(round(a)), int(round(b)), int(round(c)), int(round(d))


def light_frames(crop, intensities, threshold=0.42, blur=1.2, dim_by=0.62, emit=None):
    """Animate light, not geometry: split the crop into what glows and the rest, then scale the glow."""
    if emit is None:
        v = crop.max(axis=2) / 255
        sat = (crop.max(axis=2) - crop.min(axis=2)) / 255
        emit = np.clip((v - threshold) / 0.4, 0, 1) * np.clip(0.5 + sat, 0, 1.3)
    emit = np.clip(nd.gaussian_filter(emit, blur) * 1.4, 0, 1)
    dim = crop * (1 - dim_by * emit[..., None])
    return [np.clip(dim + (crop - dim) * k, 0, 255) for k in intensities]


def main():
    src = os.path.join(HERE, "src", "design.jpg")
    big = np.asarray(Image.open(src).convert("RGB")).astype(int)
    R_, G_, B_ = big[..., 0], big[..., 1], big[..., 2]
    cyan_px = (B_ > 170) & (G_ > 150) & (R_ < 200) & (B_ - R_ > 30)
    base = design_crop(src, CROP)
    dial = Dial(HERE)

    # --- remove the printed values -----------------------------------------------------------------
    coons_fill(base, box_on_screen(620, 822, 1425, 925))      # date row
    coons_fill(base, box_on_screen(580, 955, 1465, 1212))     # time, PM, seconds

    yy, xx = np.mgrid[0:big.shape[0], 0:big.shape[1]]
    r = np.hypot(xx - 1024, yy - 1024)
    t = np.zeros(big.shape[:2], bool)
    t[575:705, 545:675] = True                                # "88%" along the battery tube
    t[555:718, 1350:1512] = True                              # "8,800" along the steps tube
    t &= (r > 520) & (r < 605)
    t[1415:1495, 900:995] = True                              # "72"
    t = nd.binary_dilation(t & cyan_px, iterations=7)
    inpaint(base, nd.binary_dilation(mask_to_screen(t, CROP), iterations=1), noise=4.0)

    # --- gauges: 14 bars over 41 degrees, between r = 630 and 669 px of the design ------------------
    batt_arc = Arc((-155.5, -114.5), 14, (159.8, 174.6), (162.2, 172.2), gap=0.16)
    steps_arc = Arc((-65.5, -24.5), 14, (159.8, 174.6), (162.2, 172.2), gap=0.16)
    for arc in (batt_arc, steps_arc):
        arc.draw_background(base, channel=(28, 58, 72), rim=(48, 81, 94), unlit=(40, 70, 86))

    # --- LCD: date row, time, PM, seconds ----------------------------------------------------------
    MS = 17                                    # date row (glyph height)
    mw, mh = seg_geom(MS)
    date_y = 183
    wday_x, month_x, day_x, year_x = 131, 187, 237, 279
    TS = 52                                    # hours and minutes
    tw, th = seg_geom(TS)
    time_y, hour_x, min_x = 218, 120, 216
    APS = 16
    aw, ah = seg_geom(APS)
    ampm_x, ampm_y = 309, 219
    SECS = 22
    sw, sh = seg_geom(SECS)
    sec_x, sec_y = 309, 250

    ghost(base, "88", SEG7_UP, TS, hour_x, time_y, 2 * tw, th, GHOST)
    ghost(base, "88", SEG7_UP, TS, min_x, time_y, 2 * tw, th, GHOST)
    ghost(base, "88", SEG7_UP, SECS, sec_x, sec_y, 2 * sw, sh, GHOST)

    def dots(cx, cy_list, size, y0, h):
        """Lit square dots (the colon, the date separators): static, drawn into the background."""
        w = int(size * 3)
        im = Image.fromarray(np.zeros((h * SS, w * SS), np.uint8))
        d = ImageDraw.Draw(im)
        for cy in cy_list:
            rr = size / 2 * SS
            d.rectangle([w / 2 * SS - rr, cy * SS - rr, w / 2 * SS + rr, cy * SS + rr], fill=255)
        composite(base, down(glow_layer(np.asarray(im, float) / 255, CYAN, CYAN_GLOW, 1.0, 0.9)),
                  int(round(cx - w / 2)), y0)

    dots((hour_x + 2 * tw + min_x) / 2, (th * 0.32, th * 0.74), 6.5, time_y, th)
    dots((wday_x + 3 * mw + month_x) / 2, (mh / 2,), 3.0, date_y, mh)
    dots((day_x + 2 * mw + year_x) / 2, (mh / 2,), 3.0, date_y, mh)

    # --- "POLICE PUBLIC CALL BOX" sign: lit while the phone is connected, dim when not ---------------
    sx0, sy0, sx1, sy1 = box_on_screen(700, 196, 1350, 342)
    sign_on = base[sy0:sy1, sx0:sx1].astype(float)
    sc = sign_on
    glow_txt = np.clip((sc[..., 2] - 120) / 100, 0, 1) * np.clip((sc[..., 1] - 110) / 100, 0, 1)
    glow_txt = np.clip(nd.gaussian_filter(glow_txt, 0.8) * 1.3, 0, 1)[..., None]
    lum = sc.mean(axis=2, keepdims=True)
    sign_off = sc * (1 - glow_txt) + (lum * 0.32 + np.array([10, 22, 30])) * glow_txt
    base[sy0:sy1, sx0:sx1] = sign_off

    # --- time vortex: the spiral turns (12 frames x 100 ms, one turn in 1.2 s) -----------------------
    # Spiral centre read off the design; r = 60 px keeps clear of the bronze ring and the small planet.
    vcx, vcy, vr = 1678.0, 1022.0, 60.0                       # design px
    vx0, vy0, vx1, vy1 = box_on_screen(vcx - vr, vcy - vr, vcx + vr, vcy + vr)
    big_img = Image.open(src).convert("RGB")
    pad = int(vr * 1.6)
    region = big_img.crop((int(vcx) - pad, int(vcy) - pad, int(vcx) + pad, int(vcy) + pad))
    n_vortex = 12
    vortex = []
    still = base[vy0:vy1, vx0:vx1].astype(float)
    gy, gx = np.mgrid[0:vy1 - vy0, 0:vx1 - vx0]
    sx, sy = on_screen(vcx, vcy)
    dist = np.hypot(gx + vx0 + 0.5 - sx, gy + vy0 + 0.5 - sy) / (vr * K)
    blend = np.clip((1.0 - dist) / 0.3, 0, 1)[..., None]     # soft edge: the outer rings stay still
    for k in range(n_vortex):
        rot = region.rotate(-360.0 * k / n_vortex, resample=Image.BICUBIC, center=(pad, pad))
        x0d, y0d = (vx0 / K + CROP[0]) - (int(vcx) - pad), (vy0 / K + CROP[1]) - (int(vcy) - pad)
        x1d, y1d = (vx1 / K + CROP[0]) - (int(vcx) - pad), (vy1 / K + CROP[1]) - (int(vcy) - pad)
        f = rot.resize((vx1 - vx0, vy1 - vy0), Image.LANCZOS, box=(x0d, y0d, x1d, y1d))
        vortex.append(still * (1 - blend) + np.asarray(f, float) * blend)
    base[vy0:vy1, vx0:vx1] = vortex[0]

    # --- two hearts: a "lub-dub" beat (8 frames x 100 ms = 75 bpm) ------------------------------------
    hx0, hy0, hx1, hy1 = box_on_screen(900, 1497, 1148, 1616)
    hearts = base[hy0:hy1, hx0:hx1].astype(float)
    red = np.clip((hearts[..., 0] - hearts[..., 1] - 40) / 90, 0, 1)
    beat = [1.25, 0.85, 1.12, 0.78, 0.62, 0.55, 0.55, 0.62]
    heart_frames = light_frames(hearts, beat, emit=red, blur=1.0, dim_by=0.55)
    base[hy0:hy1, hx0:hx1] = heart_frames[0]

    # --- elements, bottom to top -------------------------------------------------------------------------
    dial.add("BLK_BGIMG", base, 0, 0, "bg", alnx=0)
    dial.add("BLK_ANIM", vortex, vx0, vy0, "vortex", ctx=5)
    dial.add("BLK_ANIM", heart_frames, hx0, hy0, "hearts", ctx=5)

    bars = [RED_BARS, AMBER_BARS] + [CYAN_BARS] * 4
    dial.add("BLK_BATTS", [batt_arc.lit(range(n), c) for n, c in zip([1, 3, 6, 8, 11, 14], bars)],
             *batt_arc.box[:2], "batt_arc")
    # the steps tube fills from its top end (near 12 o'clock) downwards, mirroring the battery tube
    dial.add("BLK_PROG2", [steps_arc.lit(range(round(14 * k / 10)), CYAN_BARS) for k in range(11)],
             *steps_arc.box[:2], "steps_arc")

    digits = [str(i) for i in range(10)]
    days = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"]
    months = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
    dial.add("BLK_WEEKD", seg_frames(days, SEG14_UP, MS, 3 * mw, mh, CYAN, CYAN_GLOW), wday_x, date_y, "weekday")
    dial.add("BLK_MONTH", seg_frames(months, SEG14_UP, MS, 3 * mw, mh, CYAN, CYAN_GLOW), month_x, date_y, "month")
    dial.add("BLK_DAY", seg_frames(digits, SEG7_UP, MS, mw, mh, CYAN, CYAN_GLOW), day_x, date_y, "day")
    dial.add("BLK_YEAR", seg_frames(digits, SEG7_UP, MS, mw, mh, CYAN, CYAN_GLOW), year_x, date_y, "year")
    dial.add("BLK_HOUR", seg_frames(digits, SEG7_UP, TS, tw, th, CYAN, CYAN_GLOW), hour_x, time_y, "hour")
    dial.add("BLK_MIN", seg_frames(digits, SEG7_UP, TS, tw, th, CYAN, CYAN_GLOW), min_x, time_y, "min")
    dial.add("BLK_SEC", seg_frames(digits, SEG7_UP, SECS, sw, sh, CYAN, CYAN_GLOW), sec_x, sec_y, "sec")
    dial.add("BLK_AMPM", seg_frames(["AM", "PM"], SEG14_UP, APS, 2 * aw, ah, AMBER, AMBER_GLOW),
             ampm_x, ampm_y, "ampm")

    # Gauge numbers: straight (the firmware cannot rotate numbers), centred inside each tube's bend so
    # "100%" and "12345" stay clear of the tube.
    GS = 14
    gw, gh = seg_geom(GS)
    pct = [seg_cell(c, SEG7_UP, GS, gw, gh, CYAN, CYAN_GLOW) for c in digits] + \
          [seg_cell("%", SEG14_UP, GS, gw, gh, CYAN, CYAN_GLOW)]
    dial.add("BLK_BATTP", pct, 137, 127, "batt_pct", alnx=10)
    dial.add("BLK_STEPS", seg_frames(digits, SEG7_UP, GS, gw, gh, CYAN, CYAN_GLOW), 324, 126, "steps", alnx=10)

    PS = 17                                    # pulse, right-aligned: 3 digits grow to the left
    pw, ph = seg_geom(PS)
    dial.add("BLK_PULS", seg_frames(digits, SEG7_UP, PS, pw, ph, CYAN, CYAN_GLOW), 224, 333, "pulse", alnx=12)
    dial.add("BLK_CONN", [sign_off, sign_on], sx0, sy0, "sign")

    dial.finish()


if __name__ == "__main__":
    main()
