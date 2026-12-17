#!/usr/bin/env python3
"""eyes: animated eyes from a picture whose eyes are drawn empty (white, no pupils).

    python3 dial-store/tools/eyes.py PICTURE.png [-o OUT_DIR]     # check: eyes found + animated GIF

In a dial's build.py:

    from eyes import Eyes
    e = Eyes(os.path.join(HERE, "src", "background.png"))   # the picture, square, scaled to 466
    base = e.background()                                     # the picture, pupils of frame 0 drawn in
    frames, x, y = e.frames()                                 # BLK_ANIM frames (RGB, cut to the eyes)
    dial.add("BLK_BGIMG", base, 0, 0, "bg", alnx=0)
    dial.add("BLK_ANIM", frames, x, y, "eyes", ctx=e.ctx)

How the eyes are found: an eye is a white area (light, almost grey-free) closed all around by a dark
outline. White areas without an outline (clouds, teeth on a light mouth, highlights) are left out.
Each eye's pupil moves inside its own white, clipped to it (a large iris tucks under the lids, as in
narrow eyes); both look the same way, each as far as its own white lets it. A blink lowers an
eyelid of the skin colour (measured just outside the outline) with a dark line on its edge; the lid
follows the white's own top and bottom, so a slanted eye closes along its slant.

Options (all optional) go in src/eyes.json next to the picture, or as keyword arguments:

    pupil      pupil radius, fraction of the smaller eye's half-height     (0.42)
    pupil_px   pupil (or iris) radius in px at 466; overrides `pupil`         (null)
    pupil_color  the pupil and the outlines                               ([20, 20, 20])
    iris_color a coloured iris with an outline and a pupil inside; null = a plain dark pupil (null)
    pupil_ratio  pupil radius / iris radius, with iris_color              (0.5)
    highlight  white glint in the pupil, true / false                      (true)
    highlight_at  glint centre, in pupil radii from its centre              ([0.35, -0.38])
    lid_color  the eyelid colour; null = measured                          (null)
    line       eyelid edge line width, px at 466                           (2.4)
    closed_line  a lashes' line across the closed eye                    (true)
    travel     how far the pupil goes, fraction of the room it has          (0.9)
    rest       the pupils' offset from the white's centre, px at 466: [dx, dy] for both eyes, or
               one [dx, dy] per eye, left to right (eyes that converge, a fixed stare)  ([0, 0])
    frame_ms   time per frame, ms, a multiple of 20                         (160)
    sequence   the poses, one per frame, at most 24: "C" centre, "L" left, "R" right, "U" up,
               "D" down, "UL" "UR" "DL" "DR", "l" "r" "u" "d" half way, "B1" "B2" "B3" eyelid
               a third / two thirds / closed
    eyes       [[x, y], ...] a point inside each eye, in picture pixels, when the search does not
               find them (it then takes the white area around each point)
"""
import json
import os
import sys

import numpy as np
from PIL import Image
from scipy import ndimage as nd

S = 466
MAX_FRAMES = 24
SEQUENCE = ["C", "C", "C", "C", "l", "L", "L", "L", "l", "C", "C", "r", "R", "R", "R", "r",
            "C", "U", "U", "C", "B2", "B3", "B2", "C"]
POSES = {"C": (0, 0), "L": (-1, 0), "R": (1, 0), "U": (0, -1), "D": (0, 1),
         "UL": (-.7, -.7), "UR": (.7, -.7), "DL": (-.7, .7), "DR": (.7, .7),
         "l": (-.5, 0), "r": (.5, 0), "u": (0, -.5), "d": (0, .5)}
LIDS = {"B1": 0.35, "B2": 0.7, "B3": 1.08}
DEFAULTS = dict(pupil=0.42, pupil_px=None, pupil_color=[20, 20, 20], iris_color=None, pupil_ratio=0.5,
                highlight=True, highlight_at=[0.35, -0.38], lid_color=None, line=2.4, closed_line=True,
                travel=0.9, rest=[0, 0], frame_ms=160, sequence=SEQUENCE, eyes=None)


class Eye:
    """One eye's white: its mask, bounding box, centroid, and per column the top and bottom of the
    white (the lid follows them, so a slanted or narrow eye closes along its own shape)."""

    def __init__(self, mask):
        self.mask = mask
        ys, xs = np.nonzero(mask)
        self.cx, self.cy = xs.mean(), ys.mean()
        self.y0, self.y1, self.x0, self.x1 = ys.min(), ys.max(), xs.min(), xs.max()
        self.rx, self.ry = (self.x1 - self.x0 + 1) / 2, (self.y1 - self.y0 + 1) / 2
        w = mask.shape[1]
        cols = mask.any(axis=0)
        self.top = np.zeros(w)
        self.bot = np.zeros(w)
        self.top[cols] = mask[:, cols].argmax(axis=0)
        self.bot[cols] = mask.shape[0] - 1 - mask[::-1, cols].argmax(axis=0)
        # smooth the lid's path: a nick or a shade in the white must not show as a kink
        n = max(3, int(round(w * 0.012)) | 1)
        for a in (self.top, self.bot):
            a[cols] = nd.uniform_filter1d(nd.median_filter(a[cols], n, mode="nearest"), n, mode="nearest")
        self.depth = nd.distance_transform_edt(mask)

    def reach(self, d, r):
        """Where the pupil's centre goes for direction d = (dx, dy): from the centroid towards the
        farthest point of the white that is at least min(r, 60 % of the eye's depth) from its edge."""
        if d == (0, 0):
            return self.cx, self.cy
        need = min(r * 1.05, 0.6 * self.depth.max())
        ys, xs = np.nonzero(self.depth >= need)
        n = np.hypot(*d)
        k = ((xs - self.cx) * d[0] + (ys - self.cy) * d[1]) / n
        i = k.argmax()
        f = min(n, 1.0)
        return self.cx + f * (xs[i] - self.cx), self.cy + f * (ys[i] - self.cy)


class Eyes:
    def __init__(self, path, **opts):
        cfg = dict(DEFAULTS)
        side = os.path.join(os.path.dirname(os.path.abspath(path)), "eyes.json")
        if os.path.exists(side):
            cfg.update(json.load(open(side)))
        cfg.update(opts)
        self.cfg = cfg
        im = Image.open(path).convert("RGB")
        if im.width != im.height:
            raise SystemExit(f"{path}: {im.width} x {im.height}, the picture must be square")
        self.img = np.asarray(im, float)
        self.k = S / im.width                       # picture px -> screen px
        if len(cfg["sequence"]) > MAX_FRAMES:
            raise SystemExit(f"eyes: {len(cfg['sequence'])} poses, at most {MAX_FRAMES}")
        if cfg["frame_ms"] % 20 or not 20 <= cfg["frame_ms"] <= 5100:
            raise SystemExit("eyes: frame_ms is a multiple of 20 between 20 and 5100")
        self.ctx = cfg["frame_ms"] // 20
        self.eyes = self._find()
        self.lid = np.array(cfg["lid_color"] or self._skin(), float)

    # ---------------------------------------------------------------- finding them

    def _find(self):
        p = self.img
        light = p.min(axis=2) > 200
        grey = p.max(axis=2) - p.min(axis=2) < 40
        white = nd.binary_opening(light & grey, iterations=1)
        dark = p.max(axis=2) < 90
        lab, n = nd.label(white)
        h = p.shape[0]
        if self.cfg["eyes"]:
            ids = [lab[int(y), int(x)] for x, y in self.cfg["eyes"]]
            if 0 in ids:
                raise SystemExit("eyes: a point in eyes.json is not inside a white area")
            return [Eye(lab == i) for i in ids]
        ring_w = max(2, int(round(3 / self.k)))
        found = []
        for i, sl in enumerate(nd.find_objects(lab), 1):
            m = lab[sl] == i
            area = m.sum()
            if area < (h * 0.012) ** 2 or area > (h * 0.25) ** 2:
                continue
            # the ring just outside the white must be mostly outline
            pad = ring_w + 1
            y0, x0 = max(sl[0].start - pad, 0), max(sl[1].start - pad, 0)
            y1, x1 = min(sl[0].stop + pad, h), min(sl[1].stop + pad, p.shape[1])
            mm = lab[y0:y1, x0:x1] == i
            ring = nd.binary_dilation(mm, iterations=ring_w) & ~mm
            if dark[y0:y1, x0:x1][ring].mean() < 0.75:
                continue
            found.append(Eye(lab == i))
        if not found:
            raise SystemExit("eyes: no white area closed by an outline; give points in eyes.json")
        found.sort(key=lambda e: e.cx)
        return found

    def _skin(self):
        """The most common colour just outside the eyes' outlines (neither white nor outline)."""
        p = self.img
        allm = np.zeros(p.shape[:2], bool)
        for e in self.eyes:
            allm |= e.mask
        r = max(3, int(round(6 / self.k)))
        near = nd.binary_dilation(allm, iterations=4 * r) & ~nd.binary_dilation(allm, iterations=2 * r)
        px = p[near]
        px = px[(px.max(axis=1) > 90) & ~((px.min(axis=1) > 200) & (np.ptp(px, axis=1) < 40))]
        if not len(px):
            raise SystemExit("eyes: no skin around the eyes; set lid_color in eyes.json")
        q = (px // 8).astype(int)
        keys, counts = np.unique(q[:, 0] * 1024 + q[:, 1] * 32 + q[:, 2], return_counts=True)
        best = keys[counts.argmax()]
        sel = q[:, 0] * 1024 + q[:, 1] * 32 + q[:, 2] == best
        return px[sel].mean(axis=0)

    # ---------------------------------------------------------------- drawing them

    def draw(self, pose):
        """The picture with the eyes in one pose (picture resolution, float RGB)."""
        c = self.cfg
        out = self.img.copy()
        if pose not in LIDS and pose not in POSES:
            raise SystemExit(f"eyes: unknown pose {pose!r}")
        lid = LIDS.get(pose, 0.0)
        dx, dy = POSES.get(pose, (0, 0))
        dx, dy = dx * c["travel"], dy * c["travel"]
        if c["pupil_px"]:
            r = c["pupil_px"] / self.k
        else:
            r = c["pupil"] * min(e.ry for e in self.eyes)
        line = c["line"] / self.k
        ink = np.array(c["pupil_color"], float)
        yy, xx = np.mgrid[0:out.shape[0], 0:out.shape[1]].astype(float)

        def disc(img, cx, cy, rad, color, m):
            a = np.clip(rad - np.hypot(xx - cx, yy - cy) + 0.5, 0, 1) * m
            return img * (1 - a[..., None]) + np.array(color, float) * a[..., None]

        rest = c["rest"] if isinstance(c["rest"][0], (list, tuple)) else [c["rest"]] * len(self.eyes)
        for e, (ox, oy) in zip(self.eyes, rest):
            m = nd.binary_erosion(e.mask, iterations=1)
            px, py = e.reach((dx, dy), r) if (dx, dy) != (0, 0) else (e.cx, e.cy)
            px, py = px + ox / self.k, py + oy / self.k
            if c["iris_color"]:
                # outline, iris, pupil, glint
                out = disc(out, px, py, r, ink, m)
                out = disc(out, px, py, r - line, c["iris_color"], m)
                out = disc(out, px, py, r * c["pupil_ratio"], ink, m)
                pr = r * c["pupil_ratio"]
            else:
                out = disc(out, px, py, r, ink, m)
                pr = r
            if c["highlight"]:
                gx, gy = c["highlight_at"]
                out = disc(out, px + gx * pr, py + gy * pr, max(pr * 0.4, 1.0), (255, 255, 255), m)
            if lid > 0:
                # the lid's edge runs between the white's top and bottom in every column
                top, bot = e.top[None, :], e.bot[None, :]
                edge = top + lid * (bot - top + 1)
                cover = np.clip(edge - yy + 0.5, 0, 1) * e.mask
                out = out * (1 - cover[..., None]) + self.lid * cover[..., None]
                if lid >= 1:
                    if not c["closed_line"]:
                        continue
                    edge = top + 0.62 * (bot - top + 1)    # closed: the lashes' line
                band = np.clip(line / 2 - np.abs(yy - edge) + 0.5, 0, 1) * e.mask
                out = out * (1 - band[..., None]) + ink * band[..., None]
        return out

    def _screen(self, pic):
        im = Image.fromarray(np.clip(pic, 0, 255).astype(np.uint8))
        return np.asarray(im.resize((S, S), Image.LANCZOS), float)

    def box(self):
        """The screen rectangle the animation covers: both eyes and a margin."""
        m = 3
        x0 = int(np.floor(min(e.x0 for e in self.eyes) * self.k)) - m
        y0 = int(np.floor(min(e.y0 for e in self.eyes) * self.k)) - m
        x1 = int(np.ceil((max(e.x1 for e in self.eyes) + 1) * self.k)) + m
        y1 = int(np.ceil((max(e.y1 for e in self.eyes) + 1) * self.k)) + m
        return max(x0, 0), max(y0, 0), min(x1, S), min(y1, S)

    def background(self):
        """The picture at 466 with frame 0's eyes drawn in, so the preview shows frame 0."""
        return self._screen(self.draw(self.cfg["sequence"][0]))

    def frames(self):
        """(frames, x, y): one RGB frame per pose, cut to box()."""
        x0, y0, x1, y1 = self.box()
        cache = {}
        out = []
        for pose in self.cfg["sequence"]:
            if pose not in cache:
                cache[pose] = self._screen(self.draw(pose))[y0:y1, x0:x1]
            out.append(cache[pose])
        return out, x0, y0

    def report(self):
        for i, e in enumerate(self.eyes):
            print(f"  eye {i}: centre ({e.cx * self.k:.0f}, {e.cy * self.k:.0f}) "
                  f"size {2 * e.rx * self.k:.0f} x {2 * e.ry * self.k:.0f} px at 466")
        x0, y0, x1, y1 = self.box()
        print(f"  lid colour {tuple(int(v) for v in self.lid)}, animation box ({x0}, {y0})-({x1}, {y1}), "
              f"{len(self.cfg['sequence'])} frames x {self.cfg['frame_ms']} ms")


def main():
    a = sys.argv[1:]
    if not a or a[0].startswith("-"):
        sys.exit(__doc__)
    out = a[a.index("-o") + 1] if "-o" in a else os.path.dirname(os.path.abspath(a[0]))
    os.makedirs(out, exist_ok=True)
    e = Eyes(a[0])
    e.report()
    frames, x, y = e.frames()
    base = e.background()
    marked = base.copy()
    x1, y1 = x + frames[0].shape[1], y + frames[0].shape[0]
    marked[y:y1, [x, x1 - 1]] = [255, 0, 255]
    marked[[y, y1 - 1], x:x1] = [255, 0, 255]
    Image.fromarray(marked.astype(np.uint8)).save(os.path.join(out, "eyes_found.png"))
    gif = []
    for f in frames:
        b = base.copy()
        b[y:y1, x:x1] = f
        gif.append(Image.fromarray(b.astype(np.uint8)))
    gif[0].save(os.path.join(out, "eyes.gif"), save_all=True, append_images=gif[1:],
                duration=e.cfg["frame_ms"], loop=0)
    print(f"  {out}/eyes_found.png (magenta box), {out}/eyes.gif")


if __name__ == "__main__":
    main()
