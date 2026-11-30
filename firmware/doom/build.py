#!/usr/bin/env python3
"""Builds the Doom blob for the Kronos Thunder (run ./fetch.sh first).

Outputs in build/:
  doom.wadimg   the FreeDM MAP12 mini-WAD (fm1doom's mkwad.py) as a per-lump deflate image (mkimage.py)
  doom_code.bin the engine: code, constants and the .data image, to be written at CODE_EXT in the external flash
  doom.elf      the linked engine (symbols, for the emulator and objdump)
  layout.txt    where everything goes, and the RAM budget

Usage: build.py [--code-ext 0x...] [--wad-ext 0x...] [--ram 0x...] [--ram-size 0x...] [--heap 0x...]
"""
import argparse, os, subprocess, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
VENDOR = HERE / "vendor"
FM1 = VENDOR / "fm1doom"
OUT = HERE / "build"
EXT_WINDOW = 0x4000000          # sfc1_flash_addr2cpu_addr: CPU = flash offset + 0x4000000 [L]
HEAP_END = 0x21FFFF0            # the firmware's PSRAM heap is 0x2000000..0x21FFFF0 [L] (sub_6126640)
# Where the firmware's PSRAM allocator puts the next block with the screen on: after sSlideBuff
# (0x2000010) and sOneScreenBuff (0x213F790, ends 0x21A9818) and a 16-byte header. Measured on the
# watch (jlufw ble psram) [H]; the mod refuses to run if the block lands anywhere else.
PSRAM_BLOCK = 0x21A9828


def toolchain():
    root = HERE.parent / "sdk-build" / "toolchain"
    for d in sorted(root.glob("*")) + [root]:
        if (d / "pi32v2" / "bin" / "clang").exists():
            return d
    sys.exit("pi32v2 toolchain not found (firmware/sdk-build/setup-toolchain.sh)")


def api_const(name):
    """A #define from doom_api.h (the contract the mod checks)."""
    for ln in (HERE / "doom_api.h").read_text().splitlines():
        p = ln.split()
        if len(p) >= 3 and p[0] == "#define" and p[1] == name:
            return int(p[2].rstrip("u"), 0)
    sys.exit(f"{name} not in doom_api.h")


def run(*cmd, **kw):
    r = subprocess.run([str(c) for c in cmd], capture_output=True, text=True, **kw)
    if r.returncode:
        sys.exit(f"failed: {' '.join(map(str, cmd))}\n{r.stdout}{r.stderr}")
    return r.stdout


def main():
    ap = argparse.ArgumentParser()
    num = lambda s: int(s, 0)
    ap.add_argument("--code-ext", type=num, default=0x4A4000, help="external flash offset of the engine (custom-watchface slot)")
    ap.add_argument("--wad-ext", type=num, default=None, help="external flash offset of the WAD (default: after the engine)")
    ap.add_argument("--ext-end", type=num, default=0x594000, help="end of the external flash the port may use")
    ap.add_argument("--ram-size", type=num, default=0x50000, help="PSRAM the blob owns (data, bss, heap, zone)")
    ap.add_argument("--ram", type=num, default=None, help="PSRAM start (default: where the allocator puts the block)")
    ap.add_argument("--deflate-wad", action="store_true",
                    help="compress the WAD per lump (fm1doom's mkimage.py): half the flash, but lumps are inflated into the "
                         "zone and re-inflated whenever it purges them (with a 147 KB zone, ~6 M instructions a tic)")
    ap.add_argument("--image-size", type=num, default=None, help="doom.img size (default DOOM_IMAGE_SIZE)")
    ap.add_argument("--min-zone", type=num, default=80 * 1024, help="refuse a smaller zone")
    ap.add_argument("--heap", type=num, default=0x2000, help="newlib heap (4 KB is too small: lumpinfo realloc)")
    a = ap.parse_args()
    if not (FM1 / "src" / "doomgeneric.c").exists() or not (VENDOR / "freedm-0.13.0" / "freedm.wad").exists():
        sys.exit("run ./fetch.sh first")
    tc = toolchain()
    bin_ = tc / "pi32v2" / "bin"
    lib = tc / "pi32v2" / "lib" / "r3"
    OUT.mkdir(exist_ok=True)

    # 1. the data
    wad = OUT / "freedm_map12.wad"
    img = OUT / "doom.wadimg"
    run(sys.executable, "-I", FM1 / "tools" / "mkwad.py", VENDOR / "freedm-0.13.0" / "freedm.wad", "MAP12", wad)
    if a.deflate_wad:
        run(sys.executable, "-I", FM1 / "tools" / "mkimage.py", wad, img)
    else:
        img.write_bytes(wad.read_bytes())
    wad_len = img.stat().st_size

    # 2. the engine
    cflags = ["-target", "pi32v2", "-mcpu=r3", "-integrated-as", "-Os", "-ffunction-sections", "-fdata-sections",
              "-fno-jump-tables", "-w", f"-I{tc / 'pi32v2' / 'include'}", f"-I{FM1 / 'src'}", f"-I{HERE}",
              "-DFM1_DEVICE", "-DFM1_SMALL", "-DCMAP256", "-DDOOMGENERIC_RESX=320", "-DDOOMGENERIC_RESY=200",
              f"-DDOOM_WAD_LEN={wad_len}u"]
    srcs = sorted((FM1 / "src").glob("*.c")) + [FM1 / "firmware" / "src" / "fm1_libc.c", HERE / "watch_glue.c",
                                                HERE / "doom_jmp.S"]
    objs = []
    (OUT / "obj").mkdir(exist_ok=True)
    deps = [HERE / "doom_api.h", Path(__file__)]
    for c in srcs:
        o = OUT / "obj" / (c.stem + ".o")
        newest = max([c.stat().st_mtime] + [d.stat().st_mtime for d in deps])
        if not o.exists() or o.stat().st_mtime < newest:
            run(bin_ / "clang", *cflags, "-c", c, "-o", o)
        objs.append(o)

    # 3. link: a first pass at the requested place to learn the size, then the WAD right after it
    ram = a.ram if a.ram is not None else PSRAM_BLOCK
    if ram + a.ram_size > HEAP_END:
        sys.exit(f"PSRAM {ram:#x}+{a.ram_size:#x} ends past the firmware heap ({HEAP_END:#x})")
    code_cpu = EXT_WINDOW + a.code_ext
    elf = OUT / "doom.elf"

    def link(wad_ext):
        run(bin_ / "ld", "--gc-sections", "-e", "doom_api", "-T", HERE / "doom.ld",
            "--defsym", f"CODE_ADDR={code_cpu:#x}", "--defsym", f"CODE_SIZE={a.ext_end - a.code_ext:#x}",
            "--defsym", f"RAM_ADDR={ram:#x}", "--defsym", f"RAM_SIZE={a.ram_size:#x}",
            "--defsym", f"HEAP_SIZE={a.heap:#x}", "--defsym", f"WAD_ADDR={EXT_WINDOW + wad_ext:#x}",
            *objs, lib / "libc.a", lib / "libm.a", lib / "libcompiler_rt.a", lib / "libc.a", "-o", elf)
        syms = {}
        for ln in run(bin_ / "nm", elf).splitlines():
            p = ln.split()
            if len(p) == 3:
                syms[p[2]] = int(p[0], 16)
        return syms

    syms = link(a.wad_ext if a.wad_ext is not None else a.code_ext)
    blob_len = syms["_blob_end"] - code_cpu
    wad_ext = a.wad_ext if a.wad_ext is not None else (a.code_ext + blob_len + 0xFFF) & ~0xFFF
    syms = link(wad_ext)
    if syms["doom_api"] != code_cpu:
        sys.exit("doom_api is not at the start of the blob")

    (OUT / "doom.syms").write_text("".join(f"{v:08x} {k}\n" for k, v in sorted(syms.items(), key=lambda i: i[1])))
    text = OUT / "text.bin"
    data = OUT / "data.bin"
    run(bin_ / "objcopy", "-O", "binary", "-j", ".text", elf, text)
    run(bin_ / "objcopy", "-O", "binary", "-j", ".data", elf, data)
    t, d = text.read_bytes(), data.read_bytes()
    if code_cpu + len(t) != syms["_data_load"]:
        sys.exit(f".data load address {syms['_data_load']:#x} does not follow .text ({code_cpu + len(t):#x})")
    blob = t + d
    (OUT / "doom_code.bin").write_bytes(blob)

    bss = syms["_bss_end"] - syms["_bss_start"]
    zone = syms["_zone_end"] - syms["_zone_start"]
    if zone < a.min_zone:
        sys.exit(f"zone only {zone} B: raise --ram-size")
    ext_end = wad_ext + wad_len
    if ext_end > a.ext_end:
        sys.exit(f"engine + WAD end at {ext_end:#x}, past --ext-end {a.ext_end:#x}")
    layout = [
        f"engine    ext {a.code_ext:#08x}..{a.code_ext + len(blob):#08x}  {len(blob):7d} B  (code+rodata {len(t)}, .data image {len(d)})",
        f"wad       ext {wad_ext:#08x}..{ext_end:#08x}  {wad_len:7d} B  (FreeDM MAP12, {'deflate per lump' if a.deflate_wad else 'uncompressed'})",
        f"api       cpu {syms['doom_api']:#010x}",
        f"psram     {ram:#010x}..{ram + a.ram_size:#010x}  {a.ram_size:7d} B",
        f"  .data   {len(d):7d} B",
        f"  .bss    {bss:7d} B",
        f"  heap    {a.heap:7d} B",
        f"  zone    {zone:7d} B",
    ]
    # The one file sent to the watch (BLE 07F2 -> CODE_EXT): engine, WAD, 0xFF padding, trailer (doom_api.h).
    size, trailer = a.image_size or api_const("DOOM_IMAGE_SIZE"), b"DOOMEND2"
    image = bytearray(b"\xff" * size)
    image[:len(blob)] = blob
    image[wad_ext - a.code_ext:wad_ext - a.code_ext + wad_len] = img.read_bytes()
    if wad_ext - a.code_ext + wad_len > size - len(trailer):
        sys.exit(f"engine + WAD ({wad_ext - a.code_ext + wad_len} B) do not fit DOOM_IMAGE_SIZE {size:#x}")
    image[-len(trailer):] = trailer
    (OUT / "doom.img").write_bytes(bytes(image))
    layout.append(f"image     ext {a.code_ext:#08x}..{a.code_ext + size:#08x}  {size:7d} B  (doom.img, {size - (wad_ext - a.code_ext + wad_len)} B spare)")
    (OUT / "layout.txt").write_text("\n".join(layout) + "\n")
    print("\n".join(layout))


if __name__ == "__main__":
    main()
