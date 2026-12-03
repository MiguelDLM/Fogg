#!/usr/bin/env python3
"""Build a Fogg app (firmware/apps/<app>/) into a .fapp package the phone can install.

    python3 apps/sdk/build.py apps/notas            # -> apps/notas/build/notas.fapp
    python3 apps/sdk/build.py apps/notas --android  # and into the phone app's catalog
                                                    #    (dial-sender/app/src/main/assets/apps/)

app.txt:
    name     Notas            (shown in the launcher, at most 12 UTF-16 units)
    id       0x00000001       (the store's id for the app)
    version  1
    source   main.c           (one or more)
    image    ICON icon.png    (optional: `const fapp_image_t ICON` in gen_images.h, RGB565)
    image    S1 s1.png rle    (RGBA5658-RLE: alpha kept, runs compressed; for flat shapes such as
                               silhouettes, one GPU job per draw like any image)
    about    One line for the store (optional; about_es: the same in Spanish)
    data     16384            (optional, ABI 2: bytes for the app's data, which its phone companion sends)

The app is linked twice, at two addresses 64 KB apart. Every 32-bit word whose value moves by exactly
that much is an absolute address (pi32v2 loads them as `rX = imm32`, 2-byte aligned): the package lists
their offsets and stores the image as if linked at 0, so the phone only adds the install address.
Anything else that differs between the two links stops the build.

.fapp (little-endian):
    0   "FPK1"
    4   u16 abi, u16 version
    8   u32 app_id
    12  u32 ram_size
    16  u32 image_len
    20  u32 reloc_count
    24  u16 name[12]
    48  u32 data_size (ABI 2: bytes reserved for the app's data, whole 4 KB sectors), 12 bytes 0
    64  u32 reloc[reloc_count]   (offsets into the image)
    ..  image (linked at 0)
"""
import struct
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
FW = HERE.parent.parent
ABI = 4                      # the newest the SDK knows; an app declares its own in its descriptor
NAME_LEN = 12
FAPP_MAGIC = 0x50504146
RAM_MAX = 0x40000
BASE_A = 0x04F81040          # a realistic install address (store + 64-byte header)
BASE_B = BASE_A + 0x10000


def toolchain():
    root = FW / "sdk-build" / "toolchain"
    for d in sorted(root.glob("*")) + [root]:
        if (d / "pi32v2" / "bin" / "clang").exists():
            return d / "pi32v2" / "bin"
    sys.exit("pi32v2 toolchain not found under sdk-build/toolchain (setup-toolchain.sh)")


def run(*a):
    r = subprocess.run([str(x) for x in a], capture_output=True, text=True)
    if r.returncode:
        sys.exit(f"{a[0]} failed:\n{r.stdout}{r.stderr}")
    return r.stdout


def manifest(d):
    m = {"sources": [], "images": []}
    for ln in (d / "app.txt").read_text().splitlines():
        ln = ln.split("#", 1)[0].strip()
        if not ln:
            continue
        k, _, v = ln.partition(" ")
        v = v.strip()
        if k == "source":
            m["sources"].append(v)
        elif k == "image":
            p = v.split()
            if len(p) == 2:
                p.append("")
            if len(p) != 3 or p[2] not in ("", "rle"):
                sys.exit(f"app.txt: image {v!r}: NAME file.png [rle]")
            m["images"].append(tuple(p))
        elif k in ("name", "id", "version"):
            m[k] = v
        elif k == "data":
            m["data"] = int(v, 0)
        elif k == "dev":
            pass  # a development app: store.py does not publish it
        elif k in ("about", "about_es"):
            pass  # the store's description (store.py)
        else:
            sys.exit(f"app.txt: unknown key {k!r}")
    for k in ("name", "id", "version"):
        if k not in m:
            sys.exit(f"app.txt: missing {k}")
    if not m["sources"]:
        sys.exit("app.txt: no source")
    if len(m["name"].encode("utf-16-le")) // 2 > NAME_LEN:
        sys.exit(f"app.txt: name longer than {NAME_LEN} UTF-16 units")
    return m


def rgb565_image(name, png):
    from PIL import Image
    im = Image.open(png).convert("RGB")
    w, h = im.size
    stride = (w * 2 + 3) & ~3
    raw = bytearray()
    for y in range(h):
        row = bytearray()
        for x in range(w):
            r, g, b = im.getpixel((x, y))
            v = (r >> 3) << 11 | (g >> 2) << 5 | b >> 3
            row += v.to_bytes(2, "big")
        raw += row + bytes(stride - len(row))
    body = ",".join(str(b) for b in raw)
    return (f"static const unsigned char {name}_data[] __attribute__((aligned(4))) = {{{body}}};\n"
            f"static const fapp_image_t {name} = {{ {name}_data, {w}, {h}, 0x01 }};\n")


def rle_row(px, out):
    """One row of 3-byte pixels: 0x80|n + pixel repeats it n times, n + n pixels copies them (n <= 127).
    The encoder of jlufw::uipack (runs of 2 or 3 and more, whichever is smaller)."""
    def best(min_run):
        o = bytearray()
        n, i = len(px), 0
        def run_at(i):
            r = 1
            while i + r < n and r < 127 and px[i + r] == px[i]:
                r += 1
            return r
        while i < n:
            r = run_at(i)
            if r >= min_run:
                o.append(0x80 | r)
                o += px[i]
                i += r
            else:
                s = i
                while i < n and i - s < 127 and run_at(i) < min_run:
                    i += 1
                o.append(i - s)
                o += b"".join(px[s:i])
        return o
    a, b = best(3), best(2)
    out += b if len(b) < len(a) else a


def rgba5658_rle_blob(png):
    """The RLE image as the GPU reads it: h row entries {off_lo:16, off_hi:5, len:11} (little-endian),
    then one stream per row, in order (the watch's GPU reads them in sequence [H]). (w, h, blob)."""
    from PIL import Image
    im = Image.open(png).convert("RGBA")
    w, h = im.size
    blob = bytearray(4 * h)
    for y in range(h):
        px = []
        for x in range(w):
            r, g, b, a = im.getpixel((x, y))
            v = (r >> 3) << 11 | (g >> 2) << 5 | b >> 3
            px.append(bytes((a, v >> 8, v & 0xFF)) if a else b"\0\0\0")
        off = len(blob)
        rle_row(px, blob)
        n = len(blob) - off
        if off >= 1 << 21 or n >= 1 << 11:
            sys.exit(f"{png}: too big for the RLE row table")
        blob[4 * y:4 * y + 4] = (off | n << 21).to_bytes(4, "little")
    return w, h, blob


def rgba5658_rle_image(name, png):
    w, h, blob = rgba5658_rle_blob(png)
    body = ",".join(str(b) for b in blob)
    return (f"static const unsigned char {name}_data[] __attribute__((aligned(4))) = {{{body}}};\n"
            f"static const fapp_image_t {name} = {{ {name}_data, {w}, {h}, {len(blob)}u << 8 | 0x31 }};\n")


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if len(args) != 1:
        sys.exit(__doc__)
    d = Path(args[0]).resolve()
    m = manifest(d)
    out = d / "build"
    out.mkdir(exist_ok=True)
    tc = toolchain()

    gen = "#pragma once\n#include \"fapp.h\"\n" + "".join(
        (rgba5658_rle_image if k == "rle" else rgb565_image)(n, d / f) for n, f, k in m["images"])
    (out / "gen_images.h").write_text(gen)

    objs = []
    for s in m["sources"]:
        o = out / (Path(s).stem + ".o")
        run(tc / "clang", "-target", "pi32v2", "-mcpu=r3", "-integrated-as", "-Oz", "-ffreestanding",
            "-fno-common", "-fno-jump-tables", "-ffunction-sections", "-fdata-sections", "-Wall",
            "-Werror=implicit-function-declaration", "-Werror=incompatible-pointer-types",
            "-I", HERE, "-I", out, "-c", d / s, "-o", o)
        objs.append(o)

    def link(base):
        ld = out / f"link_{base:x}.ld"
        ld.write_text(
            "SECTIONS\n{\n"
            f"  . = {base:#x};\n"
            "  .app : { KEEP(*(.fapp)) *(.text .text.*) *(.rodata .rodata.* .const .const.*) . = ALIGN(4); }\n"
            "  .rw : { *(.data .data.* .sdata .sdata.*) *(.bss .bss.* .sbss .sbss.*) *(COMMON) }\n"
            "  /DISCARD/ : { *(.comment) *(.note*) }\n}\n")
        elf = out / f"app_{base:x}.elf"
        run(tc / "ld", "--gc-sections", "-e", "fapp", "-T", ld, *objs, "-o", elf)
        heads = run(tc / "objdump", "-h", elf)
        for ln in heads.splitlines():
            p = ln.split()
            if len(p) >= 3 and p[1] == ".rw" and int(p[2], 16) > 0:
                sys.exit(f"the app uses {int(p[2], 16)} B of writable globals; keep state in `ram` (fapp.h)")
        syms = {l.split()[2]: int(l.split()[0], 16) for l in run(tc / "nm", elf).splitlines() if len(l.split()) == 3}
        if syms.get("fapp") != base:
            sys.exit("`FAPP_DESCRIPTOR` is missing or not first")
        bin_ = out / f"app_{base:x}.bin"
        run(tc / "objcopy", "-O", "binary", "-j", ".app", elf, bin_)
        return bin_.read_bytes()

    a, b = link(BASE_A), link(BASE_B)
    if len(a) != len(b):
        sys.exit("the two links differ in size: cannot relocate")
    delta = BASE_B - BASE_A
    rel, covered = [], set()
    for i in range(0, len(a) - 3, 2):
        va, vb = struct.unpack_from("<I", a, i)[0], struct.unpack_from("<I", b, i)[0]
        if (vb - va) & 0xFFFFFFFF == delta and BASE_A <= va <= BASE_A + len(a):
            rel.append(i)
            covered.update(range(i, i + 4))
    stray = [i for i in range(len(a)) if a[i] != b[i] and i not in covered]
    if stray:
        sys.exit(f"bytes that move with the address but are not a 32-bit address: {stray[:8]}")
    img = bytearray(a)
    for i in rel:
        struct.pack_into("<I", img, i, struct.unpack_from("<I", img, i)[0] - BASE_A)

    magic, abi, _, ram = struct.unpack_from("<IHHI", img, 0)
    if magic != FAPP_MAGIC or not 1 <= abi <= ABI:
        sys.exit("the image does not start with a fapp_t of a known ABI")
    if ram > RAM_MAX:
        sys.exit(f"ram_size {ram} > {RAM_MAX}")
    name = m["name"].encode("utf-16-le").ljust(NAME_LEN * 2, b"\0")
    hdr = struct.pack("<4sHHIIII", b"FPK1", abi, int(m["version"], 0), int(m["id"], 0), ram, len(img), len(rel))
    data = m.get("data", 0)
    if data % 4096 or data < 0:
        sys.exit("app.txt: data must be whole 4096-byte sectors")
    hdr += name + struct.pack("<I", data) + bytes(12)
    assert len(hdr) == 64
    pkg = hdr + b"".join(struct.pack("<I", i) for i in rel) + bytes(img)
    dst = out / (d.name + ".fapp")
    dst.write_bytes(pkg)
    print(f"{dst}: image {len(img)} B, {len(rel)} relocations, ram {ram} B")
    if "--android" in sys.argv:
        cat = FW.parent / "dial-sender" / "app" / "src" / "main" / "assets" / "apps"
        cat.mkdir(parents=True, exist_ok=True)
        (cat / dst.name).write_bytes(pkg)
        print(f"catalog: {cat / dst.name}")


if __name__ == "__main__":
    main()
