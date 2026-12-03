#!/usr/bin/env python3
"""Extracts a species' sprites from its evolution sheet, pixel for pixel, without redrawing anything.

    python3 extract_sheet.py magdymon/sheet.jpg magdymon/

The sheet is pixel art scaled up (about 7.44 sheet pixels per art pixel for Magdymon) and saved as JPEG,
on a flat grey background, split into panels by near-black lines, with yellow headers and white labels.
For each sprite:
  1. the sprite is the connected non-background shape of its panel row (the text is told apart by its
     height and its white);
  2. the pixel grid is fitted to the sprite: the period per axis from its edges, then the phase (both
     axes together) that makes the cells most uniform, which is the measure of a faithful extraction;
  3. each art pixel is the median of the centre of its cell, which drops the JPEG noise at cell edges;
     a cell is opaque if most of its centre belongs to the sprite.
Writes <name>.png at native size (RGBA) and report.json with the fit and the residual of each cell
(how far its pixels were from the colour kept: small means the grid matched).

Sprite order is the sheet's reading order, panel row by panel row, left to right (NAMES).
"""
import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage as nd

NAMES = ["egg", "baby", "baby_chubby", "child", "child_chubby",
         "teen_athletic", "teen_balanced", "teen_chubby",
         "adult_athletic", "adult_balanced", "adult_chubby"]
BG_TOLERANCE = 24      # max channel distance from the background grey
DIVIDER = 30           # a row or column this dark on average is a panel line
MIN_SPRITE_H = 150     # sheet pixels; headers and labels are under 100


def runs(idx):
    out, start, prev = [], None, None
    for v in idx:
        if start is None:
            start = prev = v
        elif v == prev + 1:
            prev = v
        else:
            out.append((start, prev))
            start = prev = v
    if start is not None:
        out.append((start, prev))
    return out


def fit_grid(profile):
    """Period and offset of the strongest periodic edge pattern, 7.25..7.75 px."""
    pos = np.arange(len(profile)) + 0.5
    best = None
    for p in np.arange(7.25, 7.75, 0.002):
        z = (profile * np.exp(2j * np.pi * pos / p)).sum()
        score = abs(z) / profile.sum()
        if best is None or score > best[0]:
            best = (score, p, np.angle(z))
    score, p, phase = best
    return p, (-phase * p / (2 * np.pi)) % p, score


SAMPLES = (0.35, 0.5, 0.65)   # where a cell is sampled, as a fraction of the period (away from its edges)


def cell_samples(r, py, px, oy, ox):
    """Pixels at SAMPLES x SAMPLES inside every cell: (ny, nx, 9, 3), plus the cell grid size."""
    ny, nx = int((r.shape[0] - oy) // py), int((r.shape[1] - ox) // px)
    fy = np.array([f for f in SAMPLES for _ in SAMPLES])
    fx = np.array([f for _ in SAMPLES for f in SAMPLES])
    ys = np.clip(np.round(oy + (np.arange(ny)[:, None, None] + fy) * py).astype(int), 0, r.shape[0] - 1)
    xs = np.clip(np.round(ox + (np.arange(nx)[None, :, None] + fx) * px).astype(int), 0, r.shape[1] - 1)
    ys, xs = np.broadcast_arrays(ys, xs)
    return ys, xs


def residual(r, opaque_frac, py, px, oy, ox):
    ys, xs = cell_samples(r, py, px, oy, ox)
    s = r[ys, xs]                                    # (ny, nx, 9, 3)
    med = np.median(s, 2, keepdims=True)
    res = np.abs(s - med).mean((2, 3))
    opaque = opaque_frac(ys, xs) >= 0.5
    return res, opaque, med[:, :, 0]


def main(sheet_path, out_dir):
    out_dir = Path(out_dir)
    a = np.asarray(Image.open(sheet_path).convert("RGB")).astype(float)
    grey = a.sum(2) / 3
    values, counts = np.unique(a.reshape(-1, 3), axis=0, return_counts=True)
    bg = values[np.argmax(counts)]
    mask = np.abs(a - bg).max(2) > BG_TOLERANCE

    # Panel rows between the horizontal lines; inside each, cut away the vertical lines.
    dark_rows = runs(np.where(grey.mean(1) < DIVIDER)[0])
    bands = [(dark_rows[i][1] + 1, dark_rows[i + 1][0]) for i in range(len(dark_rows) - 1)
             if dark_rows[i + 1][0] - dark_rows[i][1] > MIN_SPRITE_H]
    keep = np.zeros_like(mask)
    for y0, y1 in bands:
        # Horn tips reach the panel line: trim only its anti-aliased edge.
        keep[y0 + 2:y1 - 2] = True
        for x0, x1 in runs(np.where(grey[y0:y1].mean(0) < DIVIDER)[0]):
            keep[y0:y1, max(0, x0 - 6):x1 + 7] = False
    mask &= keep

    sprites = []
    for y0, y1 in bands:
        band = np.zeros_like(mask)
        band[y0:y1] = mask[y0:y1]
        lab, _ = nd.label(nd.binary_dilation(band, iterations=3))
        found = []
        for i, sl in enumerate(nd.find_objects(lab)):
            if sl is None:
                continue
            m = (lab == i + 1) & band
            px = a[m]
            if sl[0].stop - sl[0].start < MIN_SPRITE_H or (px.min(1) > 200).mean() > 0.2:
                continue
            # A label that touches the sprite: cut at the first empty row above the white text.
            rows = np.where(m.any(1))[0]
            white_rows = [y for y in rows if (a[y][m[y]].min(1) > 200).sum() > 10]
            if white_rows:
                gap = [y for y in range(rows.min(), min(white_rows)) if not m[y].any()]
                if gap:
                    m[gap[0]:] = False
            found.append((sl[1].start, m))
        sprites += [m for _, m in sorted(found, key=lambda t: t[0])]
    if len(sprites) != len(NAMES):
        sys.exit(f"found {len(sprites)} sprites, expected {len(NAMES)}")

    report = {}
    for name, m in zip(NAMES, sprites):
        ys, xs = np.where(m)
        y0, y1, x0, x1 = ys.min() - 8, ys.max() + 9, xs.min() - 8, xs.max() + 9
        r, mm = a[y0:y1, x0:x1], m[y0:y1, x0:x1]
        g = r.sum(2)
        px, _, sx = fit_grid(np.abs(np.diff(g, axis=1)).sum(0))
        py, _, sy = fit_grid(np.abs(np.diff(g, axis=0)).sum(1))
        opaque_frac = lambda ys, xs: mm[ys, xs].mean(2)
        best = None
        for oy in np.arange(0, py, 0.25):
            for ox in np.arange(0, px, 0.25):
                res, opaque, _ = residual(r, opaque_frac, py, px, oy, ox)
                score = res[opaque].mean()
                if best is None or score < best[0]:
                    best = (score, oy, ox)
        _, oy, ox = best
        res, opaque, med = residual(r, opaque_frac, py, px, oy, ox)
        img = np.zeros(opaque.shape + (4,), np.uint8)
        img[..., :3] = np.clip(np.round(med), 0, 255)
        img[..., 3] = np.where(opaque, 255, 0)
        img[~opaque, :3] = 0
        resid = res[opaque]
        yy, xx = np.where(img[..., 3] > 0)
        img = img[yy.min():yy.max() + 1, xx.min():xx.max() + 1]
        Image.fromarray(img, "RGBA").save(out_dir / f"{name}.png")
        report[name] = {"w": int(img.shape[1]), "h": int(img.shape[0]),
                        "period": [round(px, 3), round(py, 3)], "phase": [round(ox, 2), round(oy, 2)],
                        "grid_score": [round(sx, 2), round(sy, 2)],
                        "cell_residual_mean": round(float(np.mean(resid)), 1),
                        "cell_residual_p95": round(float(np.percentile(resid, 95)), 1)}
        print(name, report[name])
    (out_dir / "report.json").write_text(json.dumps(report, indent=1) + "\n")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2])
