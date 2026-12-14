#!/usr/bin/env python3
"""Build every dial in dial-store/dials/ and the signed index the phone app downloads.

    python3 dial-store/tools/store.py OUT_DIR [--key signing_key.pem] [--previous index.json|URL] [--dials DIR]

--dials takes the dials from another directory (test fixtures); the default is dial-store/dials/.

OUT_DIR gets:
    index.json          the catalog (below), exactly the bytes that were signed
    index.json.sig      ECDSA P-256 / SHA-256 signature of index.json, DER (only with --key)
    <id>-<version>.bin  each dial
    <id>-<version>.png  its 280 x 280 preview
    <id>-<version>.webp the same preview animated, for dials with an animation (BLK_ANIM / ANIMPART)

index.json:
    {"format": 1, "kind": "dials", "serial": N, "dials": [
        {"id": "time-circuits", "name": "Time Circuits", "version": 1, "author": "...",
         "screen": 466, "about": "...", "about_es": "...",
         "file": "time-circuits-1.bin", "size": 852228, "sha256": "...",
         "preview": "time-circuits-1.png", "preview_sha256": "...",
         "preview_anim": "time-circuits-1.webp", "preview_anim_sha256": "..."}, ...]}
    preview_anim / preview_anim_sha256 are present only for animated dials.
    "fogg" is the first Fogg firmware that draws everything in the dial (dial-ext mod): "1.1.0" for
    inclined numbers (ctx / cty on a number element; older firmware shows them in one row), "1.2.0" for
    the second time zone (BLK_ZONE*; older firmware leaves it out), "1.3.0" for the second zone's hands
    (BLK_ZONEARMH / ARMM) or hands over an inclined number. The app lists a dial only for a watch whose
    Fogg firmware is at least that version (none: every watch).
    "family", "variant", "variant_es" (optional, from dial.txt) group variants of one design: the app
    shows them as one tile with a selector of the variant labels ("1 zone" / "2 zones").
    "features" (optional) lists what the dial does beyond the time, read from its elements, for a badge
    in the app: "dual" = a second time zone.

Each dial directory holds dial.txt (id, name, version, author, screen, about, about_es), build.py
(writes build/dial.bin) and preview.png. The build stops on: a dial.txt key missing, an id that is
not [a-z0-9-], two dials with the same id or name, a .bin over the 983 040-byte slot or without a
valid header, a version lower than the published one, a preview that changed without a new version,
and a missing preview. With the same version as published, the published .bin is kept (downloaded and
checked against the previous index): rebuilds are not bit-identical across machines.

The same key signs the app store (firmware/apps/sdk/store.py). "kind" keeps one index from being
served as the other. The phone (ble/DialStore.java) checks the signature, refuses an index older
than the last one it accepted, and checks every file against its sha256.
"""
import hashlib
import io
import json
import math
import re
import struct
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
DIALS = TOOLS.parent / "dials"
FORMAT = 1
SLANT_FOGG = "1.1.0"      # first Fogg firmware that draws inclined numbers (dial-ext mod)
ZONE_FOGG = "1.2.0"       # first Fogg firmware that draws the second time zone (dial-ext mod)
ZONE_TYPES = {"BLK_ZONEH", "BLK_ZONEM", "BLK_ZONEAP", "BLK_ZONED", "BLK_ZONEN"}
# first Fogg firmware with the second zone's hands, and that keeps an inclined number under the
# elements listed after it (hands); 1.1.0 / 1.2.0 drew inclined numbers over everything
NEXT_FOGG = "1.3.0"
ZONE_HAND_TYPES = {"BLK_ZONEARMH", "BLK_ZONEARMM"}
HAND_TYPES = {"BLK_ARMH", "BLK_ARMM", "BLK_ARMS", "BLK_BIGYO"}
SLANT_TYPES = {"BLK_STEPS", "BLK_PULS", "BLK_CALOR", "BLK_BATTP"}
SLOT = 0xF0000
KEYS = ("id", "name", "version", "author", "screen", "about", "about_es")


def fail(msg):
    sys.exit(f"dial store: {msg}")


def manifest(d):
    m = {}
    for ln in (d / "dial.txt").read_text(encoding="utf-8").splitlines():
        k, _, v = ln.split("#", 1)[0].strip().partition(" ")
        if k:
            m[k] = v.strip()
    for k in KEYS:
        if not m.get(k):
            fail(f"{d.name}/dial.txt: `{k}` missing")
    if not re.fullmatch(r"[a-z0-9]+(-[a-z0-9]+)*", m["id"]):
        fail(f"{d.name}: id {m['id']!r} must be lowercase letters, digits and dashes")
    m["version"] = int(m["version"])
    m["screen"] = int(m["screen"])
    return m


def check_bin(name, b):
    """The header the firmware accepts (doc 03 section 3): format <= 2, fewer than 25 elements."""
    if len(b) > SLOT:
        fail(f"{name}: {len(b)} B, over the {SLOT}-byte slot")
    if len(b) < 4 or b[3] > 2 or not 0 < b[2] < 25:
        fail(f"{name}: not a dial (header {b[:4].hex()})")
    pl, n = struct.unpack_from("<H", b, 0)[0], b[2]
    if 4 + n * 20 + pl * 4 > len(b):
        fail(f"{name}: truncated")


def anim_preview(bin_path, preview_png):
    """preview.png (the dial as drawn, every animation on frame 0, which the background matches) with each
    animation's frames pasted over it in turn, scaled to the preview: an animated WebP, or None."""
    sys.path.insert(0, str(TOOLS.parent.parent))
    import comp_decomp
    from PIL import Image
    with tempfile.TemporaryDirectory() as t:
        if not comp_decomp.extract_dial(str(bin_path), t):
            fail(f"{bin_path}: cannot be decompiled for the animated preview")
        blocks = json.loads(Path(t, "dial_desc.json").read_text())["blocks"]
        anims = [b for b in blocks if b["type"] in ("BLK_ANIM", "BLK_ANIMPART") and b["frms"] > 1]
        if not anims:
            return None
        base = Image.open(io.BytesIO(preview_png)).convert("RGB")
        k = base.size[0] / 466
        step = min(max(b["ctx"], 1) for b in anims)                     # 20 ms units
        n = 1
        for b in anims:
            n = n * (b["frms"] * max(b["ctx"], 1) // step) // math.gcd(n, b["frms"] * max(b["ctx"], 1) // step)
        n = min(n, 96)
        strips = [(b, Image.open(Path(t, b["fname"])).convert("RGBA")) for b in anims]
        frames = []
        for i in range(n):
            f = base.copy()
            for b, strip in strips:
                j = (i * step // max(b["ctx"], 1)) % b["frms"]
                w, h = b["width"], b["height"]
                cell = strip.crop((0, j * h, w, (j + 1) * h))
                x0, y0 = round(b["posx"] * k), round(b["posy"] * k)
                x1, y1 = round((b["posx"] + w) * k), round((b["posy"] + h) * k)
                cell = cell.resize((x1 - x0, y1 - y0), Image.LANCZOS)
                f.paste(cell, (x0, y0), cell)
            frames.append(f)
        out = io.BytesIO()
        frames[0].save(out, "WEBP", save_all=True, append_images=frames[1:], duration=step * 20, loop=0,
                       quality=88, method=6)
        return out.getvalue()


def fetch(url):
    with urllib.request.urlopen(url, timeout=60) as r:
        return r.read()


def published(prev_src, o, name_key, sha_key):
    """A file of the published index `o`, checked against its hash; None when it cannot be had."""
    if not prev_src or not prev_src.startswith("https://") or not o.get(name_key):
        return None
    try:
        d = fetch(prev_src.rsplit("/", 1)[0] + "/" + o[name_key])
    except urllib.error.URLError:
        return None
    return d if hashlib.sha256(d).hexdigest() == o[sha_key] else None


def previous(src):
    if not src:
        return None
    try:
        if src.startswith("https://"):
            with urllib.request.urlopen(src, timeout=30) as r:
                return json.loads(r.read())
        return json.loads(Path(src).read_text())
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return None  # first publication
        raise


def main():
    args = sys.argv[1:]
    if not args or args[0].startswith("--"):
        sys.exit(__doc__)
    out = Path(args[0])
    opt = {args[i]: args[i + 1] for i in range(1, len(args) - 1, 2)}
    key, prev_src = opt.get("--key"), opt.get("--previous")
    prev = previous(prev_src)
    dials_dir = Path(opt.get("--dials", DIALS))
    out.mkdir(parents=True, exist_ok=True)

    dials = []
    for d in sorted(p.parent for p in dials_dir.glob("*/dial.txt")):
        m = manifest(d)
        r = subprocess.run([sys.executable, str(d / "build.py")], capture_output=True, text=True)
        if r.returncode:
            fail(f"{d.name}: {r.stdout}{r.stderr}")
        b = (d / "build" / "dial.bin").read_bytes()
        check_bin(d.name, b)
        pv = d / "preview.png"
        if not pv.exists():
            fail(f"{d.name}: preview.png missing (dial-store/tools/render.py {d} --preview)")
        p = pv.read_bytes()
        e = dict(m)
        e["file"] = f"{m['id']}-{m['version']}.bin"
        e["size"] = len(b)
        e["sha256"] = hashlib.sha256(b).hexdigest()
        e["preview"] = f"{m['id']}-{m['version']}.png"
        e["preview_sha256"] = hashlib.sha256(p).hexdigest()
        desc = json.loads((d / "build" / "dial_desc.json").read_text())["blocks"]
        slant = [i for i, b in enumerate(desc) if b["type"] in SLANT_TYPES and (b["ctx"] or b["cty"])]
        if any(b["type"] in ZONE_HAND_TYPES for b in desc) or (
                slant and any(b["type"] in HAND_TYPES for b in desc[min(slant):])):
            e["fogg"] = NEXT_FOGG
        elif any(b["type"] in ZONE_TYPES for b in desc):
            e["fogg"] = ZONE_FOGG
        elif any(b["type"] in SLANT_TYPES and (b["ctx"] or b["cty"]) for b in desc):
            e["fogg"] = SLANT_FOGG
        # what the dial does beyond showing the time, for a badge in the app: "dual" = two time zones
        feats = []
        if any(b["type"] in ZONE_TYPES | ZONE_HAND_TYPES for b in desc):
            feats.append("dual")
        if feats:
            e["features"] = feats
        a = anim_preview(d / "build" / "dial.bin", p)
        if a:
            e["preview_anim"] = f"{m['id']}-{m['version']}.webp"
            e["preview_anim_sha256"] = hashlib.sha256(a).hexdigest()
        dials.append((e, {"file": b, "preview": p, "preview_anim": a}))

    for k in ("id", "name"):
        seen = {}
        for e, _ in dials:
            if e[k] in seen:
                fail(f"{seen[e[k]]} and {e['file']} have the same {k} {e[k]!r}")
            seen[e[k]] = e["file"]

    # Variants of one dial (same design, e.g. one and two time zones) share a "family"; the app shows
    # them as one tile with a selector of their "variant" / "variant_es" labels.
    families = {}
    for e, _ in dials:
        keys = [k for k in ("family", "variant", "variant_es") if e.get(k)]
        if not keys:
            continue
        if len(keys) != 3:
            fail(f"{e['id']}: family, variant and variant_es go together")
        if not re.fullmatch(r"[a-z0-9]+(-[a-z0-9]+)*", e["family"]):
            fail(f"{e['id']}: bad family {e['family']!r}")
        families.setdefault(e["family"], []).append(e)
    for fam, members in families.items():
        if len(members) < 2:
            fail(f"family {fam!r} has only {members[0]['id']}")
        for k in ("variant", "variant_es"):
            if len({e[k] for e in members}) != len(members):
                fail(f"family {fam!r}: two variants named alike ({k})")

    serial = 1
    if prev:
        if prev.get("format") != FORMAT or prev.get("kind") != "dials":
            fail("the previous index is not a format-1 dial index")
        old = {e["id"]: e for e in prev["dials"]}
        for e, data in dials:
            o = old.get(e["id"])
            if not o:
                continue
            if e["version"] < o["version"]:
                fail(f"{e['id']}: version {e['version']} < published {o['version']}")
            if e["version"] != o["version"]:
                continue
            # Same version: the published bytes stay. The .bin is not bit-for-bit reproducible across
            # machines (Pillow / NumPy rounding differs between CPUs), so a rebuild that differs is not
            # by itself a change; a real change needs a new version, and is reported here.
            if e["preview_sha256"] != o["preview_sha256"]:
                fail(f"{e['id']}: preview.png changed without a new version (bump `version` in dial.txt)")
            for k, sk in (("file", "sha256"), ("preview_anim", "preview_anim_sha256")):
                if e.get(sk) == o.get(sk):
                    continue
                kept = published(prev_src, o, k, sk)
                if kept is None and k == "file":
                    fail(f"{e['id']}: rebuilt {e[k]} differs from the published one, which cannot be "
                         f"downloaded to keep; bump `version` in dial.txt")
                if kept is None:
                    continue  # no published animation to keep: publish the new one
                print(f"::warning::{e['id']}: rebuilt {e[k]} differs from the published one; the published "
                      f"bytes are kept (bump `version` in dial.txt to publish a change)")
                data[k] = kept
                e[sk] = o[sk]
                if k == "file":
                    e["size"] = len(kept)
        serial = prev["serial"] + 1

    for e, data in dials:
        for k in ("file", "preview", "preview_anim"):
            if data[k] is not None:
                (out / e[k]).write_bytes(data[k])
    dials = [e for e, _ in dials]

    index = json.dumps({"format": FORMAT, "kind": "dials", "serial": serial, "dials": dials},
                       indent=1, ensure_ascii=False).encode()
    (out / "index.json").write_bytes(index)
    if key:
        subprocess.run(["openssl", "dgst", "-sha256", "-sign", key, "-out", str(out / "index.json.sig"),
                        str(out / "index.json")], check=True)
    for e in dials:
        print(f"{e['file']}: {e['name']} v{e['version']}, {e['size']} B")
    print(f"index.json: serial {serial}, {len(dials)} dials{'' if key else ' (NOT signed)'}")


if __name__ == "__main__":
    main()
