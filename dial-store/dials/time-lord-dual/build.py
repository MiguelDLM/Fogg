#!/usr/bin/env python3
"""Time Lord Dual: Time Lord (../time-lord/build.py) with two zones. The digital time is the watch's;
the hour and minute hands show the first city of the watch's world clock (Fogg firmware 1.3.0, dial-ext
mod: BLK_ZONEARMH / BLK_ZONEARMM; without a city they show the watch's own time). Run: python3 build.py
"""
import importlib.util
import os

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("time_lord", os.path.join(HERE, "..", "time-lord", "build.py"))
time_lord = importlib.util.module_from_spec(spec)
spec.loader.exec_module(time_lord)

if __name__ == "__main__":
    time_lord.main(here=HERE, dual=True)
