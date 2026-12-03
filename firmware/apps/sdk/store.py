#!/usr/bin/env python3
"""Build every Fogg app and the signed store index the phone app downloads (firmware/apps/README.md).

    python3 apps/sdk/store.py OUT_DIR [--key signing_key.pem] [--previous index.json|URL]

OUT_DIR gets:
    index.json        the catalog (below), exactly the bytes that were signed
    index.json.sig    ECDSA P-256 / SHA-256 signature of index.json, DER (only with --key)
    <dir>-<version>.fapp

index.json:
    {"format": 1, "serial": N, "apps": [
        {"id": 1, "name": "Notas", "version": 1, "abi": 1, "size": 5376, "ram": 512,
         "about": "...", "about_es": "...", "file": "notas-1.fapp", "sha256": "..."}, ...]}

Checks, so that a published index never goes backwards (the build stops on any of them):
    - two apps with the same id or the same name;
    - against --previous (the index published now): an app whose version went down, or whose bytes
      changed without a new version;
    - serial is the previous one + 1: the phone refuses an index older than one it has seen.

The phone (ble/FoggStore.java) checks the signature with the public key it carries, refuses an index whose
serial is lower than the last it accepted, and checks every .fapp against its sha256 before sending it.
"""
import hashlib
import json
import struct
import subprocess
import sys
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
APPS = HERE.parent
FORMAT = 1


def fail(msg):
    sys.exit(f"store: {msg}")


def about(d):
    """The optional `about` / `about_es` lines of app.txt."""
    out = {}
    for ln in (d / "app.txt").read_text().splitlines():
        k, _, v = ln.split("#", 1)[0].strip().partition(" ")
        if k in ("about", "about_es"):
            out[k] = v.strip()
    return out


def header(pkg):
    magic, abi, version, app_id, ram, img, nrel = struct.unpack_from("<4sHHIIII", pkg)
    if magic != b"FPK1":
        fail("not a .fapp")
    name = pkg[24:48].decode("utf-16-le").rstrip("\0")
    return dict(id=app_id, name=name, version=version, abi=abi, ram=ram, size=len(pkg))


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
    args = [a for a in sys.argv[1:]]
    if not args or args[0].startswith("--"):
        sys.exit(__doc__)
    out = Path(args[0])
    opt = {args[i]: args[i + 1] for i in range(1, len(args) - 1, 2)}
    key, prev = opt.get("--key"), previous(opt.get("--previous"))
    out.mkdir(parents=True, exist_ok=True)

    apps = []
    for d in sorted(p.parent for p in APPS.glob("*/app.txt")):
        if any(ln.split("#", 1)[0].split()[:1] == ["dev"] for ln in (d / "app.txt").read_text().splitlines()):
            continue  # a development app (e.g. diag): installed from the PC, never published
        r = subprocess.run([sys.executable, str(HERE / "build.py"), str(d)], capture_output=True, text=True)
        if r.returncode:
            fail(f"{d.name}: {r.stdout}{r.stderr}")
        pkg = (d / "build" / f"{d.name}.fapp").read_bytes()
        e = header(pkg)
        e.update(about(d))
        e["file"] = f"{d.name}-{e['version']}.fapp"
        e["sha256"] = hashlib.sha256(pkg).hexdigest()
        (out / e["file"]).write_bytes(pkg)
        apps.append(e)

    for k in ("id", "name"):
        seen = {}
        for e in apps:
            if e[k] in seen:
                fail(f"{seen[e[k]]} and {e['file']} have the same {k} {e[k]!r}")
            seen[e[k]] = e["file"]

    serial = 1
    if prev:
        if prev.get("format") != FORMAT:
            fail(f"previous index has format {prev.get('format')}")
        old = {e["id"]: e for e in prev["apps"]}
        for e in apps:
            o = old.get(e["id"])
            if not o:
                continue
            if e["version"] < o["version"]:
                fail(f"{e['name']}: version {e['version']} < published {o['version']}")
            if e["version"] == o["version"] and e["sha256"] != o["sha256"]:
                fail(f"{e['name']}: changed without a new version (bump `version` in app.txt)")
        serial = prev["serial"] + 1

    index = json.dumps({"format": FORMAT, "serial": serial, "apps": apps}, indent=1, ensure_ascii=False).encode()
    (out / "index.json").write_bytes(index)
    if key:
        subprocess.run(["openssl", "dgst", "-sha256", "-sign", key, "-out", str(out / "index.json.sig"),
                        str(out / "index.json")], check=True)
    for e in apps:
        print(f"{e['file']}: {e['name']} v{e['version']}, {e['size']} B, ram {e['ram']} B")
    print(f"index.json: serial {serial}, {len(apps)} apps{'' if key else ' (NOT signed)'}")


if __name__ == "__main__":
    main()
