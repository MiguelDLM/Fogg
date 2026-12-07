#!/usr/bin/env python3
"""Prepare the signed Fogg firmware index the phone app downloads (no compiling: the patches are the
ones `make.py` / `release.sh` committed).

    python3 firmware/patches/publish.py OUT_DIR [--key signing_key.pem] [--previous index.json|URL]

OUT_DIR gets:
    index.json        the committed index.json plus "format" and "serial", exactly the bytes signed
    index.json.sig    ECDSA P-256 / SHA-256 signature of index.json, DER (only with --key)
    <target>/<variant>-<fogg_version>.fpatch

The key is the app store's (firmware/apps/sdk/store_public.pem); the phone checks it the same way
(ble/FoggPatches.java). Checks, so that a published index never goes backwards:
    - every patch hashes to the sha256 the index lists;
    - against --previous: a patch whose Fogg version went down, or whose bytes changed without a new
      version;
    - serial is the previous one + 1: the phone refuses an index older than one it has seen.
"""
import hashlib
import json
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
FORMAT = 1


def fail(msg):
    sys.exit(f"publish: {msg}")


def vkey(v):
    return tuple(int(p) for p in v.split("."))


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

    index = json.loads((HERE / "index.json").read_text())
    patches = []
    for p in index["patches"]:
        if "fogg_version" not in p:
            fail(f"{p['id']}: no fogg_version (rebuild with make.py)")
        data = (HERE / p["file"]).read_bytes()
        if hashlib.sha256(data).hexdigest() != p["sha256"]:
            fail(f"{p['file']}: SHA-256 differs from index.json")
        e = dict(p)
        target, _, variant = p["id"].partition("/")
        e["file"] = f"{target}/{variant}-{p['fogg_version']}.fpatch"
        (out / target).mkdir(parents=True, exist_ok=True)
        (out / e["file"]).write_bytes(data)
        patches.append(e)

    serial = 1
    if prev:
        if prev.get("format") != FORMAT:
            fail(f"previous index has format {prev.get('format')}")
        old = {e["id"]: e for e in prev["patches"]}
        for e in patches:
            o = old.get(e["id"])
            if not o:
                continue
            if vkey(e["fogg_version"]) < vkey(o["fogg_version"]):
                fail(f"{e['id']}: Fogg {e['fogg_version']} < published {o['fogg_version']}")
            if e["fogg_version"] == o["fogg_version"] and e["sha256"] != o["sha256"]:
                fail(f"{e['id']}: changed without a new version (use release.sh)")
        serial = prev["serial"] + 1

    signed = {"format": FORMAT, "serial": serial, "fogg_version": index.get("fogg_version"), "patches": patches}
    blob = json.dumps(signed, indent=1, ensure_ascii=False).encode()
    (out / "index.json").write_bytes(blob)
    if key:
        subprocess.run(["openssl", "dgst", "-sha256", "-sign", key, "-out", str(out / "index.json.sig"),
                        str(out / "index.json")], check=True)
    for e in patches:
        print(f"{e['file']}: Fogg {e['fogg_version']}, {e['size']} B")
    print(f"index.json: serial {serial}, {len(patches)} patches{'' if key else ' (NOT signed)'}")


if __name__ == "__main__":
    main()
