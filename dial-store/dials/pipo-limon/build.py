#!/usr/bin/env python3
"""Pipo: test dial of tools/eyes.py (animated eyes). Run: python3 build.py -> build/dial.bin

src/background.png is the picture with EMPTY eyes (white, no pupils; made by src/make_art.py for this
test, by an image model for a real dial). tools/eyes.py finds the eyes and draws the pupils looking
around and blinking as one BLK_ANIM cut to the eyes. Time, date, battery, pulse and steps are drawn
here with the store's fonts, white with the picture's black outline.
"""
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tools"))
from dialkit import FONTS, Dial, cap_frames  # noqa: E402
from eyes import Eyes  # noqa: E402

BLACK = os.path.join(FONTS, "Barlow-Black.ttf")
WHITE, INK = (255, 255, 255), (22, 18, 16)
DIGITS = [str(i) for i in range(10)]


def main(here=HERE):
    dial = Dial(here)
    eyes = Eyes(os.path.join(here, "src", "background.png"))
    eyes.report()
    base = eyes.background()
    frames, ex, ey = eyes.frames()

    dial.add("BLK_BGIMG", base, 0, 0, "bg", alnx=0)
    dial.add("BLK_ANIM", frames, ex, ey, "eyes", ctx=eyes.ctx)

    # time in the sky above the leaf: HH, a colon frame, MM
    cap, w, h = 54, 40, 68
    tf = cap_frames(DIGITS, BLACK, cap, w, h, WHITE, outline=INK, outline_w=3.5)
    ty = 32
    dial.add("BLK_HOUR", tf, 233 - 12 - 2 * w, ty, "hour")
    dial.add("BLK_MIN", tf, 233 + 12, ty, "min")
    colon = cap_frames([":"], BLACK, cap, 24, h, WHITE, outline=INK, outline_w=3.5)[0]
    dial.add("BLK_ANIM", [colon, np.zeros_like(colon)], 233 - 12, ty, "colon", ctx=25)

    # date on the hill: DAY MON
    cd, hd = 20, 30
    months = ["ENE", "FEB", "MAR", "ABR", "MAY", "JUN", "JUL", "AGO", "SEP", "OCT", "NOV", "DIC"]
    dial.add("BLK_DAY", cap_frames(DIGITS, BLACK, cd, 15, hd, WHITE, outline=INK, outline_w=2.5),
             192, 398, "day")
    dial.add("BLK_MONTH", cap_frames(months, BLACK, cd, 58, hd, WHITE, outline=INK, outline_w=2.5),
             226, 398, "month")

    # battery % on the left, pulse on the right, in the sky beside the head
    cs, hs = 22, 32
    small = cap_frames(DIGITS + ["%"], BLACK, cs, 18, hs, WHITE, outline=INK, outline_w=2.5)
    dial.add("BLK_BATTP", small, 70, 152, "batt", alnx=10)
    dial.add("BLK_PULS", small[:10], 396, 152, "pulse", alnx=10)
    # steps under the date
    dial.add("BLK_STEPS", small[:10], 233, 428, "steps", alnx=10)
    return dial.finish()


if __name__ == "__main__":
    main()
