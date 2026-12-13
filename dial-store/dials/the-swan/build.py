#!/usr/bin/env python3
"""The Swan: the dial built from src/design.jpg (2048 x 2048). Run: python3 build.py -> build/dial.bin

The printed values (time, PM, date, battery %, steps, pulse, the gauges' levels, ONLINE) are removed
from the face and drawn again as elements. Coordinates in on_screen() / box_on_screen() calls are pixels
of the 2048 px design; everything else is screen pixels (466). Positions come from gridded crops and
pixel statistics of the design; the face is the circle x 100..1948 (centre 1024, r 924).

Both gauges are arcs concentric with the face: the battery's segments and the steps' ticks are radial,
so the battery level is lit by angle and the steps needle turns along the arc.
"""
import os
import sys

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage as nd

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tools"))
from dialkit import (FONTS, SEG7_UP, SEG14_UP, SS, Dial, cap_frames, cap_mask, coons_fill, composite,  # noqa: E402
                     design_crop, down, glow_layer, inpaint, mask_to_screen, seg_cell, seg_frames, seg_geom,
                     slant_step)

CROP = (100, 100, 1948, 1948)          # the whole face: r = 924
K = 466 / (CROP[2] - CROP[0])
FONT = os.path.join(FONTS, "Barlow-Bold.ttf")

AMBER, AMBER_GLOW = (250, 222, 150), (255, 170, 40)
CREAM = (232, 222, 186)
LCD = (44, 46, 32)
SEG_DIM = (88, 86, 62)
TICK = (176, 160, 110)


def on_screen(x, y):
    return ((x - CROP[0]) * K, (y - CROP[1]) * K)


def box_on_screen(x0, y0, x1, y1):
    a, b = on_screen(x0, y0)
    c, d = on_screen(x1, y1)
    return int(np.floor(a)), int(np.floor(b)), int(np.ceil(c)), int(np.ceil(d))


def polar_grid(box):
    """Angle (degrees, 0..360) and radius (design px) around the face centre for each screen pixel."""
    x0, y0, x1, y1 = box
    yy, xx = np.mgrid[y0:y1, x0:x1]
    dx = (xx + 0.5) / K + CROP[0] - 1024
    dy = (yy + 0.5) / K + CROP[1] - 1024
    return np.degrees(np.arctan2(dy, dx)) % 360, np.hypot(dx, dy)


def turned_text(chars, cap, deg):
    """Cream characters turned by `deg` (clockwise), one per square RGBA frame. Turned at the
    supersampled scale and reduced after, so the small glyphs stay sharp."""
    side = cap + 9
    out = []
    for ch in chars:
        m = cap_mask(ch, FONT, cap, side, side)                       # SS scale, centred
        im = Image.fromarray((m * 255).astype(np.uint8), "L").rotate(-deg, resample=Image.BICUBIC)
        a = np.asarray(im, float)
        out.append(down(np.dstack([np.zeros(a.shape + (3,)) + CREAM, a])))
    return out


def main():
    src = os.path.join(HERE, "src", "design.jpg")
    big = np.asarray(Image.open(src).convert("RGB")).astype(int)
    base = design_crop(src, CROP)
    dial = Dial(HERE)
    lum = big.mean(axis=2)

    # --- remove the printed values -----------------------------------------------------------------
    coons_fill(base, box_on_screen(716, 1110, 1332, 1186))     # date row (the braces stay)
    # The time, PM and pulse: only the digits' pixels (lit and unlit segments, their glow) are replaced,
    # filled from the LCD around them, so its glare and shading carry on underneath.
    m = np.zeros(lum.shape, bool)
    for x0, y0, x1, y1 in ((700, 852, 996, 1088), (1048, 852, 1346, 1088), (1342, 1030, 1428, 1100),
                           (952, 1476, 1044, 1536)):   # ... and the pulse "72" (BPM stays)
        m[y0:y1, x0:x1] = True
    m &= lum > 56
    inpaint(base, nd.binary_dilation(mask_to_screen(nd.binary_dilation(m, iterations=4), CROP), iterations=1),
            iters=1500, noise=1.0, smooth_start=True)

    # --- the two gauges are drawn again from scratch, on their own dark panels ------------------------
    # Both are arcs concentric with the face (centre 1024, 1024): the battery's segments and the steps'
    # ticks are radial. Measured on the design: battery segments r 594..646 with thin bars at r 584
    # and 660, 30 segments from 163.5 (bottom) to 201.5 degrees; panel r 568..672. Steps ticks r 606
    # (long: 592) .. 628, 29 ticks from 17 (bottom) to -22.5 degrees; panel r 560..688.
    def panel_interior(box, rlo, rhi):
        x0, y0, x1, y1 = box
        crop = base[y0:y1, x0:x1]
        _, rad = polar_grid(box)
        dark = (crop.mean(axis=2) < 100) & (rad > rlo) & (rad < rhi)
        inside = nd.binary_fill_holes(nd.binary_closing(dark, iterations=2)) & (rad > rlo) & (rad < rhi)
        inside = nd.binary_erosion(inside, iterations=1)
        lcd = np.median(crop[dark & ~nd.binary_dilation(~dark, iterations=2)], axis=0)
        return inside, lcd

    def polar_ss(box):
        x0, y0, x1, y1 = box
        yy, xx = np.mgrid[0:(y1 - y0) * SS, 0:(x1 - x0) * SS]
        dx = ((xx + 0.5) / SS + x0) / K + CROP[0] - 1024
        dy = ((yy + 0.5) / SS + y0) / K + CROP[1] - 1024
        return np.degrees(np.arctan2(dy, dx)) % 360, np.hypot(dx, dy)

    def paint(img, x0, y0, mask_ss, col):
        """Antialiased flat colour into img (screen RGB, top-left x0, y0 of the SS mask's box)."""
        layer = down(np.dstack([np.zeros(mask_ss.shape + (3,)) + col, mask_ss.astype(float) * 255]))
        a = layer[..., 3:4] / 255.0
        img[:] = img * (1 - a) + layer[..., :3] * a

    # battery
    bbox = box_on_screen(330, 750, 520, 1310)
    inside, lcd_l = panel_interior(bbox, 566, 676)
    bpanel = base[bbox[1]:bbox[3], bbox[0]:bbox[2]].copy()
    bpanel[inside] = lcd_l
    ang, rad = polar_ss(bbox)
    inside_ss = np.kron(inside, np.ones((SS, SS), bool))
    NB, A0, A1 = 30, 163.5, 201.5
    pitch_b = (A1 - A0) / NB
    segs = [(rad >= 594) & (rad <= 646) & (ang >= A0 + i * pitch_b + 0.18 * pitch_b)
            & (ang <= A0 + (i + 1) * pitch_b - 0.18 * pitch_b) & inside_ss for i in range(NB)]
    bars = [((rad >= 581) & (rad <= 587)) & inside_ss, ((rad >= 657) & (rad <= 663)) & inside_ss]
    pos = (ang - A0) / (A1 - A0)

    def battery(frac):
        img = bpanel.copy()
        n = int(round(frac * NB))
        for i, sg in enumerate(segs):
            paint(img, *bbox[:2], sg, AMBER if i < n else SEG_DIM)
        for br in bars:
            paint(img, *bbox[:2], br & (pos >= 0) & (pos <= 1) & (pos > frac), SEG_DIM)
            paint(img, *bbox[:2], br & (pos >= 0) & (pos <= frac), AMBER)
        return img

    batt = [battery(f) for f in (0.05, 0.2, 0.4, 0.6, 0.8, 1.0)]
    base[bbox[1]:bbox[3], bbox[0]:bbox[2]] = batt[0]

    # steps
    nb = box_on_screen(1530, 750, 1720, 1310)
    inside, lcd_r = panel_interior(nb, 556, 692)
    ncrop = base[nb[1]:nb[3], nb[0]:nb[2]].copy()
    ncrop[inside] = lcd_r
    ang, rad = polar_ss(nb)
    ang = np.where(ang > 180, ang - 360, ang)
    inside_ss = np.kron(inside, np.ones((SS, SS), bool))
    NT, T0, T1 = 29, 17.0, -22.5
    for i in range(NT):
        t = T0 + (T1 - T0) * i / (NT - 1)
        r_in = 592 if i % 5 == 0 else 606
        tick = (np.abs(ang - t) <= 0.34) & (rad >= r_in) & (rad <= 628) & inside_ss
        paint(ncrop, *nb[:2], tick, TICK)

    def needle_at(theta):
        w, h = nb[2] - nb[0], nb[3] - nb[1]
        im = Image.new("L", (w * SS, h * SS), 0)
        d = ImageDraw.Draw(im)
        t = np.radians(theta)
        pts = []
        for r in (598, 654):
            x, y = on_screen(1024 + r * np.cos(t), 1024 + r * np.sin(t))
            pts.append(((x - nb[0]) * SS, (y - nb[1]) * SS))
        d.line(pts, fill=255, width=int(2.0 * SS))
        layer = down(glow_layer(np.asarray(im, float) / 255, AMBER, AMBER_GLOW, 1.2, 0.8))
        a = layer[..., 3:4] / 255.0
        return ncrop * (1 - a) + layer[..., :3] * a

    steps = [needle_at(T0 + (T1 - T0) * k / 10) for k in range(11)]
    base[nb[1]:nb[3], nb[0]:nb[2]] = steps[0]

    # --- time: squeezed upright DSEG over unlit segments ----------------------------------------------
    TS = int(round(200 * K))                       # 50 px: the design's digits are 200 px tall
    sw, sh = seg_geom(TS)
    gw, pitch = 34, int(round(144 * K))           # the design's bold digits: 34 px wide, 36 px apart
    time_y = int(round(on_screen(0, 868)[1])) - 2
    hour_x, min_x = int(round(on_screen(718, 0)[0])), int(round(on_screen(1068, 0)[0]))

    def squeeze(img):
        im = Image.fromarray(np.clip(img, 0, 255).astype(np.uint8), "RGBA").resize((gw, sh), Image.LANCZOS)
        out = np.zeros((sh, pitch, 4))
        out[:, :gw] = np.asarray(im, float)
        return out.astype(np.uint8)

    digits = [str(i) for i in range(10)]
    tframes = [squeeze(f) for f in seg_frames(digits, SEG7_UP, TS, sw, sh, AMBER, AMBER_GLOW)]
    # Unlit segments: faint amber without glow (a glow made a faint box around each digit).
    ghost_f = squeeze(seg_cell("8", SEG7_UP, TS, sw, sh, AMBER, AMBER, glow_a=0.0)).astype(float)
    ghost_f[..., 3] *= 0.16
    ghost_f = ghost_f.astype(np.uint8)
    for x in (hour_x, hour_x + pitch, min_x, min_x + pitch):
        composite(base, ghost_f, x, time_y)

    # --- date row: SUN · 13 DEC · 2026 in 14-segment, the dots static -----------------------------------
    DS = 12
    dw, dh = seg_geom(DS)                           # 10 px cells, as the design's 38.75 px pitch
    date_y = int(round(on_screen(0, 1125)[1])) - 2
    wday_x, day_x, mon_x, year_x = (int(round(on_screen(x, 0)[0])) for x in (728, 907, 997, 1165))
    dots = Image.new("L", (466 * SS, 466 * SS), 0)
    dd = ImageDraw.Draw(dots)
    for x in (875, 1135):
        cx, cy = on_screen(x, 1148)
        dd.rectangle([(cx - 1.3) * SS, (cy - 1.3) * SS, (cx + 1.3) * SS, (cy + 1.3) * SS], fill=255)
    composite(base, down(glow_layer(np.asarray(dots, float) / 255, AMBER, AMBER_GLOW, 0.8, 0.6)), 0, 0)

    # --- ONLINE: lit while the phone is connected, unlit when not ------------------------------------
    ox0, oy0, ox1, oy1 = box_on_screen(1188, 1193, 1327, 1250)
    online = base[oy0:oy1, ox0:ox1].copy()
    l = online.mean(axis=2, keepdims=True)
    warm = np.clip((online[..., 0:1] - online[..., 2:3] - 40) / 80, 0, 1)
    offline = online * (1 - warm) + (l * 0.3 + np.array([22, 22, 14])) * warm
    base[oy0:oy1, ox0:ox1] = offline

    # --- heart rate trace: a bright pulse runs along it (10 frames x 100 ms) ---------------------------
    ex0, ey0, ex1, ey1 = box_on_screen(862, 1546, 1160, 1630)
    ecg = base[ey0:ey1, ex0:ex1].astype(float)
    glow = np.clip((ecg[..., 0] - ecg[..., 2] - 30) / 90, 0, 1) * np.clip((ecg.max(axis=2) - 70) / 120, 0, 1)
    glow = np.clip(nd.gaussian_filter(glow, 0.8) * 1.4, 0, 1)
    dimmed = ecg * (1 - 0.55 * glow[..., None])
    xs = np.arange(ex1 - ex0)[None, :] * np.ones((ey1 - ey0, 1))
    ecg_frames = []
    for k in range(10):
        head = (k / 10) * (ex1 - ex0) * 1.25 - 6
        g = 0.45 + 0.85 * np.exp(-((xs - head) / 9.0) ** 2) * 1.0 + 0.25 * np.clip((head - xs) / 40, 0, 1) * (xs < head)
        ecg_frames.append(np.clip(dimmed + (ecg - dimmed) * g[..., None], 0, 255))
    base[ey0:ey1, ex0:ex1] = ecg_frames[0]

    # --- elements, bottom to top -------------------------------------------------------------------------
    dial.add("BLK_BGIMG", base, 0, 0, "bg", alnx=0)
    dial.add("BLK_ANIM", ecg_frames, ex0, ey0, "ecg", ctx=5)
    dial.add("BLK_BATTS", batt, bbox[0], bbox[1], "batt_gauge")
    dial.add("BLK_PROG2", steps, nb[0], nb[1], "steps_needle")

    dial.add("BLK_HOUR", tframes, hour_x, time_y, "hour")
    dial.add("BLK_MIN", tframes, min_x, time_y, "min")
    pm_x, pm_y = int(round(on_screen(1350, 0)[0])), int(round(on_screen(0, 1050)[1])) - 3
    dial.add("BLK_AMPM", cap_frames(["AM", "PM"], FONT, 9, 22, 15, AMBER, align="l"), pm_x, pm_y, "ampm")

    days = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"]
    months = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
    dial.add("BLK_WEEKD", seg_frames(days, SEG14_UP, DS, 3 * dw, dh, AMBER, AMBER_GLOW), wday_x, date_y, "weekday")
    dial.add("BLK_DAY", seg_frames(digits, SEG7_UP, DS, dw, dh, AMBER, AMBER_GLOW), day_x, date_y, "day")
    dial.add("BLK_MONTH", seg_frames(months, SEG14_UP, DS, 3 * dw, dh, AMBER, AMBER_GLOW), mon_x, date_y, "month")
    dial.add("BLK_YEAR", seg_frames(digits, SEG7_UP, DS, dw, dh, AMBER, AMBER_GLOW), year_x, date_y, "year")

    # pulse: amber 7-segment, right-aligned before "BPM"
    PS = 13                                         # the design's digits: 46 px tall, 40 px apart (bold)
    pw, ph = seg_geom(PS)
    pr = int(round(on_screen(1039, 0)[0]))
    dial.add("BLK_PULS", seg_frames(digits, SEG7_UP, PS, pw, ph, AMBER, AMBER_GLOW), pr,
             int(round(on_screen(0, 1484)[1])) - 2, "pulse", alnx=12)

    # Battery % and steps in their gauges' feet, turned as printed; anchored on the first glyph.
    for type_, chars, first, deg, name in (("BLK_BATTP", digits + ["%"], (417, 1262), -23.0, "batt_pct"),
                                           ("BLK_STEPS", digits, (1574, 1236), 22.0, "steps")):
        cx, cy = on_screen(*first)
        dx, dy = slant_step(7.5, deg)
        frames = turned_text(chars, 8, deg)
        side = frames[0].shape[1]
        dial.add(type_, frames, int(round(cx - side / 2)), int(round(cy)), name, alnx=1 | 16, ctx=dx, cty=dy)

    dial.add("BLK_CONN", [offline, online], ox0, oy0, "online")
    dial.finish()


if __name__ == "__main__":
    main()
