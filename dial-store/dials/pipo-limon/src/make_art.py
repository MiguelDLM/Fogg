#!/usr/bin/env python3
"""Test art for tools/eyes.py: Pipo, an original lemon character, flat colours and a thick black
outline, eyes drawn EMPTY (white, no pupils). Writes background.png (1400 x 1400) next to this file.
It stands in for a picture made by an image model; a real dial puts that picture here instead."""
import os

from PIL import Image, ImageDraw

N, K = 1400, 2                     # output size, supersampling
W = N * K
INK = (22, 18, 16)
SKY, SKY_DOT = (64, 156, 214), (88, 176, 228)
GRASS, GRASS_D = (104, 186, 72), (78, 158, 56)
LEMON, LEMON_SH = (255, 214, 40), (236, 182, 24)
LEAF, LEAF_D = (86, 170, 64), (58, 128, 44)
CHEEK, MOUTH, TONGUE = (255, 150, 96), (130, 30, 40), (240, 96, 110)
OUT = 13 * K                       # outline width (px at 1400 x K)

im = Image.new("RGB", (W, W), SKY)
d = ImageDraw.Draw(im)


def s(*v):
    return [x * K for x in v]


# background: soft polka dots, a hill
for y in range(60, N, 140):
    for x in range(60 + (y // 140 % 2) * 70, N, 140):
        d.ellipse(s(x - 14, y - 14, x + 14, y + 14), fill=SKY_DOT)
d.ellipse(s(-300, 1060, 1700, 2200), fill=GRASS, outline=INK, width=OUT)
for x, y in ((250, 1150), (420, 1215), (980, 1200), (1150, 1140)):
    d.polygon(s(x, y, x + 18, y - 44, x + 36, y), fill=GRASS_D)

# body: a lemon, wider than tall, with a nub at each end
cx, cy, rx, ry = 700, 820, 400, 330
d.ellipse(s(cx - rx - 72, cy - 58, cx - rx + 40, cy + 58), fill=LEMON, outline=INK, width=OUT)
d.ellipse(s(cx + rx - 40, cy - 58, cx + rx + 72, cy + 58), fill=LEMON, outline=INK, width=OUT)
d.ellipse(s(cx - rx, cy - ry, cx + rx, cy + ry), fill=LEMON, outline=INK, width=OUT)
d.chord(s(cx - rx + 40, cy - ry + 120, cx + rx - 40, cy + ry - 14), 20, 160, fill=LEMON_SH)
# texture dots
for x, y in ((470, 620), (520, 690), (900, 640), (960, 720), (440, 980), (990, 960)):
    d.ellipse(s(x - 6, y - 6, x + 6, y + 6), fill=LEMON_SH)

# leaf and stalk on top
d.line(s(700, 500, 712, 440), fill=INK, width=OUT + 6 * K)
d.polygon(s(712, 450, 800, 360, 900, 380, 840, 460, 740, 480), fill=LEAF, outline=INK)
d.line(s(712, 450, 800, 360, 900, 380, 840, 460, 740, 480, 712, 450), fill=INK, width=OUT, joint="curve")
d.line(s(730, 455, 860, 395), fill=LEAF_D, width=5 * K)

# eyes: EMPTY, white with a thick outline, close together
for ex in (590, 810):
    d.ellipse(s(ex - 95, 600, ex + 95, 820), fill=(255, 255, 255), outline=INK, width=OUT)

# cheeks, mouth
for x in (440, 960):
    d.ellipse(s(x - 60, 880, x + 60, 940), fill=CHEEK)
d.chord(s(590, 850, 810, 1030), 0, 180, fill=MOUTH, outline=INK, width=OUT)
d.chord(s(650, 960, 770, 1050), 180, 360, fill=TONGUE)
d.line(s(590, 940, 810, 940), fill=INK, width=OUT)

im = im.resize((N, N), Image.LANCZOS)
im.save(os.path.join(os.path.dirname(os.path.abspath(__file__)), "background.png"))
