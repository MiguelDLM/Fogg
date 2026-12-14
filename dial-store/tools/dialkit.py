"""dialkit: shared helpers for the dials in dial-store/dials/ (see dial-store/GUIDE.md).

A dial's build.py makes its layers as numpy arrays (RGB or RGBA, uint8), hands them to `Dial.add`, and
calls `Dial.finish()`, which writes build/<layer>.png + build/dial_desc.json, compiles build/dial.bin
with dial-designer/public/comp_decomp.py, and checks the limits the firmware imposes.

Everything is drawn at SS x the final size and reduced with premultiplied alpha, so edges are smooth
on the 466 x 466 screen.
"""
import json
import os
import struct
import subprocess
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy import ndimage as nd

TOOLS = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(TOOLS)                      # dial-store/
REPO = os.path.dirname(ROOT)
FONTS = os.path.join(ROOT, "fonts")
SEG7 = os.path.join(FONTS, "DSEG7Classic-BoldItalic.ttf")
SEG14 = os.path.join(FONTS, "DSEG14Classic-BoldItalic.ttf")
SEG7_UP = os.path.join(FONTS, "DSEG7Classic-Bold.ttf")      # upright
SEG14_UP = os.path.join(FONTS, "DSEG14Classic-Bold.ttf")
SANS = os.path.join(FONTS, "NotoSans-Bold.ttf")
COMPILER = os.path.join(REPO, "dial-designer", "public", "comp_decomp.py")

S = 466                 # screen (Kronos Thunder, round AMOLED)
C = (S - 1) / 2         # screen centre
SS = 4                  # supersampling
SLOT = 0xF0000          # the custom dial slot, 983 040 bytes (firmware/docs/03-watchfaces.md)
MAX_ELEMENTS = 24
MAX_FRAMES = 24
PREVIEW = 280

# Frames each element type expects ([E] = checked in jlufw-emu with the Thunder V006 firmware).
FRAMES = {
    "BLK_BGIMG": (1,), "BLK_PREV": (1,),
    "BLK_YEAR": (10,),            # [E] 4 digits
    "BLK_MONTH": (10, 12),        # [E] 12 frames = month name, frame 0 = January
    "BLK_DAY": (10,), "BLK_HOUR": (10,), "BLK_MIN": (10,), "BLK_SEC": (10,),  # [E] 2 digits, leading 0
    "BLK_AMPM": (2,),             # [E] 0 = AM, 1 = PM; not drawn in 24 h mode
    "BLK_WEEKD": (7,),            # 0 = Sunday (firmware doc 03)
    "BLK_STEPS": (10,),           # [E] no leading zeros
    "BLK_PULS": (10,), "BLK_CALOR": (10,), "BLK_DIST": (11,),
    "BLK_BATTP": (11,),           # [E] "NN%": digits, then '%' in frame 10
    "BLK_BATTS": (6,),            # [E] 6 battery levels (<=5, <=20, <=40, <=60, <=80, <=100 %)
    "BLK_PROG2": (11,),           # [E] steps / goal in 11 levels (0 %, 10 % ... 100 %)
    "BLK_PROG1": (11,), "BLK_PROG3": (11,),
    "BLK_CONN": (2,),             # 0 = disconnected, 1 = connected (format guide; not seen in jlufw-emu)
    "BLK_WEAT": (12,), "BLK_TEMP": (12,),
    "BLK_ANIM": tuple(range(2, MAX_FRAMES + 1)),
    "BLK_BIGYO": (1,),
    "BLK_ARMH": (1,), "BLK_ARMM": (1,), "BLK_ARMS": (1,),
    # Fogg firmware (dial-ext mod), second time zone = the first city of the watch's world clock.
    # A stock firmware draws none of them. See "Second time zone" below.
    "BLK_ZONEH": (10,), "BLK_ZONEM": (10,),   # 2 digits, leading 0; hour follows 12 / 24 h
    "BLK_ZONEAP": (2,),           # 0 = AM, 1 = PM; not drawn in 24 h mode
    "BLK_ZONED": (3,),            # the city's day: 0 = the day before yours, 1 = same day, 2 = day after
    "BLK_ZONEN": (1,),            # the city's name, system font, in the frame's box (Dial.zone_name)
    "BLK_ZONEARMH": (1,), "BLK_ZONEARMM": (1,),   # hands with the zone's time (Fogg 1.3.0), as BLK_ARMH / M
}


# ------------------------------------------------------------------ the dial and its elements

class Dial:
    """Collects the elements in drawing order (first = bottom) and compiles them."""

    def __init__(self, here):
        self.here = here
        self.out = os.path.join(here, "build")
        os.makedirs(self.out, exist_ok=True)
        self.blocks = []

    def add(self, type_, frames, x, y, name, alnx=9, ctx=0, cty=0, comp=4):
        """One element. `frames` is an array (one frame) or a list of equal-sized frames.

        RGBA arrays become RGBA5658 elements (alpha blended over what is below), RGB arrays RGB565.
        `alnx`: 9 / 0 = x is the left edge, 10 = x is the centre, 12 = x is the right edge.
        For BLK_ANIM, `ctx` is the frame time in 20 ms units; 0 stops the animation.
        """
        if isinstance(frames, np.ndarray):
            frames = [frames]
        h, w = frames[0].shape[:2]
        rgba = frames[0].ndim == 3 and frames[0].shape[2] == 4
        for f in frames:
            if f.shape != frames[0].shape:
                raise ValueError(f"{name}: frames of different sizes")
        allowed = FRAMES.get(type_)
        if allowed and len(frames) not in allowed:
            raise ValueError(f"{name}: {type_} takes {allowed} frames, got {len(frames)}")
        if type_ == "BLK_ANIM" and ctx <= 0:
            raise ValueError(f"{name}: an animation needs ctx > 0 (frame time in 20 ms units)")
        arr = np.clip(np.concatenate(frames, axis=0), 0, 255).astype(np.uint8)
        fname = f"{name}.png"
        Image.fromarray(arr, "RGBA" if rgba else "RGB").save(os.path.join(self.out, fname))
        if not (-128 <= ctx <= 255 and -128 <= cty <= 255):
            raise ValueError(f"{name}: ctx / cty are one byte")
        self.blocks.append(dict(type=type_, frms=len(frames), fname=fname, colsp="RGBA" if rgba else "RGB",
                                width=w, height=h, posx=int(x), posy=int(y), alnx=alnx, comp=comp,
                                ctx=int(ctx) & 0xFF, cty=int(cty) & 0xFF))

    def zone_name(self, x, cap_y, w, color, name="zone_name", alnx=9):
        """The second zone's city name (BLK_ZONEN), drawn by the dial-ext mod in the watch's system
        font, which has one size: capitals 26 px tall, a 51 px line [E]. `cap_y` is the top of the
        capitals; descenders reach about cap_y + 34. `x` and `alnx` (9 left, 10 centre, 12 right) place
        the text horizontally in a `w` px wide box; longer names are cut at its edges. `color` is RGB;
        it travels as RGB565 in ctx / cty. Nothing of the frame itself is drawn."""
        if alnx not in (9, 10, 12):
            raise ValueError(f"{name}: alnx 9, 10 or 12 (the box's top is fixed by cap_y)")
        r, g, b = color
        c = (r >> 3) << 11 | (g >> 2) << 5 | b >> 3
        self.add("BLK_ZONEN", np.zeros((ZONE_LINE, w, 3)), x, cap_y - ZONE_CAP_TOP, name, alnx=alnx,
                 ctx=c & 0xFF, cty=c >> 8)

    def finish(self):
        """Preview first, checks, dial_desc.json, compile. Returns the path of build/dial.bin."""
        prev = os.path.join(self.here, "preview.png")
        if os.path.exists(prev):
            p = Image.open(prev).convert("RGB")
        else:
            bg = next(b for b in self.blocks if b["type"] == "BLK_BGIMG")
            p = Image.open(os.path.join(self.out, bg["fname"])).convert("RGB")
            print("preview.png missing: using the background (make one with tools/render.py DIAL_DIR --preview)")
        if p.size != (PREVIEW, PREVIEW):
            p = p.resize((PREVIEW, PREVIEW), Image.LANCZOS)
        p.save(os.path.join(self.out, "preview.png"))
        blocks = [dict(type="BLK_PREV", frms=1, fname="preview.png", colsp="RGB", width=PREVIEW,
                       height=PREVIEW, posx=0, posy=0, alnx=0, comp=4, ctx=0, cty=0)] + self.blocks

        if len(blocks) > MAX_ELEMENTS:
            raise SystemExit(f"{len(blocks)} elements: the firmware loads at most {MAX_ELEMENTS}")
        for b in blocks:
            if b["frms"] > MAX_FRAMES:
                raise SystemExit(f"{b['fname']}: {b['frms']} frames, at most {MAX_FRAMES}")
            # a hand's position is its pivot, not its top-left corner
            if b["type"] not in ("BLK_PREV", "BLK_ARMH", "BLK_ARMM", "BLK_ARMS", "BLK_ZONEARMH", "BLK_ZONEARMM") and (
                    b["posx"] < 0 or b["posy"] < 0 or b["posy"] + b["height"] > S):
                raise SystemExit(f"{b['fname']}: outside the {S}x{S} screen")
        with open(os.path.join(self.out, "dial_desc.json"), "w") as f:
            json.dump(dict(blocks=blocks), f, indent=1)

        out_bin = os.path.join(self.out, "dial.bin")
        subprocess.run([sys.executable, COMPILER, "-c", self.out, out_bin], check=True,
                       stdout=subprocess.DEVNULL)
        report(out_bin, blocks)
        return out_bin


def report(path, blocks=None):
    """Bytes per element and the total against the slot; stops when the dial does not fit."""
    d = open(path, "rb").read()
    pl, n, _ = struct.unpack_from("<HBB", d, 0)
    plt = [struct.unpack_from("<I", d, 4 + n * 20 + 4 * k)[0] for k in range(pl)]
    for i in range(n):
        o = 4 + i * 20
        pic, fr = d[o + 4], d[o + 14]
        name = blocks[i]["fname"] if blocks else f"#{i}"
        print(f"  {name:20s} {sum(plt[pic:pic + fr]):8d} B")
    print(f"{path}: {len(d)} B = {len(d) / SLOT:.0%} of the {SLOT}-byte slot, {n} elements")
    if len(d) > SLOT:
        raise SystemExit("the dial does not fit in the watch's slot")


# ------------------------------------------------------------------ the source picture

def design_crop(path, crop):
    """The design, cropped to the screen circle and scaled to S x S, as a float RGB array."""
    return np.asarray(Image.open(path).convert("RGB").crop(crop).resize((S, S), Image.LANCZOS)).astype(float)


def mask_to_screen(mask, crop, threshold=20):
    """A boolean mask drawn on the full-size design, mapped to the S x S screen."""
    m = Image.fromarray((mask * 255).astype(np.uint8)).crop(crop).resize((S, S), Image.BILINEAR)
    return np.asarray(m) > threshold


def coons_fill(img, box):
    """Replace a rectangle by a smooth surface built from its border (LCD panel interiors)."""
    x0, y0, x1, y1 = box
    a = img[y0:y1 + 1, x0:x1 + 1].astype(float)
    h, w = a.shape[:2]

    def edge(v):
        # Robust against glow touching the border: low percentile, then smooth.
        v = nd.percentile_filter(v, 30, size=(9, 1))
        return nd.uniform_filter1d(v, 9, axis=0)

    top, bot = edge(a[0]), edge(a[-1])
    lef, rig = edge(a[:, 0]), edge(a[:, -1])
    u = np.linspace(0, 1, w)[None, :, None]
    v = np.linspace(0, 1, h)[:, None, None]
    p = ((1 - v) * top[None] + v * bot[None] + (1 - u) * lef[:, None] + u * rig[:, None]
         - ((1 - u) * (1 - v) * top[0] + u * (1 - v) * top[-1] + (1 - u) * v * bot[0] + u * v * bot[-1]))
    img[y0:y1 + 1, x0:x1 + 1] = np.clip(p, 0, 255)


def inpaint(img, mask, iters=600, noise=0.0, seed=1, smooth_start=False):
    """Harmonic fill of the masked pixels from their surroundings (text printed on metal).

    smooth_start: begin from a normalized-convolution guess instead of black. Needed for holes wider
    than about 20 px (a big printed time), where 600 iterations from black leave a dark core."""
    f = img.astype(float)
    m = mask.astype(bool)
    f[m] = 0
    if smooth_start:
        known = (~m).astype(float)
        guess = np.zeros_like(f)
        for sigma in (4, 12, 32):
            wk = nd.gaussian_filter(known, sigma)
            for c in range(f.shape[2]):
                g = nd.gaussian_filter(f[..., c] * known, sigma) / np.maximum(wk, 1e-6)
                fill = (guess[..., c] == 0) & (wk > 0.02)
                guess[..., c] = np.where(fill, g, guess[..., c])
        f[m] = guess[m]
    for _ in range(iters):
        avg = (np.roll(f, 1, 0) + np.roll(f, -1, 0) + np.roll(f, 1, 1) + np.roll(f, -1, 1)) / 4
        f[m] = avg[m]
    if noise:
        rng = np.random.default_rng(seed)
        n = nd.gaussian_filter(rng.normal(0, 1, f.shape[:2]), 0.6) * noise
        f[m] += n[m][:, None]
    img[:] = np.clip(f, 0, 255)


# ------------------------------------------------------------------ drawing

def glow_layer(mask, core, glow, glow_r, glow_a):
    """mask (SS scale, 0..1) -> float RGBA at SS scale: lit core plus a soft glow around it."""
    g = nd.gaussian_filter(mask, glow_r * SS) if glow_r else np.zeros_like(mask)
    ga = np.clip(g * glow_a, 0, 1)
    alpha = np.clip(mask + ga * (1 - mask), 0, 1)
    rgb = np.empty(mask.shape + (3,))
    for i in range(3):
        rgb[..., i] = (mask * core[i] + ga * (1 - mask) * glow[i]) / np.maximum(alpha, 1e-6)
    return np.dstack([rgb, alpha * 255])


def down(rgba):
    """Reduce an SS-scale float RGBA image with premultiplied alpha -> uint8 RGBA."""
    h, w = rgba.shape[0] // SS, rgba.shape[1] // SS
    a = rgba[..., 3:4] / 255
    pm = np.concatenate([rgba[..., :3] * a, a], axis=2)
    pm = pm[:h * SS, :w * SS].reshape(h, SS, w, SS, 4).mean(axis=(1, 3))
    al = pm[..., 3:4]
    rgb = pm[..., :3] / np.maximum(al, 1e-6)
    return np.dstack([np.clip(rgb, 0, 255), np.clip(al * 255, 0, 255)]).astype(np.uint8)


def text_mask(text, font_path, size, w, h, dx=0, dy=0, anchor="la"):
    """Text as a float mask at SS scale in a w x h box (screen pixels)."""
    im = Image.new("L", (w * SS, h * SS), 0)
    f = ImageFont.truetype(font_path, size * SS)
    ImageDraw.Draw(im).text((dx * SS, dy * SS), text, fill=255, font=f, anchor=anchor)
    return np.asarray(im, float) / 255


def seg_geom(size):
    """Frame (w, h) of one DSEG cell whose glyphs are `size` px tall: w = the advance (0.816 em)."""
    return int(round(size * 0.816)), int(round(size)) + 4


def seg_cell(text, font, size, w, h, core, glow, glow_r=0.9, glow_a=0.9):
    """Lit segment text (RGBA) for one frame: core colour plus glow, on transparent."""
    m = text_mask(text, font, size, w, h, dx=0, dy=(h - size) / 2)
    return down(glow_layer(m, core, glow, glow_r, glow_a))


def seg_frames(texts, font, size, w, h, core, glow):
    return [seg_cell(t, font, size, w, h, core, glow) for t in texts]


def ghost(base, text, font, size, x, y, w, h, col):
    """Unlit segments drawn into the background (DSEG: '8' / '~' light every segment)."""
    m = text_mask(text, font, size, w, h, dy=(h - size) / 2)
    g = np.dstack([np.zeros(m.shape + (3,)) + col, m * 255])
    composite(base, down(g), int(x), int(y))


def print_frames(chars, w, h, size, fg=(236, 238, 236), shadow=(10, 10, 10), font=SANS, pct_scale=0.8):
    """Printed characters with a 0.8 px drop shadow, one centred per frame (RGBA)."""
    out = []
    for ch in chars:
        m = text_mask(ch, font, size, w, h, dx=w / 2, dy=h / 2, anchor="mm")
        if ch == "%":
            m = text_mask(ch, font, size * pct_scale, w, h, dx=w / 2, dy=h / 2 + 0.5, anchor="mm")
        sh = nd.shift(m, (0.8 * SS, 0.8 * SS), order=1)
        lay = np.zeros(m.shape + (4,))
        a = np.clip(m + 0.7 * sh * (1 - m), 0, 1)
        for c, (f_, b_) in enumerate(zip(fg, shadow)):
            lay[..., c] = (m * f_ + 0.7 * sh * (1 - m) * b_) / np.maximum(a, 1e-6)
        lay[..., 3] = a * 255
        out.append(down(lay))
    return out


def cap_ratio(font_path):
    """Cap height / font size, measured on 'H'."""
    f = ImageFont.truetype(font_path, 1000)
    b = f.getbbox("H")
    return (b[3] - b[1]) / 1000


def cap_mask(text, font_path, cap, w, h, align="m", stroke=0):
    """Text as a float mask (SS scale) in a w x h box, caps `cap` px tall and centred vertically.
    align: "l", "m" or "r" in the box. stroke: outline width in px (PIL stroke)."""
    size = cap / cap_ratio(font_path)
    im = Image.new("L", (w * SS, h * SS), 0)
    f = ImageFont.truetype(font_path, max(1, int(round(size * SS))))
    x = {"l": stroke, "m": w / 2, "r": w - stroke}[align] * SS
    ImageDraw.Draw(im).text((x, (h + cap) / 2 * SS), text, fill=255, font=f, anchor=align + "s",
                            stroke_width=int(round(stroke * SS)), stroke_fill=255)
    return np.asarray(im, float) / 255


def cap_frames(texts, font_path, cap, w, h, fg, align="m", outline=None, outline_w=0.0, shadow=None):
    """Flat text frames (RGBA), caps `cap` px tall, centred vertically in w x h. Optional outline
    (colour, width px) behind the fill and a 1 px drop shadow. Flat colour keeps the RLE small."""
    out = []
    for t in texts:
        fill = cap_mask(t, font_path, cap, w, h, align)
        rgb = np.zeros(fill.shape + (3,)) + fg
        a = fill.copy()
        if outline is not None and outline_w > 0:
            o = cap_mask(t, font_path, cap, w, h, align, stroke=outline_w)
            rgb = fill[..., None] * np.array(fg, float) + (1 - fill[..., None]) * np.array(outline, float)
            a = np.maximum(fill, o)
        if shadow is not None:
            sh = nd.shift(a, (SS, SS), order=1) * (1 - a)
            rgb = (rgb * a[..., None] + np.array(shadow, float) * 0.6 * sh[..., None]) / np.maximum(a + 0.6 * sh, 1e-6)[..., None]
            a = np.clip(a + 0.6 * sh, 0, 1)
        out.append(down(np.dstack([rgb, a * 255])))
    return out


def composite(base, layer, x, y):
    """Alpha-composite an RGBA uint8 layer onto an RGB float base at (x, y)."""
    h, w = layer.shape[:2]
    a = layer[..., 3:4] / 255.0
    base[y:y + h, x:x + w] = base[y:y + h, x:x + w] * (1 - a) + layer[..., :3] * a


# ------------------------------------------------------------------ segmented arcs (gauges)

class Arc:
    """`n` bars on a ring concentric with the screen, between angles span[0]..span[1] (degrees,
    0 = 3 o'clock, negative = upper half). Unlit bars go into the background; each level frame is an
    RGBA overlay with the first k bars lit."""

    def __init__(self, span, n, r_channel, r_bars, gap=0.14):
        self.span, self.n, self.r_ch, self.r_seg, self.gap = span, n, r_channel, r_bars, gap
        pts = []
        for a in np.linspace(span[0] - 2, span[1] + 2, 64):
            for rr in (r_channel[0] - 3, r_channel[1] + 3):
                pts.append((C + rr * np.cos(np.radians(a)), C + rr * np.sin(np.radians(a))))
        xs, ys = zip(*pts)
        self.box = int(min(xs)), int(min(ys)), int(np.ceil(max(xs))), int(np.ceil(max(ys)))
        x0, y0, x1, y1 = self.box
        yy, xx = np.mgrid[0:(y1 - y0) * SS, 0:(x1 - x0) * SS]
        x = (xx + 0.5) / SS + x0 - C
        y = (yy + 0.5) / SS + y0 - C
        r, th = np.hypot(x, y), np.degrees(np.arctan2(y, x))
        a0, a1 = span
        pitch = (a1 - a0) / n
        self.segs = []
        for i in range(n):
            s0 = a0 + i * pitch + pitch * gap
            s1 = a0 + (i + 1) * pitch - pitch * gap
            self.segs.append(((r >= r_bars[0]) & (r <= r_bars[1]) & (th >= s0) & (th <= s1)).astype(float))
        pad = 1.2
        self.channel = ((r >= r_channel[0]) & (r <= r_channel[1]) & (th >= a0 - pad) & (th <= a1 + pad)).astype(float)

    def draw_background(self, base, channel=(10, 18, 14), rim=(70, 78, 74), unlit=(30, 54, 40)):
        x0, y0 = self.box[:2]
        ch = self.channel
        edge = ch - nd.binary_erosion(ch > 0.5, iterations=SS).astype(float)
        for col, m, a in ((channel, ch, 255), (rim, edge, 160), (unlit, np.maximum.reduce(self.segs), 255)):
            layer = np.zeros(ch.shape + (4,))
            layer[..., :3] = col
            layer[..., 3] = m * a
            composite(base, down(layer), x0, y0)

    def lit(self, idx, colors):
        """RGBA overlay with bars `idx` lit. colors = (core, edge, glow). Flat colour inside a bar
        keeps the RLE runs long; only a 1.5 px rim and a short glow vary."""
        m = np.zeros_like(self.segs[0])
        col = np.zeros(self.segs[0].shape + (3,))
        core, edge, glow = colors
        for i in idx:
            m = np.maximum(m, self.segs[i])
            t = nd.binary_erosion(self.segs[i] > 0.5, iterations=int(1.5 * SS)).astype(float)
            for c in range(3):
                col[..., c] += self.segs[i] * (edge[c] + (core[c] - edge[c]) * t)
        g = nd.gaussian_filter(m, 1.0 * SS)
        ga = np.clip(g * 0.6, 0, 1) * (1 - m)
        ga = np.where(ga > 0.08, ga, 0)
        alpha = np.clip(m + ga, 0, 1)
        rgb = np.empty(m.shape + (3,))
        for c in range(3):
            rgb[..., c] = (col[..., c] + ga * glow[c]) / np.maximum(alpha, 1e-6)
        return down(np.dstack([rgb, alpha * 255]))


class Slot:
    """A continuous bar along a ring concentric with the screen, with round ends: a groove drawn into
    the background and, per level, an RGBA overlay filled from `start` ("a0" or "a1") for a fraction.
    span: (a0, a1) degrees, 0 = 3 o'clock, positive = clockwise (lower half). r: (inner, outer) px.
    Use it for gauges drawn as one bar; Arc is for gauges of separate bars."""

    def __init__(self, span, r, start="a0"):
        self.span, self.r, self.start = span, r, start
        rm, hw = (r[0] + r[1]) / 2, (r[1] - r[0]) / 2
        pts = []
        for a in np.linspace(span[0], span[1], 64):
            for rr in (r[0] - hw - 2, r[1] + hw + 2):
                pts.append((C + rr * np.cos(np.radians(a)), C + rr * np.sin(np.radians(a))))
        xs, ys = zip(*pts)
        self.box = int(min(xs)) - 2, int(min(ys)) - 2, int(np.ceil(max(xs))) + 2, int(np.ceil(max(ys))) + 2
        x0, y0, x1, y1 = self.box
        yy, xx = np.mgrid[0:(y1 - y0) * SS, 0:(x1 - x0) * SS]
        self.x = (xx + 0.5) / SS + x0 - C
        self.y = (yy + 0.5) / SS + y0 - C
        self.rad = np.hypot(self.x, self.y)
        self.th = np.degrees(np.arctan2(self.y, self.x))
        self.rm, self.hw = rm, hw

    def _capsule(self, b0, b1, hw):
        """Pixels within hw of the arc's centre line between angles b0..b1 (round ends)."""
        lo, hi = min(b0, b1), max(b0, b1)
        on = (self.th >= lo) & (self.th <= hi) & (np.abs(self.rad - self.rm) <= hw)
        for b in (b0, b1):
            cx, cy = self.rm * np.cos(np.radians(b)), self.rm * np.sin(np.radians(b))
            on |= np.hypot(self.x - cx, self.y - cy) <= hw
        return on.astype(float)

    def background(self, base, fill, edge, edge_w=1.5):
        """The empty groove: `edge` at the rim, `fill` inside."""
        a0, a1 = self.span
        outer = self._capsule(a0, a1, self.hw)
        inner = self._capsule(a0, a1, max(self.hw - edge_w, 0.5))
        lay = np.zeros(outer.shape + (4,))
        lay[..., :3] = inner[..., None] * np.array(fill, float) + (1 - inner[..., None]) * np.array(edge, float)
        lay[..., 3] = outer * 255
        composite(base, down(lay), *self.box[:2])

    def lit(self, frac, color, inset=0.0):
        """RGBA overlay: the bar filled for `frac` (0..1) of its length, flat `color`."""
        a0, a1 = self.span
        if frac <= 0:
            m = np.zeros_like(self.rad)
        else:
            if self.start == "a0":
                b0, b1 = a0, a0 + (a1 - a0) * frac
            else:
                b0, b1 = a1 - (a1 - a0) * frac, a1
            m = self._capsule(b0, b1, self.hw - inset)
        return down(np.dstack([np.zeros(m.shape + (3,)) + color, m * 255]))


# ------------------------------------------------------------------ inclined numbers (Fogg firmware)

# Number elements that the Fogg firmware's dial-ext mod can draw along a line: steps, pulse,
# calories, battery %. Give them ctx / cty = the step from one digit to the next (signed px).
SLANT_TYPES = ("BLK_STEPS", "BLK_PULS", "BLK_CALOR", "BLK_BATTP")
ZONE_LINE, ZONE_CAP_TOP = 51, 12   # the system font: line height, capitals' top below the box's top [E]
ZONE_TYPES = ("BLK_ZONEH", "BLK_ZONEM", "BLK_ZONEAP", "BLK_ZONED", "BLK_ZONEN", "BLK_ZONEARMH", "BLK_ZONEARMM")
ALN_CENTRE = 2 | 16       # anchor = centre of the middle glyph (FW_HCENTER | FW_VCENTER)


def slant_step(pitch, angle):
    """(ctx, cty): one digit to the next along `angle` degrees (0 = right, positive = clockwise)."""
    a = np.radians(angle)
    return int(round(pitch * np.cos(a))), int(round(pitch * np.sin(a)))


def slant_frames(frames, angle):
    """The same RGBA frames, each glyph turned by `angle` degrees (clockwise, as slant_step) about its
    centre, on a square canvas big enough for any of them. Draw the glyphs upright first."""
    h, w = frames[0].shape[:2]
    side = int(np.ceil(np.hypot(w, h))) + 2
    out = []
    for f in frames:
        im = Image.fromarray(np.clip(f, 0, 255).astype(np.uint8), "RGBA")
        canvas = Image.new("RGBA", (side, side), (0, 0, 0, 0))
        canvas.paste(im, ((side - w) // 2, (side - h) // 2))
        # premultiply so the turned edges do not pick up the transparent pixels' colour
        a = np.asarray(canvas, float)
        pm = np.dstack([a[..., :3] * a[..., 3:] / 255, a[..., 3:]])
        rot = [Image.fromarray(pm[..., c].astype(np.float32), "F").rotate(-angle, resample=Image.BICUBIC)
               for c in range(4)]
        r = np.dstack([np.asarray(x, float) for x in rot])
        al = np.clip(r[..., 3], 0, 255)
        rgb = r[..., :3] * 255 / np.maximum(al, 1e-6)[..., None]
        out.append(np.dstack([np.clip(rgb, 0, 255), al]))
    return out

