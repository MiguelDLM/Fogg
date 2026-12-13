#!/usr/bin/env python3
"""Draw a dial with the real Thunder firmware in jlufw-emu (examples/dial_render.rs).

    python3 dial-store/tools/render.py DIAL_DIR [-o out.png] [--preview] [key=value ...]

DIAL_DIR is a dial of dial-store/dials/ (its build/dial.bin is drawn; run its build.py first) or a
.bin file. Keys set the watch state: time=YYYY-MM-DDTHH:MM:SS steps=N hr=N batt=N h12=0|1 conn=0|1
ticks=MS (run the firmware MS ms first, to see other animation frames), tz=Q (the watch's UTC
offset in quarter-hours, default 4), zone=Q:Name (the first world-clock city, default 36:Tokyo),
mods=a,b (build these
firmware/mods into the firmware first). A dial with inclined numbers (ctx / cty on a number element)
or a second time zone gets mods=dial-ext automatically, so it is drawn as on a Fogg firmware.

--preview also writes DIAL_DIR/preview.png (280 x 280, cut to the round screen) from the render
and rebuilds the dial so the .bin carries it. Default state for a preview: 10:08:36, 6 420 steps,
72 bpm, 76 % battery, connected.

Needs, all local (none of them is in the repository): the stock Thunder V006 .ufw in firmware/,
the pi32v2 toolchain in firmware/sdk-build/toolchain/, the G6 UI pack and the font in
docs/ui_packages/downloads/. The renderer binary is built with cargo on first use.
"""
import glob
import json
import os
import subprocess
import sys

from PIL import Image, ImageDraw

TOOLS = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(TOOLS))
CUSTOMIZER = os.path.join(REPO, "firmware", "customizer")
EXE = os.path.join(CUSTOMIZER, "target", "release", "examples", "dial_render")
PREVIEW_STATE = ["time=2026-12-12T10:08:36", "steps=6420", "hr=72", "batt=76", "h12=1", "conn=1"]


def need(paths, what):
    if not paths:
        sys.exit(f"render: {what} not found")
    return sorted(paths)[0]


def main():
    args = sys.argv[1:]
    if not args or args[0].startswith("-"):
        sys.exit(__doc__)
    target, out, preview, state = args[0], None, False, []
    i = 1
    while i < len(args):
        if args[i] == "-o":
            out = args[i + 1]
            i += 2
            continue
        if args[i] == "--preview":
            preview = True
        else:
            state.append(args[i])
        i += 1
    dial_dir = target if os.path.isdir(target) else None
    dial_bin = os.path.join(target, "build", "dial.bin") if dial_dir else target
    if not os.path.exists(dial_bin):
        sys.exit(f"render: {dial_bin} missing (run the dial's build.py)")
    if out is None:
        out = os.path.join(dial_dir, "build", "render.png") if dial_dir else "render.png"
    if preview and not state:
        state = PREVIEW_STATE

    ufw = need(glob.glob(os.path.join(REPO, "firmware", "*Kronos_Thunder_V006*ota_release*.ufw")),
               "the stock Thunder V006 .ufw in firmware/")
    tc = need(glob.glob(os.path.join(REPO, "firmware", "sdk-build", "toolchain", "*", "pi32v2", "bin")),
              "the pi32v2 toolchain (firmware/sdk-build/setup-toolchain.sh)")
    packs = os.path.join(REPO, "docs", "ui_packages", "downloads")
    if not os.path.exists(EXE):
        subprocess.run(["cargo", "build", "--release", "-p", "jlufw-emu", "--example", "dial_render"],
                       cwd=CUSTOMIZER, check=True)
    # A dial with inclined numbers or a second time zone is drawn as on a Fogg firmware: with the
    # dial-ext mod.
    desc = os.path.join(os.path.dirname(dial_bin), "dial_desc.json")
    if os.path.exists(desc) and not any(k.startswith("mods=") for k in state):
        slant = {"BLK_STEPS", "BLK_PULS", "BLK_CALOR", "BLK_BATTP"}
        blocks = json.load(open(desc))["blocks"]
        if any(b["type"] in slant and (b["ctx"] or b["cty"]) or b["type"].startswith("BLK_ZONE") for b in blocks):
            state = state + ["mods=dial-ext"]
    subprocess.run([EXE, tc, ufw, packs, dial_bin, out] + state, check=True)
    print(f"render: {out}")

    if preview:
        if not dial_dir:
            sys.exit("render: --preview needs a dial directory")
        img = Image.open(out).convert("RGB")
        mask = Image.new("L", img.size, 0)
        ImageDraw.Draw(mask).ellipse((0, 0, img.size[0] - 1, img.size[1] - 1), fill=255)
        black = Image.new("RGB", img.size)
        black.paste(img, (0, 0), mask)
        black.resize((280, 280), Image.LANCZOS).save(os.path.join(dial_dir, "preview.png"))
        subprocess.run([sys.executable, os.path.join(dial_dir, "build.py")], check=True, stdout=subprocess.DEVNULL)
        print(f"render: {os.path.join(dial_dir, 'preview.png')} written, dial rebuilt")


if __name__ == "__main__":
    main()
