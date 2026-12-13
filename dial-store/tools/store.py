#!/usr/bin/env python3
"""Build every dial in dial-store/dials/ and the signed index the phone app downloads.

    python3 dial-store/tools/store.py OUT_DIR [--key signing_key.pem] [--previous index.json|URL] [--dials DIR]

--dials takes the dials from another directory (test fixtures); the default is dial-store/dials/.

OUT_DIR gets:
    index.json          the catalog (below), exactly the bytes that were signed
    index.json.sig      ECDSA P-256 / SHA-256 signature of index.json, DER (only with --key)
    <id>-<version>.bin  each dial
    <id>-<version>.png  its 280 x 280 preview

index.json:
    {"format": 1, "kind": "dials", "serial": N, "dials": [
        {"id": "time-circuits", "name": "Time Circuits", "version": 1, "author": "...",
         "screen": 466, "about": "...", "about_es": "...",
         "file": "time-circuits-1.bin", "size": 852228, "sha256": "...",
         "preview": "time-circuits-1.png", "preview_sha256": "..."}, ...]}

Each dial directory holds dial.txt (id, name, version, author, screen, about, about_es), build.py
(writes build/dial.bin) and preview.png. The build stops on: a dial.txt key missing, an id that is
not [a-z0-9-], two dials with the same id or name, a .bin over the 983 040-byte slot or without a
valid header, a version lower than the published one, bytes that changed without a new version,
and a missing preview.

The same key signs the app store (firmware/apps/sdk/store.py). "kind" keeps one index from being
served as the other. The phone (ble/DialStore.java) checks the signature, refuses an index older
than the last one it accepted, and checks every file against its sha256.
"""
import hashlib
import json
import re
import struct
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
DIALS = TOOLS.parent / "dials"
FORMAT = 1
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
    key, prev = opt.get("--key"), previous(opt.get("--previous"))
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
        (out / e["file"]).write_bytes(b)
        (out / e["preview"]).write_bytes(p)
        dials.append(e)

    for k in ("id", "name"):
        seen = {}
        for e in dials:
            if e[k] in seen:
                fail(f"{seen[e[k]]} and {e['file']} have the same {k} {e[k]!r}")
            seen[e[k]] = e["file"]

    serial = 1
    if prev:
        if prev.get("format") != FORMAT or prev.get("kind") != "dials":
            fail("the previous index is not a format-1 dial index")
        old = {e["id"]: e for e in prev["dials"]}
        for e in dials:
            o = old.get(e["id"])
            if not o:
                continue
            if e["version"] < o["version"]:
                fail(f"{e['id']}: version {e['version']} < published {o['version']}")
            if e["version"] == o["version"] and (e["sha256"], e["preview_sha256"]) != (o["sha256"], o["preview_sha256"]):
                fail(f"{e['id']}: changed without a new version (bump `version` in dial.txt)")
        serial = prev["serial"] + 1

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
