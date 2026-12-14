#!/usr/bin/env python3
"""Build the published Fogg patches from your own OEM firmware (Bring Your Own Firmware).

    python3 firmware/patches/make.py <oem.ufw> [<oem.ufw> ...]

For each OEM file this script knows (by SHA-256), it builds every variant with `jlufw mod build`, turns
each into a `.fpatch` with `jlufw fpatch make` (no manufacturer bytes; checked to rebuild the very same
`.ufw`), and rewrites `index.json`, which the phone app reads. The OEM files and the built firmwares
are not kept here.

The Fogg version comes from `VERSION` (MAJOR.MINOR.PATCH) and is compiled into the firmware: the
watch announces it in its 07FE reply, with the variant's code. The notes of that version come from
the `## MAJOR.MINOR.PATCH` section of `CHANGES.md`. Use `release.sh` to make a new version.
"""
import hashlib
import json
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
FW = HERE.parent
JLUFW = FW / "customizer" / "target" / "release" / "jlufw"

# Firmwares with a verified target (firmware/mods/targets/<target>.txt).
TARGETS = {
    "a99d72f1f53ea804c0cc86fa059585f0ac703384dd74d025d2480ea8415200ee": {
        "target": "thunder_v006",
        "flag": "G6_NEW_Kronos_Thunder",
        "bleName": "Kronos Thunder",
        "oem_file": "1719889918330_Kronos_Thunder_V006_CC1165W_ota_release_2406261037.ufw",
        "oem_version": "0.0.6",
    },
}

MODS = ["mem-read", "static-image", "app-host", "menu", "cards", "dial-ext", "dial-slots"]
VARIANTS = {
    # name: (code the watch announces in 07FE, languages). Code 0 is a hand-built firmware.
    # Every language that fits next to the mods (JP, ZH, AR, TH are dropped).
    "intl": (1, "EN,ES,PT,FR,DE,IT,NL,PL,TR,RU,CS,ID,VI,EL"),
    "es-en": (2, "EN,ES"),
}


def fogg_version():
    v = (HERE / "VERSION").read_text().strip()
    parts = v.split(".")
    if len(parts) != 3 or not all(p.isdigit() and int(p) < 256 for p in parts):
        sys.exit(f"VERSION must be MAJOR.MINOR.PATCH (each 0-255), not {v!r}")
    return v, [int(p) for p in parts]


def release_notes(version):
    """The text under `## <version>` in CHANGES.md, up to the next `## `."""
    path = HERE / "CHANGES.md"
    lines = path.read_text().splitlines() if path.exists() else []
    out, inside = [], False
    for ln in lines:
        if ln.startswith("## "):
            if inside:
                break
            inside = ln[3:].strip() == version
            continue
        if inside:
            out.append(ln)
    notes = "\n".join(out).strip()
    if not notes:
        sys.exit(f"CHANGES.md has no '## {version}' section")
    return notes


def run(*a):
    r = subprocess.run([str(x) for x in a], capture_output=True, text=True)
    if r.returncode:
        sys.exit(f"{a[0]} {a[1]} failed:\n{r.stdout}{r.stderr}")
    return r.stdout


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    if not JLUFW.exists():
        sys.exit("build the customizer first: cd firmware/customizer && cargo build --release")
    index_path = HERE / "index.json"
    index = json.loads(index_path.read_text()) if index_path.exists() else {"version": 1, "patches": []}
    version, (major, minor, patch_no) = fogg_version()
    notes = release_notes(version)
    index["fogg_version"] = version
    for oem in map(Path, sys.argv[1:]):
        data = oem.read_bytes()
        sha = hashlib.sha256(data).hexdigest()
        t = TARGETS.get(sha)
        if not t:
            print(f"{oem.name}: no verified target for SHA-256 {sha}; skipped")
            continue
        out_dir = HERE / t["target"]
        out_dir.mkdir(exist_ok=True)
        for variant, (code, langs) in VARIANTS.items():
            with tempfile.TemporaryDirectory() as tmp:
                fogg = Path(tmp) / "fogg.ufw"
                run(JLUFW, "mod", "build", oem, fogg, *MODS, "--keep", langs,
                    "--set", f"FOGG_VER_MAJOR={major}", "--set", f"FOGG_VER_MINOR={minor}",
                    "--set", f"FOGG_VER_PATCH={patch_no}", "--set", f"FOGG_VARIANT={code}")
                patch = out_dir / f"{variant}.fpatch"
                run(JLUFW, "fpatch", "make", oem, fogg, f"{t['target']}/{variant}", patch)
                result = hashlib.sha256(fogg.read_bytes()).hexdigest()
            pb = patch.read_bytes()
            entry = {
                "id": f"{t['target']}/{variant}",
                "flag": t["flag"],
                "bleName": t["bleName"],
                "oem_file": t["oem_file"],
                "oem_version": t["oem_version"],
                "oem_sha256": sha,
                "oem_size": len(data),
                "variant": variant,
                "variant_code": code,
                "fogg_version": version,
                "notes": notes,
                "languages": langs.split(","),
                "mods": MODS,
                "file": f"{t['target']}/{variant}.fpatch",
                "size": len(pb),
                "sha256": hashlib.sha256(pb).hexdigest(),
                "result_sha256": result,
            }
            index["patches"] = [p for p in index["patches"] if p["id"] != entry["id"]] + [entry]
            print(f"{entry['id']}: Fogg {version}, {len(pb)} B -> firmware {result[:16]}…")
    index["patches"].sort(key=lambda p: p["id"])
    index_path.write_text(json.dumps(index, indent=2) + "\n")
    print(f"wrote {index_path}")
    # The phone app carries the same index and patches, so migration also works offline.
    assets = FW.parent / "dial-sender" / "app" / "src" / "main" / "assets" / "patches"
    for p in index["patches"]:
        dst = assets / p["file"]
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_bytes((HERE / p["file"]).read_bytes())
    (assets / "index.json").write_text(index_path.read_text())
    print(f"copied to {assets}")


if __name__ == "__main__":
    main()
