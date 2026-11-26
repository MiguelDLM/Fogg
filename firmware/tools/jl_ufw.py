#!/usr/bin/env python3
"""Unpack a JieLi AC701N (JL701N / br28) OTA .ufw image.

Everything here was derived from the Kronos_Thunder_V006 image; see ../README.md.

    python3 -I jl_ufw.py unpack <file.ufw> <out_dir> [--key 0xB165]
    python3 -I jl_ufw.py pack <orig.ufw> <edited_dir> <new.ufw>    # in-place edits only

Writes:
    out_dir/ufw/<member>          decrypted UFW members (isd_config.ini, ota.bin, ...)
    out_dir/flash/<file>          decrypted files from the flash.bin root directory
    out_dir/app/<file>            decrypted files from the app area (app.bin, cfg_tool.bin)
and prints the tables, checking every CRC it can.
"""
import argparse
import os
import struct
from functools import lru_cache


def crc16(data, init=0):
    """CRC-16/XMODEM: poly 0x1021, init 0, no reflection. JieLi uses it everywhere."""
    c = init
    for b in data:
        c ^= b << 8
        for _ in range(8):
            c = ((c << 1) ^ 0x1021) & 0xFFFF if c & 0x8000 else (c << 1) & 0xFFFF
    return c


@lru_cache(maxsize=None)
def keystream(key, n=32):
    """JieLi 'ENC' cipher: XOR with the output of a CRC16 (0x1021) LFSR seeded with key."""
    out = bytearray()
    for _ in range(n):
        out.append(key & 0xFF)
        key = ((key << 1) ^ (0x1021 if key & 0x8000 else 0)) & 0xFFFF
    return bytes(out)


def xor(data, key):
    return bytes(a ^ b for a, b in zip(data, keystream(key, len(data))))


def enc_blocks(data, chipkey, addr):
    """Address-keyed mode: each 32-byte block at address A uses key = chipkey ^ (A >> 2).
    The cipher is a XOR, so the same function encrypts and decrypts."""
    out = bytearray()
    start = addr - (addr % 32)
    pad = addr % 32
    buf = bytes(pad) + data
    for o in range(0, len(buf), 32):
        a = start + o
        out += xor(buf[o:o + 32], chipkey ^ ((a >> 2) & 0xFFFF))
    return bytes(out[pad:pad + len(data)])


def ok(a, b):
    return "ok" if a == b else f"MISMATCH (stored {a:#06x}, calc {b:#06x})"


def parse_ufw(u, chipkey):
    hdr = xor(u[:64], 0xFFFF)
    hcrc, lcrc, total, count = struct.unpack("<HHII", hdr[:12])
    count &= 0xFFFF
    chip = hdr[16:24].rstrip(b"\0").decode()
    print(f"UFW header: chip={chip} total_len={total:#x} (file {len(u):#x}) entries={count}")
    print(f"  header crc {ok(hcrc, crc16(hdr[2:64]))}")
    tbl_raw = u[0x40:0x40 + count * 0x50]
    print(f"  list crc   {ok(lcrc, crc16(tbl_raw))}")
    members = []
    for i in range(count):
        e = xor(tbl_raw[i * 0x50:(i + 1) * 0x50], 0xFFFF)
        typ, _, idx, dcrc, _, off, ln, padlen = struct.unpack("<BBHHHIII", e[:20])
        name = e[0x40:0x50].split(b"\0")[0].decode()
        raw = u[off:off + ln]
        # flash.bin, ota.bin, tail.bin are stored as-is; the rest is address-keyed.
        if name in RAW_MEMBERS:
            data = raw
        else:
            data = enc_blocks(raw, chipkey, off)
        print(f"  [{idx}] type={typ:#04x} off={off:#08x} len={ln:#8x} crc {ok(dcrc, crc16(data))}  {name}")
        members.append((name, data))
    return members


def parse_dir(img, base, chipkey=None, ind="  "):
    """32-byte entries: u16 hcrc, u16 dcrc, u32 off, u32 len, u8 attr, u8 res, u16 idx, char name[16]."""
    files = []
    for i in range(64):
        o = base + i * 32
        if chipkey is None:
            e = xor(img[o:o + 32], 0xFFFF)
        else:
            e = enc_blocks(img[o:o + 32], chipkey, o - base)
        hc, dc, off, ln, attr, _, idx = struct.unpack("<HHIIBBH", e[:16])
        name = e[16:].split(b"\0")[0]
        if not name or not all(32 <= x < 127 for x in name):
            break
        name = name.decode()
        line = f"{ind}{o:#08x} attr={attr:#04x} off={off:#09x} len={ln:#9x} hcrc {ok(hc, crc16(e[2:32]))}"
        files.append((name, attr, off, ln, dc))
        print(line + f"  {name}")
    return files


RAW_MEMBERS = ("flash.bin", "ota.bin", "tail.bin", "info.log")
UFW_ENT = 0x50


def _read_optional(path):
    return open(path, "rb").read() if os.path.isfile(path) else None


def _put_entry_addr(img, base, i, entry, chipkey):
    """Write a 32-byte directory entry of an address-keyed directory, fixing its hcrc."""
    entry = bytearray(entry)
    entry[0:2] = struct.pack("<H", crc16(entry[2:32]))
    o = base + i * 32
    img[o:o + 32] = enc_blocks(bytes(entry), chipkey, o - base)


def pack(orig_path, src, out_path, chipkey):
    """Rebuild a .ufw from the original image plus the (possibly edited) files of an unpack dir.

    In-place only: every replaced file must keep its exact size, because the internal flash
    is full up to the VM partition (0x1AF000) and growing would need a new layout.
    """
    u = bytearray(open(orig_path, "rb").read())
    hdr = bytearray(xor(u[:64], 0xFFFF))
    count = struct.unpack("<I", hdr[8:12])[0] & 0xFFFF
    ents = [bytearray(xor(u[0x40 + i * UFW_ENT:0x40 + (i + 1) * UFW_ENT], 0xFFFF)) for i in range(count)]

    def member(name):
        for e in ents:
            if e[0x40:0x50].split(b"\0")[0].decode() == name:
                return e
        raise KeyError(name)

    # --- flash.bin -------------------------------------------------------------
    fe = member("flash.bin")
    f_off, f_len = struct.unpack("<II", fe[8:16])
    flash = bytearray(u[f_off:f_off + f_len])

    # Root directory (key 0xFFFF): the header's list CRC is not understood yet, so refuse edits.
    app_base = None
    for name, attr, off, ln, dc in parse_dir(flash, 0x20, ind="  root "):
        if attr == 0x81:
            app_base = off
            continue
        new = _read_optional(f"{src}/flash/{name}")
        if new is not None and new != bytes(flash[off:off + ln]):
            raise SystemExit(f"flash/{name}: editing root-directory files is not supported yet")

    changed = []
    app_files = parse_dir(flash, app_base, chipkey, ind="  app  ")
    for i, (name, attr, off, ln, dc) in enumerate(app_files):
        if attr != 0x82:
            continue
        new = _read_optional(f"{src}/app/{name}")
        if new is None:
            continue
        if len(new) != ln:
            raise SystemExit(f"app/{name}: size {len(new):#x} != original {ln:#x} (in-place only)")
        old = enc_blocks(bytes(flash[app_base + off:app_base + off + ln]), chipkey, off)
        if new == old:
            continue
        flash[app_base + off:app_base + off + ln] = enc_blocks(new, chipkey, off)
        e = bytearray(enc_blocks(bytes(flash[app_base + i * 32:app_base + i * 32 + 32]), chipkey, i * 32))
        e[2:4] = struct.pack("<H", crc16(new))
        _put_entry_addr(flash, app_base, i, e, chipkey)
        changed.append(f"app/{name}")

    if changed:
        # app_area_head.dcrc = CRC16 of the decrypted area [0x20, len)
        head = bytearray(enc_blocks(bytes(flash[app_base:app_base + 32]), chipkey, 0))
        area_len = struct.unpack("<I", head[8:12])[0]
        area = enc_blocks(bytes(flash[app_base:app_base + area_len]), chipkey, 0)
        head[2:4] = struct.pack("<H", crc16(area[0x20:area_len]))
        _put_entry_addr(flash, app_base, 0, head, chipkey)

    # --- UFW members -------------------------------------------------------------
    for e in ents:
        name = e[0x40:0x50].split(b"\0")[0].decode()
        off, ln = struct.unpack("<II", e[8:16])
        if name == "flash.bin":
            data = bytes(flash)
        else:
            new = _read_optional(f"{src}/ufw/{name}")
            raw_old = bytes(u[off:off + ln])
            old = raw_old if name in RAW_MEMBERS else enc_blocks(raw_old, chipkey, off)
            data = old if new is None else new
            if len(data) != ln:
                raise SystemExit(f"ufw/{name}: size {len(data):#x} != original {ln:#x} (in-place only)")
            if data != old:
                changed.append(f"ufw/{name}")
        u[off:off + ln] = data if name in RAW_MEMBERS else enc_blocks(data, chipkey, off)
        e[4:6] = struct.pack("<H", crc16(data))

    # --- tables and header ----------------------------------------------------------
    for i, e in enumerate(ents):
        u[0x40 + i * UFW_ENT:0x40 + (i + 1) * UFW_ENT] = xor(bytes(e), 0xFFFF)
    hdr[2:4] = struct.pack("<H", crc16(bytes(u[0x40:0x40 + count * UFW_ENT])))
    hdr[0:2] = struct.pack("<H", crc16(bytes(hdr[2:64])))
    u[:64] = xor(bytes(hdr), 0xFFFF)

    open(out_path, "wb").write(u)
    print(f"\nwrote {out_path}; changed: {', '.join(changed) or 'nothing'}")
    print("note: tail.bin is copied unchanged (purpose unknown, may be a signature)")


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    up = sub.add_parser("unpack", help="decrypt a .ufw into a directory")
    up.add_argument("ufw")
    up.add_argument("out")
    pk = sub.add_parser("pack", help="rebuild a .ufw from the original plus an edited unpack dir")
    pk.add_argument("orig")
    pk.add_argument("src")
    pk.add_argument("out")
    for p in (up, pk):
        p.add_argument("--key", type=lambda s: int(s, 0), default=0xB165)
    a = ap.parse_args()
    if a.cmd == "pack":
        return pack(a.orig, a.src, a.out, a.key)
    unpack(a)


def unpack(a):
    u = open(a.ufw, "rb").read()

    os.makedirs(f"{a.out}/ufw", exist_ok=True)
    members = parse_ufw(u, a.key)
    for name, data in members:
        open(f"{a.out}/ufw/{name}", "wb").write(data)

    flash = dict(members)["flash.bin"]
    fh = xor(flash[:32], 0xFFFF)
    print(f"\nflash.bin header crc {ok(struct.unpack('<H', fh[:2])[0], crc16(fh[2:32]))}, chip={flash[16:24].rstrip(bytes([0xff,0])).decode()}")
    os.makedirs(f"{a.out}/flash", exist_ok=True)
    app_base = None
    for name, attr, off, ln, dc in parse_dir(flash, 0x20):
        if attr == 0x81:
            app_base = off
        elif off + ln <= len(flash):
            data = flash[off:off + ln]
            print(f"      data crc {ok(dc, crc16(data))}  {name}")
            open(f"{a.out}/flash/{name}", "wb").write(data)

    print(f"\napp area @ flash {app_base:#x} (mapped at 0x6000000)")
    os.makedirs(f"{a.out}/app", exist_ok=True)
    for name, attr, off, ln, dc in parse_dir(flash, app_base, a.key):
        if attr == 0x82 and app_base + off + ln <= len(flash):
            data = enc_blocks(flash[app_base + off:app_base + off + ln], a.key, off)
            print(f"      data crc {ok(dc, crc16(data))}  {name}")
            open(f"{a.out}/app/{name}", "wb").write(data)


if __name__ == "__main__":
    main()
