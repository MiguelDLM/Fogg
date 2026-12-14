#!/usr/bin/env python3
"""Time Lord: built from the asset sheet src/sheet.jpg (2720 x 1530). Run: python3 build.py -> build/dial.bin

The sheet holds the clean background (the disc on the left, the same layout as design.jpg) and the
parts on white: hands, centre cap,
icons and the pulse ring. src/design.jpg is the finished look (layout and colours of the numbers).
The background disc is used as it is; the parts are cut from the white by matting (colour against
white), scaled, and drawn as elements. Numbers, gauges and the time are drawn procedurally.
Coordinates in sheet pixels are named so; everything else is screen pixels (466).
"""
import os
import sys

import numpy as np
from PIL import Image, ImageFont
from scipy import ndimage as nd

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tools"))
from dialkit import (C, FONTS, S, SS, Dial, Slot, cap_frames, cap_mask, cap_ratio, composite,  # noqa: E402
                     down, glow_layer, slant_frames, slant_step)

SHEET = os.path.join(HERE, "src", "sheet.jpg")
DISC = (79, 127, 1316, 1364)            # the background disc in the sheet (r = 618 px)
LATO = os.path.join(FONTS, "Lato-Regular.ttf")
SANS = os.path.join(FONTS, "NotoSans-Bold.ttf")

TIME, TIME_GLOW = (206, 240, 250), (60, 170, 230)
DATE = (176, 212, 228)
LABEL = (196, 226, 238)
LABEL_DIM = (150, 192, 212)
OUTLINE = (8, 18, 34)
NAVY = (8, 18, 36)
PULSE = (222, 228, 234)
GROOVE, GROOVE_EDGE = (12, 26, 44), (70, 110, 134)
FILL, FILL_GLOW = (156, 226, 246), (60, 170, 230)
LOW = (240, 90, 80)
HAND_K = 0.29                           # sheet px -> screen px, hour and minute hands
SEC_K = 0.36                            # the second hand, as long as in design.jpg


def sheet():
    return np.asarray(Image.open(SHEET).convert("RGB")).astype(float)


def matte(img, box, strength):
    """Cut a part from the sheet's white: alpha from `strength` (0..1 per pixel), colour un-mixed from
    white. Returns float RGBA (sheet scale)."""
    x0, y0, x1, y1 = box
    p = img[y0:y1, x0:x1]
    a = np.clip(strength(p), 0, 1)
    rgb = (p - (1 - a[..., None]) * 255) / np.maximum(a[..., None], 1e-3)
    rgb = np.clip(rgb, 0, 255)
    return np.dstack([rgb, a * 255])


def gold(p):
    return (p[..., 0] - p[..., 2] - 14) / 46


def cyan(p):
    return (p[..., 2] - p[..., 0] - 14) / 46


def red(p):
    return (p[..., 0] - p[..., 1] - 30) / 70


def dark(p):
    return (255 - p.mean(axis=2) - 25) / 120


def scale(rgba, k, size=None):
    """Resize a float RGBA with premultiplied alpha -> uint8 RGBA."""
    a = rgba[..., 3:4] / 255
    pm = np.concatenate([rgba[..., :3] * a, a * 255], axis=2)
    h, w = rgba.shape[:2]
    size = size or (max(1, int(round(w * k))), max(1, int(round(h * k))))
    ch = [np.asarray(Image.fromarray(pm[..., i].astype(np.float32), "F").resize(size, Image.LANCZOS))
          for i in range(4)]
    al = np.clip(ch[3], 0, 255)
    rgb = np.stack(ch[:3], axis=2) / np.maximum(al[..., None] / 255, 1e-3)
    out = np.dstack([np.clip(rgb, 0, 255), al])
    out[al < 3] = 0
    return out.astype(np.uint8)


def hand(img, box, pivot, strength, k=HAND_K):
    """A hand pointing up, cut from the sheet, scaled by HAND_K, in an odd-width image whose pivot is a
    whole pixel. Returns (rgba, ctx, cty)."""
    x0, y0, x1, y1 = box
    px, py = pivot
    half = int(np.ceil(max(px - x0, x1 - px) * k)) + 2
    top = int(np.ceil((py - y0) * k)) + 2
    bot = int(np.ceil((y1 - py) * k)) + 2
    # sheet box that maps exactly onto the output pixels, pivot at the centre of pixel (half, top)
    sx0, sy0 = px - (half + 0.5) / k, py - (top + 0.5) / k
    w, h = 2 * half + 1, top + bot + 1
    # the slot along the blade stays transparent: the dial shows through it
    big = matte(img, (int(sx0) - 2, int(sy0) - 2, int(sx0 + w / k) + 3, int(sy0 + h / k) + 3), strength)
    big = big.astype(np.float32)
    ox, oy = sx0 - (int(sx0) - 2), sy0 - (int(sy0) - 2)
    a = big[..., 3:4] / 255
    pm = np.concatenate([big[..., :3] * a, a * 255], axis=2)
    ch = [np.asarray(Image.fromarray(pm[..., i], "F").resize(
        (w, h), Image.LANCZOS, box=(ox, oy, ox + w / k, oy + h / k))) for i in range(4)]
    al = np.clip(ch[3], 0, 255)
    rgb = np.stack(ch[:3], axis=2) / np.maximum(al[..., None] / 255, 1e-3)
    out = np.dstack([np.clip(rgb, 0, 255), al])
    out[al < 3] = 0
    return out.astype(np.uint8), half, top


def add_hand(dial, type_, part, name):
    """A hand element. The firmware takes the pivot as cty = its x from the image's left edge and
    ctx = its distance in rows from the image's last row (h - 1 - y), and turns the hand about
    (posx, posy) [E: jlufw-emu, ring hole centred within 0.3 px at 0, 90, 180 and 270 degrees]."""
    rgba, px, py = part
    dial.add(type_, rgba, 233, 233, name, alnx=0, ctx=rgba.shape[0] - 1 - py, cty=px, comp=0)


class Gauge(Slot):
    """The reference's gauge: a groove concentric with the screen, its fill lit with a glow."""

    def lit(self, frac, color, inset=0.6):
        a0, a1 = self.span
        if frac <= 0:
            m = np.zeros_like(self.rad)
        else:
            m = self._capsule(a0, a0 + (a1 - a0) * frac, self.hw - inset)
        return down(glow_layer(m, color, FILL_GLOW, 1.2, 0.6))


def arc_label(base, text, r, mid, cap, color, spacing=1.18, occ=None):
    """Static text along a circle of radius r around the screen centre, centred on angle `mid`
    (degrees, 0 = 3 o'clock, clockwise), letters upright towards the outside, read clockwise."""
    f = ImageFont.truetype(LATO, max(1, int(round(cap / cap_ratio(LATO) * SS))))
    widths = [f.getlength(ch) / SS * spacing for ch in text]
    total = sum(widths)
    pos = -total / 2
    for ch, w in zip(text, widths):
        ang = mid + np.degrees((pos + w / 2) / r)
        pos += w
        box = int(cap * 3)
        m = cap_mask(ch, LATO, cap, box, box)
        im = Image.fromarray((m * 255).astype(np.uint8)).rotate(-(ang + 90), Image.BICUBIC)
        m = np.asarray(im, float) / 255
        lay = down(np.dstack([np.zeros(m.shape + (3,)) + color, m * 255]))
        x = C + r * np.cos(np.radians(ang)) - box / 2
        y = C + r * np.sin(np.radians(ang)) - box / 2
        if occ is not None:
            put(occ, lay, int(round(x)), int(round(y)))
        else:
            composite(base, lay, int(round(x)), int(round(y)))


def put(occ, layer, x, y):
    """Add an RGBA layer's coverage to the occluder mask (screen size)."""
    h, w = layer.shape[:2]
    occ[y:y + h, x:x + w] = np.maximum(occ[y:y + h, x:x + w], layer[..., 3] / 255.0)


def slanted(frames, deg, pitch, n, ax, ay, occ):
    """Mark where the dial-ext mod draws n turned glyphs, the first centred on (ax, ay)."""
    side = frames[0].shape[0]
    dx, dy = slant_step(pitch, deg)
    cover = np.max([f[..., 3] for f in frames], axis=0)
    lay = np.zeros((side, side, 4))
    lay[..., 3] = cover
    for i in range(n):
        put(occ, lay, int(round(ax - side / 2 + i * dx)), int(round(ay - side / 2 + i * dy)))
    return dx, dy


def main(here=HERE, dual=False):
    """dual=False: hands and digits show the watch's time. dual=True (Time Lord Dual): the digits are
    the watch's time and the hour / minute hands the second zone's (Fogg 1.3.0, dial-ext)."""
    img = sheet()
    dial = Dial(here)

    # --- background: the clean disc, the corners outside the round screen black --------------------
    base = np.asarray(Image.open(SHEET).convert("RGB").resize((S, S), Image.LANCZOS, box=DISC)).astype(float)
    yy, xx = np.mgrid[0:S, 0:S]
    r = np.hypot(xx + 0.5 - S / 2, yy + 0.5 - S / 2)
    base *= np.clip(S / 2 + 0.5 - r, 0, 1)[..., None]

    # Everything is placed where design.jpg has it (design px -> screen: (v - 221 | 224) * 233 / 802).
    # The sheet's gold lines run under several of these spots, so the background is first shaded
    # dark under each element (occluder mask, grown and softened): nothing of the dial is drawn
    # through or under a gold line.
    occ = np.zeros((S, S))
    digits = [str(i) for i in range(10)]

    # --- gauges: grooves concentric with the screen, upper left (battery, fills upwards) and upper
    # right (steps, fills downwards). Measured: fill r 516..536, groove 513..539, battery -157..-116
    # deg, steps mirrored.
    k = 233 / 802
    batt = Gauge((-157, -116), (513 * k, 539 * k), start="a0")
    steps = Gauge((-64, -23), (513 * k, 539 * k), start="a0")
    for g in (batt, steps):
        m = g._capsule(*g.span, g.hw + 1.5)
        put(occ, down(np.dstack([np.zeros(m.shape + (3,)), m * 255])), *g.box[:2])
    arc_label(base, "ARTRON", 174, -136, 9, LABEL_DIM, occ=occ)
    arc_label(base, "STEPS", 174, -46, 9, LABEL_DIM, occ=occ)

    # icons, turned as in the design: the battery standing at -30 deg, the footprints at +20
    # icons: the sheet has them turned as in the design
    icon_k = 0.27
    bicon = scale(matte(img, (1558, 1211, 1624, 1279), lambda p: np.maximum(dark(p), cyan(p))), icon_k)
    ficon = scale(matte(img, (2059, 1242, 2106, 1308), lambda p: np.maximum(dark(p), cyan(p))), icon_k)
    icons = []
    for ic, (cx, cy) in ((bicon, (120.6, 154.5)), (ficon, (349.8, 157.7))):
        ic = ic.astype(float)
        ic[..., :3] = ic[..., :3] * 0.25 + np.array(LABEL) * 0.75        # light on the dark disc
        ic = np.clip(ic, 0, 255).astype(np.uint8)
        x, y = int(round(cx - ic.shape[1] / 2)), int(round(cy - ic.shape[0] / 2))
        put(occ, ic, x, y)
        icons.append((ic, x, y))

    # numbers along the gauges as in the design ("88%" reads up at -37 deg, "8,800" down at +39):
    # Fogg firmware (dial-ext) turns them; a stock firmware shows the turned glyphs in one row
    NCAP, PITCH = 10, 9
    num = cap_frames(digits, LATO, NCAP, 10, 15, LABEL, outline=OUTLINE, outline_w=1.0)
    pct = num + cap_frames(["%"], LATO, NCAP, 10, 15, LABEL, outline=OUTLINE, outline_w=1.0)
    BDEG, BX, BY = -37, 129.0, 143.2                      # first glyph's centre
    SDEG, SX, SY = 39, 317.8, 125.8
    bfr, sfr = slant_frames(pct, BDEG), slant_frames(num, SDEG)
    bstep = slanted(bfr, BDEG, PITCH, 4, BX, BY, occ)      # "100%"
    sstep = slanted(sfr, SDEG, PITCH, 5, SX, SY, occ)      # "12345"

    # --- time, AM/PM and date: caps of the time 283..313, date caps from 326 -------------------------
    TCAP, TW, TH = 30, 48, 40
    time_y, hour_x, min_x, colon_x = 278, 175, 236, 229
    ampm_x, ampm_y = 289, 303
    DCAP, DH = 10, 16
    date_y = 323
    wday_x, day_x, month_x, year_x = 181, 207, 223, 265
    dots_x = (201, 260)

    def glow_digits(texts, cap, w, h):
        return [down(glow_layer(cap_mask(t, LATO, cap, w, h), TIME, TIME_GLOW, 1.0, 0.6)) for t in texts]

    tframes = glow_digits(digits, TCAP, TW // 2, TH)
    apframes = glow_digits(["AM", "PM"], 8, 22, 16)
    colon = down(glow_layer(cap_mask(":", LATO, TCAP, 14, TH), TIME, TIME_GLOW, 1.0, 0.6))
    days = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"]
    months = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
    wframes = cap_frames(days, LATO, DCAP, 36, DH, DATE)
    dframes = cap_frames(digits, LATO, DCAP, 8, DH, DATE)
    mframes = cap_frames(months, LATO, DCAP, 34, DH, DATE)
    dot = cap_mask("·", LATO, DCAP * 1.6, 8, DH)
    dot = down(np.dstack([np.zeros(dot.shape + (3,)) + DATE, dot * 255]))

    def cover(frames):
        f = frames[0].copy()
        f[..., 3] = np.max([g[..., 3] for g in frames], axis=0)
        return f

    for fr, x, y, n in ((tframes, hour_x, time_y, 2), (tframes, min_x, time_y, 2),
                        (dframes, day_x, date_y, 2), (dframes, year_x, date_y, 4)):
        for i in range(n):
            put(occ, cover(fr), x + i * fr[0].shape[1], y)
    put(occ, colon, colon_x - 7, time_y)
    put(occ, cover(apframes), ampm_x, ampm_y)
    put(occ, cover(wframes), wday_x - 18, date_y)
    put(occ, cover(mframes), month_x, date_y)
    for sx in dots_x:
        put(occ, dot, sx - 4, date_y)

    # --- shade the background under all of it -----------------------------------------------------
    shade = nd.gaussian_filter(nd.binary_dilation(occ > 0.1, iterations=3).astype(float), 1.6)
    shade = np.clip(shade * 1.15, 0, 1)[..., None] * 0.9
    base = base * (1 - shade) + np.array(NAVY, float) * shade

    # --- static parts on the shaded background ----------------------------------------------------
    for g in (batt, steps):
        g.background(base, GROOVE, GROOVE_EDGE, edge_w=1.2)
    arc_label(base, "ARTRON", 174, -136, 9, LABEL_DIM)
    arc_label(base, "STEPS", 174, -46, 9, LABEL_DIM)
    for ic, x, y in icons:
        composite(base, ic, x, y)
    composite(base, colon, colon_x - 7, time_y)
    for sx in dots_x:
        composite(base, dot, sx - 4, date_y)

    # --- pulse: inside the background's bottom circle, as in the design: hearts, "72 BPM", a small heart
    hk = 0.27
    heart_src = matte(img, (2404, 1103, 2496, 1178), red)
    HX, HY, HW, HH = 233.7, 385.5, 31, 27          # hearts' centre; the beat's crop (w x h)
    hx0, hy0 = int(round(HX - HW / 2)), int(round(HY - HH / 2))
    no_hearts = base[hy0:hy0 + HH, hx0:hx0 + HW].copy()

    def hearts_at(k):
        """The crop with the hearts scaled by k, cut again from the sheet at that size (no resampling
        of a small image), centred where the design has them."""
        crop = no_hearts.copy()
        h = scale(heart_src, hk * k)
        composite(crop, h, int(round(HX - hx0 - h.shape[1] / 2)), int(round(HY - hy0 - h.shape[0] / 2)))
        return crop

    base[hy0:hy0 + HH, hx0:hx0 + HW] = hearts_at(1.0)
    small = scale(matte(img, (2436, 1255, 2468, 1283), red), hk)
    composite(base, small, int(round(233 - small.shape[1] / 2)), int(round(420 - small.shape[0] / 2)))
    PCAP, PH = 9, 14
    pulse_x, pulse_y = 226, 399                   # right edge of the number, "BPM" after it
    bpm = cap_frames(["BPM"], LATO, PCAP, 26, PH, PULSE, align="l")[0]
    composite(base, bpm, 229, pulse_y)

    dial.add("BLK_BGIMG", base, 0, 0, "bg", alnx=0)

    # --- the lamp on the TARDIS roof flashes: 16 frames x 100 ms, one flash every 1.6 s ---------------
    # Frame 0 is the background as it is (so the preview and the still dial match); the flash is a
    # light added over it, a white core and a cyan halo, gone well inside the 33 px crop.
    LX, LY, LR = 233, 56, 16                       # lamp centre (measured on bg), crop half-size
    lamp = base[LY - LR:LY + LR + 1, LX - LR:LX + LR + 1].copy()
    gy, gx = np.mgrid[-LR:LR + 1, -LR:LR + 1]
    d2 = gx ** 2 + gy ** 2
    core = np.exp(-d2 / (2 * 1.3 ** 2))[..., None] * np.array([255, 255, 255], float)
    halo = np.exp(-d2 / (2 * 5.5 ** 2))[..., None] * np.array([110, 200, 255], float)
    light = np.clip(core * 1.2 + halo * 1.1, 0, 255)
    beat = [0, 0.35, 0.85, 1.0, 0.75, 0.45, 0.25, 0.12, 0.05, 0, 0, 0, 0, 0, 0, 0]
    flash = [255 - (255 - lamp) * (1 - light * k / 255) for k in beat]   # screen blend
    dial.add("BLK_ANIM", flash, LX - LR, LY - LR, "lamp", ctx=5)

    # --- the hearts beat: "lub-dub" then rest, 8 frames x 100 ms (75 bpm); frame 0 = the still dial ---
    beat = [1.0, 1.2, 1.06, 1.15, 1.0, 1.0, 1.0, 1.0]
    dial.add("BLK_ANIM", [hearts_at(k) for k in beat], hx0, hy0, "hearts", ctx=5)

    # --- elements -----------------------------------------------------------------------------------
    levels = (0.05, 0.2, 0.4, 0.6, 0.8, 1.0)
    dial.add("BLK_BATTS", [batt.lit(f, LOW if f <= 0.2 else FILL) for f in levels], *batt.box[:2], "batt_arc")
    dial.add("BLK_PROG2", [steps.lit(n / 10, FILL) for n in range(11)], *steps.box[:2], "steps_arc")
    side = bfr[0].shape[0]
    dial.add("BLK_BATTP", bfr, int(round(BX - side / 2)), int(round(BY)), "batt_pct", alnx=1 | 16,
             ctx=bstep[0], cty=bstep[1])
    side = sfr[0].shape[0]
    dial.add("BLK_STEPS", sfr, int(round(SX - side / 2)), int(round(SY)), "steps", alnx=1 | 16,
             ctx=sstep[0], cty=sstep[1])
    pulse = cap_frames(digits, LATO, PCAP, 7, PH, PULSE)
    dial.add("BLK_PULS", pulse, pulse_x, pulse_y, "pulse", alnx=12)

    dial.add("BLK_HOUR", tframes, hour_x, time_y, "hour")
    dial.add("BLK_MIN", tframes, min_x, time_y, "min")
    dial.add("BLK_AMPM", apframes, ampm_x, ampm_y, "ampm")
    dial.add("BLK_WEEKD", wframes, wday_x, date_y, "weekday", alnx=10)
    dial.add("BLK_DAY", dframes, day_x, date_y, "day")
    dial.add("BLK_MONTH", mframes, month_x, date_y, "month")
    dial.add("BLK_YEAR", dframes, year_x, date_y, "year")

    # --- hands and cap (the sheet's parts) ------------------------------------------------------------
    hh = hand(img, (1484, 300, 1601, 771), (1542.8, 712.6), gold)
    mh = hand(img, (1755, 140, 1857, 771), (1806.2, 719.8), gold)
    sh = hand(img, (2035, 138, 2099, 772), (2067.9, 620.7), cyan, k=SEC_K)
    # dual: the hour and minute hands show the first world-clock city (the watch's own time when the
    # list has none); the second hand is the same in every zone
    add_hand(dial, "BLK_ZONEARMH" if dual else "BLK_ARMH", hh, "hour_hand")
    add_hand(dial, "BLK_ZONEARMM" if dual else "BLK_ARMM", mh, "min_hand")
    add_hand(dial, "BLK_ARMS", sh, "sec_hand")
    # odd size: its centre pixel is the hands' pivot (233, 233)
    cap = scale(matte(img, (2383, 262, 2471, 350), gold), 0, size=(27, 27))
    dial.add("BLK_BIGYO", cap, 233 - 13, 233 - 13, "cap")

    dial.finish()


if __name__ == "__main__":
    main()
