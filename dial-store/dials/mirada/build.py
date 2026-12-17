#!/usr/bin/env python3
"""Mirada: an anime stare whose eyes move, animated with tools/eyes.py. Run: python3 src/prepare.py (once, empties the eyes) then python3 build.py -> build/dial.bin

src/original.jpg is the drawing; src/vector.svg its VectorCraft trace (6 flat colours), rendered at
932 px as src/traced.png; src/prepare.py removes its irises -> src/background.png;
src/eyes.json sets the irises (grey, outlined, tucked under the lids), the stare towards the nose,
the glances and the squint-blink. Time on the forehead, date and data under the mouth, in the
drawing's dark ink.
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tools"))
from dialkit import FONTS, Dial, cap_frames  # noqa: E402
from eyes import Eyes  # noqa: E402

BLACK = os.path.join(FONTS, "Barlow-Black.ttf")
INK, SHADE = (30, 22, 20), (150, 104, 80)
DIGITS = [str(i) for i in range(10)]


def main(here=HERE):
    dial = Dial(here)
    eyes = Eyes(os.path.join(here, "src", "background.png"))
    eyes.report()
    frames, ex, ey = eyes.frames()
    dial.add("BLK_BGIMG", eyes.background(), 0, 0, "bg", alnx=0)
    dial.add("BLK_ANIM", frames, ex, ey, "eyes", ctx=eyes.ctx)

    # time on the forehead, above the brow strokes
    cap, w, h = 50, 36, 62
    tf = cap_frames(DIGITS, BLACK, cap, w, h, INK)
    ty = 40
    dial.add("BLK_HOUR", tf, 233 - 10 - 2 * w, ty, "hour")
    dial.add("BLK_MIN", tf, 233 + 10, ty, "min")
    colon = cap_frames([":"], BLACK, cap, 20, h, INK)[0]
    dial.add("BLK_ANIM", [colon, colon * [1, 1, 1, 0]], 233 - 10, ty, "colon", ctx=25)

    # under the mouth: date, then pulse - steps - battery
    cd, hd = 18, 26
    days = ["DOM", "LUN", "MAR", "MIE", "JUE", "VIE", "SAB"]
    dial.add("BLK_WEEKD", cap_frames(days, BLACK, cd, 46, hd, SHADE), 196, 392, "weekday", alnx=10)
    dial.add("BLK_DAY", cap_frames(DIGITS, BLACK, cd, 13, hd, INK), 247, 392, "day", alnx=10)
    cs, hs = 17, 24
    small = cap_frames(DIGITS + ["%"], BLACK, cs, 13, hs, INK)
    dial.add("BLK_PULS", small[:10], 168, 420, "pulse", alnx=10)
    dial.add("BLK_STEPS", small[:10], 233, 420, "steps", alnx=10)
    dial.add("BLK_BATTP", small, 298, 420, "batt", alnx=10)
    return dial.finish()


if __name__ == "__main__":
    main()
