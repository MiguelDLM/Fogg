package com.example.dialsender.ble;

import java.nio.charset.StandardCharsets;

/**
 * Checks a {@code .ufw} before it is offered to the watch: the same integrity the watch's
 * loader relies on (CRC-16 everywhere, no signature; firmware/docs/07 §4), plus that it is for
 * this chip and this chip key. A file that fails here is refused, whatever it is.
 *
 * <p>Layout (firmware/tools/jl_ufw.py, the customizer's {@code jlufw} crate, which round-trip
 * the original byte for byte): 64-byte header and 0x50-byte entries, XORed with the key
 * 0xFFFF; members other than flash.bin/ota.bin/tail.bin/info.log encrypted with the chip key by
 * address; inside flash.bin, a directory (key 0xFFFF) whose {@code app_dir_head} entry starts
 * the application area, encrypted with the chip key.
 */
public final class UfwFile {

    /** The chip key of the Kronos Thunder's firmware (and so of the chip: it runs it). */
    public static final int CHIP_KEY = 0xB165;
    public static final String CHIP = "JL701N";

    public static final int OK = 0, TOO_SHORT = 1, BAD_HEADER = 2, BAD_LIST = 3, NOT_THIS_CHIP = 4,
            BAD_SIZE = 5, BAD_MEMBER = 6, MISSING = 7, NOT_THIS_KEY = 8, BAD_APP = 9, NOT_THIS_WATCH = 10;

    /**
     * What this model calls itself: the firmware flag of its device information, built from the
     * string in app.bin ({@code 0x605478C}: platform "JL", prototype "AM05", this). The Kronos 2's
     * firmware (same chip, same key, passes everything else) has "AM18_KRONOS_2" instead.
     */
    public static final String THUNDER = "G6_NEW_Kronos_Thunder";

    public final int problem;
    /** The member whose CRC failed, or the one missing. */
    public final String detail;
    public final int appLength;

    private UfwFile(int problem, String detail, int appLength) {
        this.problem = problem;
        this.detail = detail;
        this.appLength = appLength;
    }

    public boolean ok() {
        return problem == OK;
    }

    public static UfwFile check(byte[] raw) {
        return check(raw, THUNDER);
    }

    /** @param product the firmware flag the watch reports; its app.bin must carry the same. */
    public static UfwFile check(byte[] raw, String product) {
        if (raw == null || raw.length < 0x40 + 0x50) {
            return new UfwFile(TOO_SHORT, null, 0);
        }
        byte[] hdr = xor(raw, 0, 64, 0xFFFF);
        if (crc16(hdr, 2, 62, 0) != u16(hdr, 0)) {
            return new UfwFile(BAD_HEADER, null, 0);
        }
        int count = u16(hdr, 8);
        if (count == 0 || 0x40 + count * 0x50 > raw.length || crc16(raw, 0x40, count * 0x50, 0) != u16(hdr, 2)) {
            return new UfwFile(BAD_LIST, null, 0);
        }
        if (!CHIP.equals(cstr(hdr, 16, 8))) {
            return new UfwFile(NOT_THIS_CHIP, cstr(hdr, 16, 8), 0);
        }
        if (u32(hdr, 4) != raw.length) {
            return new UfwFile(BAD_SIZE, null, 0);
        }
        int flashOff = -1, flashLen = 0;
        boolean ota = false;
        for (int i = 0; i < count; i++) {
            byte[] e = xor(raw, 0x40 + i * 0x50, 0x50, 0xFFFF);
            String name = cstr(e, 0x40, 16);
            int off = (int) u32(e, 8), len = (int) u32(e, 12);
            if (off < 0 || len < 0 || (long) off + len > raw.length) {
                return new UfwFile(BAD_MEMBER, name, 0);
            }
            byte[] data = isRaw(name) ? slice(raw, off, len) : blocks(raw, off, len, CHIP_KEY, off);
            if (crc16(data, 0, len, 0) != u16(e, 4)) {
                return new UfwFile(BAD_MEMBER, name, 0);
            }
            if (name.equals("flash.bin")) {
                flashOff = off;
                flashLen = len;
            }
            ota |= name.equals("ota.bin");
        }
        if (flashOff < 0) {
            return new UfwFile(MISSING, "flash.bin", 0);
        }
        if (!ota) {
            return new UfwFile(MISSING, "ota.bin", 0);
        }
        byte[] flash = slice(raw, flashOff, flashLen);
        int base = -1;
        for (int i = 0; i < 64 && 0x20 + i * 32 + 32 <= flash.length; i++) {
            byte[] d = xor(flash, 0x20 + i * 32, 32, 0xFFFF);
            String name = cstr(d, 16, 16);
            if (name.isEmpty()) {
                break;
            }
            if ((d[12] & 0xFF) == 0x81) {
                base = (int) u32(d, 4);
                break;
            }
        }
        if (base < 0 || base + 64 > flash.length) {
            return new UfwFile(MISSING, "app_dir_head", 0);
        }
        // The application area's head, decrypted with this chip's key, names itself.
        byte[] head = blocks(flash, base, 32, CHIP_KEY, 0);
        if (!cstr(head, 16, 16).equals("app_area_head") || crc16(head, 2, 30, 0) != u16(head, 0)) {
            return new UfwFile(NOT_THIS_KEY, null, 0);
        }
        for (int i = 1; i < 64 && base + i * 32 + 32 <= flash.length; i++) {
            byte[] d = blocks(flash, base + i * 32, 32, CHIP_KEY, i * 32);
            String name = cstr(d, 16, 16);
            if (name.isEmpty()) {
                break;
            }
            if (name.equals("app.bin") && (d[12] & 0xFF) == 0x82) {
                int off = (int) u32(d, 4), len = (int) u32(d, 8);
                if (off < 0 || len <= 0 || (long) base + off + len > flash.length) {
                    return new UfwFile(BAD_APP, null, 0);
                }
                byte[] app = blocks(flash, base + off, len, CHIP_KEY, off);
                if (crc16(app, 0, len, 0) != u16(d, 2)) {
                    return new UfwFile(BAD_APP, null, 0);
                }
                if (product != null && !product.isEmpty() && indexOf(app, (product + "\0").getBytes(StandardCharsets.ISO_8859_1)) < 0) {
                    return new UfwFile(NOT_THIS_WATCH, product, len);
                }
                return new UfwFile(OK, null, len);
            }
        }
        return new UfwFile(MISSING, "app.bin", 0);
    }

    static int indexOf(byte[] hay, byte[] needle) {
        outer:
        for (int i = 0; i + needle.length <= hay.length; i++) {
            for (int j = 0; j < needle.length; j++) {
                if (hay[i + j] != needle[j]) {
                    continue outer;
                }
            }
            return i;
        }
        return -1;
    }

    private static boolean isRaw(String name) {
        return name.equals("flash.bin") || name.equals("ota.bin") || name.equals("tail.bin") || name.equals("info.log");
    }

    /** The XOR stream of the JieLi cipher: key LFSR with the CRC-16 polynomial. */
    static byte[] xor(byte[] src, int off, int len, int key) {
        byte[] out = new byte[len];
        int k = key & 0xFFFF;
        for (int i = 0; i < len; i++) {
            out[i] = (byte) (src[off + i] ^ k);
            k = ((k << 1) ^ ((k & 0x8000) != 0 ? 0x1021 : 0)) & 0xFFFF;
        }
        return out;
    }

    /** Address-keyed mode: each 32-byte block at address A keyed with chipKey ^ (A >> 2). */
    static byte[] blocks(byte[] src, int off, int len, int chipKey, int addr) {
        byte[] out = new byte[len];
        int i = 0;
        while (i < len) {
            int a = addr + i;
            int start = a & ~31;
            int n = Math.min(len - i, start + 32 - a);
            int k = (chipKey ^ (start >>> 2)) & 0xFFFF;
            for (int j = 0; j < a - start; j++) {
                k = ((k << 1) ^ ((k & 0x8000) != 0 ? 0x1021 : 0)) & 0xFFFF;
            }
            for (int j = 0; j < n; j++) {
                out[i + j] = (byte) (src[off + i + j] ^ k);
                k = ((k << 1) ^ ((k & 0x8000) != 0 ? 0x1021 : 0)) & 0xFFFF;
            }
            i += n;
        }
        return out;
    }

    /** CRC-16/XMODEM (poly 0x1021). */
    static int crc16(byte[] b, int off, int len, int crc) {
        int c = crc & 0xFFFF;
        for (int i = 0; i < len; i++) {
            c ^= (b[off + i] & 0xFF) << 8;
            for (int j = 0; j < 8; j++) {
                c = (c & 0x8000) != 0 ? ((c << 1) ^ 0x1021) & 0xFFFF : (c << 1) & 0xFFFF;
            }
        }
        return c;
    }

    private static byte[] slice(byte[] b, int off, int len) {
        byte[] out = new byte[len];
        System.arraycopy(b, off, out, 0, len);
        return out;
    }

    private static int u16(byte[] b, int o) {
        return (b[o] & 0xFF) | (b[o + 1] & 0xFF) << 8;
    }

    private static long u32(byte[] b, int o) {
        return (b[o] & 0xFFL) | (b[o + 1] & 0xFFL) << 8 | (b[o + 2] & 0xFFL) << 16 | (b[o + 3] & 0xFFL) << 24;
    }

    private static String cstr(byte[] b, int o, int max) {
        int n = 0;
        while (n < max && o + n < b.length && b[o + n] != 0) {
            n++;
        }
        return new String(b, o, n, StandardCharsets.ISO_8859_1);
    }
}
