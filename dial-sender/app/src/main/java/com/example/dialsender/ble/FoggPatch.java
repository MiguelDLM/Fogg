package com.example.dialsender.ble;

import java.io.ByteArrayOutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * Fogg patches ({@code .fpatch}): turns the user's own OEM firmware (from the manufacturer's server,
 * {@link VendorFirmware}) into the Fogg firmware, on the phone. Java port of {@code jlufw::fpatch} and of the
 * {@code app.bin} path of {@code jlufw::pack}; the published patches live in {@code firmware/patches/}.
 *
 * <p>The patch rebuilds the decrypted {@code app.bin} from COPY operations (bytes of the OEM image) and
 * literals (Fogg's own code and tables), then the {@code .ufw} is re-encrypted and its CRCs fixed. Both ends
 * are proved: the OEM file must have the SHA-256 the patch was made from, and the result must have the
 * SHA-256 of the very firmware tested in the emulator ({@code tests/patches.rs}); otherwise nothing is
 * returned.
 */
public final class FoggPatch {
    public static final int HEADER = 112;

    public final byte[] oemSha256;
    public final byte[] resultSha256;
    public final int appLen;
    public final String name;
    /** {src, len} for a copy, or {-1, index into literals}. */
    private final List<int[]> ops;
    private final List<byte[]> literals;

    private FoggPatch(byte[] oem, byte[] result, int appLen, String name, List<int[]> ops, List<byte[]> literals) {
        this.oemSha256 = oem;
        this.resultSha256 = result;
        this.appLen = appLen;
        this.name = name;
        this.ops = ops;
        this.literals = literals;
    }

    public static FoggPatch parse(byte[] d) {
        if (d == null || d.length < HEADER || d[0] != 'F' || d[1] != 'P' || d[2] != 'T' || d[3] != '1') {
            throw new IllegalArgumentException("not a Fogg patch");
        }
        ByteBuffer b = ByteBuffer.wrap(d).order(ByteOrder.LITTLE_ENDIAN);
        if (b.getShort(4) != 1) throw new IllegalArgumentException("unknown patch version");
        int appLen = b.getInt(72), n = b.getInt(76);
        int nameLen = 0;
        while (nameLen < 32 && d[80 + nameLen] != 0) nameLen++;
        String name = new String(d, 80, nameLen, StandardCharsets.US_ASCII);
        List<int[]> ops = new ArrayList<>();
        List<byte[]> lits = new ArrayList<>();
        int o = HEADER;
        for (int i = 0; i < n; i++) {
            if (o + 5 > d.length) throw new IllegalArgumentException("truncated patch");
            int t = d[o];
            if (t == 1) {
                if (o + 9 > d.length) throw new IllegalArgumentException("truncated patch");
                ops.add(new int[] { b.getInt(o + 1), b.getInt(o + 5) });
                o += 9;
            } else if (t == 2) {
                int len = b.getInt(o + 1);
                if (len < 0 || o + 5 + len > d.length) throw new IllegalArgumentException("truncated patch");
                lits.add(Arrays.copyOfRange(d, o + 5, o + 5 + len));
                ops.add(new int[] { -1, lits.size() - 1 });
                o += 5 + len;
            } else {
                throw new IllegalArgumentException("unknown operation " + t);
            }
        }
        if (o != d.length) throw new IllegalArgumentException("extra bytes after the patch");
        return new FoggPatch(Arrays.copyOfRange(d, 8, 40), Arrays.copyOfRange(d, 40, 72), appLen, name, ops, lits);
    }

    /** The patched app.bin from the OEM one. */
    public byte[] applyApp(byte[] oemApp) {
        ByteArrayOutputStream out = new ByteArrayOutputStream(appLen);
        for (int[] op : ops) {
            if (op[0] >= 0) {
                long end = (long) op[0] + op[1];
                if (op[1] < 0 || end > oemApp.length) throw new IllegalArgumentException("copy outside the OEM app.bin");
                out.write(oemApp, op[0], op[1]);
            } else {
                byte[] l = literals.get(op[1]);
                out.write(l, 0, l.length);
            }
            if (out.size() > appLen) throw new IllegalArgumentException("the patch makes app.bin too long");
        }
        if (out.size() != appLen) throw new IllegalArgumentException("the patch makes app.bin of another size");
        return out.toByteArray();
    }

    /**
     * The Fogg {@code .ufw} from the OEM one.
     *
     * @throws IllegalArgumentException if the OEM file is not the one the patch is for, or the result is not
     *                                  byte-for-byte the firmware the patch promises.
     */
    public byte[] apply(byte[] oemUfw) {
        if (!Arrays.equals(sha256(oemUfw), oemSha256)) {
            throw new IllegalArgumentException("this patch is for another original firmware");
        }
        Layout l = Layout.of(oemUfw);
        byte[] oemApp = UfwFile.blocks(oemUfw, l.flashOff + l.base + l.appOff, l.appLen, UfwFile.CHIP_KEY, l.appOff);
        byte[] out = repackApp(oemUfw, applyApp(oemApp), l);
        if (!Arrays.equals(sha256(out), resultSha256)) {
            throw new IllegalArgumentException("the rebuilt firmware is not the expected one");
        }
        return out;
    }

    public static byte[] sha256(byte[] d) {
        try {
            return MessageDigest.getInstance("SHA-256").digest(d);
        } catch (Exception e) {
            throw new IllegalStateException(e);
        }
    }

    public static String hex(byte[] d) {
        StringBuilder sb = new StringBuilder();
        for (byte x : d) sb.append(String.format("%02x", x & 0xFF));
        return sb.toString();
    }

    // ------------------------------------------------------------------ the .ufw (as jlufw::pack_bytes)

    /** Where flash.bin, the application area and app.bin sit in a .ufw. */
    static final class Layout {
        int count, flashEntry = -1, flashOff, flashLen, base = -1, appSlot = -1, appOff, appLen;

        static Layout of(byte[] u) {
            Layout l = new Layout();
            byte[] hdr = UfwFile.xor(u, 0, 64, 0xFFFF);
            l.count = u16(hdr, 8);
            for (int i = 0; i < l.count; i++) {
                byte[] e = UfwFile.xor(u, 0x40 + i * 0x50, 0x50, 0xFFFF);
                if (cstr(e, 0x40, 16).equals("flash.bin")) {
                    l.flashEntry = i;
                    l.flashOff = u32(e, 8);
                    l.flashLen = u32(e, 12);
                }
            }
            if (l.flashEntry < 0) throw new IllegalArgumentException("no flash.bin");
            for (int i = 0; i < 64; i++) {
                int o = l.flashOff + 0x20 + i * 32;
                if (o + 32 > u.length) break;
                byte[] d = UfwFile.xor(u, o, 32, 0xFFFF);
                if (cstr(d, 16, 16).isEmpty()) break;
                if ((d[12] & 0xFF) == 0x81) {
                    l.base = u32(d, 4);
                    break;
                }
            }
            if (l.base < 0) throw new IllegalArgumentException("no application area");
            for (int i = 0; i < 64; i++) {
                int o = l.flashOff + l.base + i * 32;
                if (o + 32 > u.length) break;
                byte[] d = UfwFile.blocks(u, o, 32, UfwFile.CHIP_KEY, i * 32);
                String n = cstr(d, 16, 16);
                if (n.isEmpty()) break;
                if (n.equals("app.bin") && (d[12] & 0xFF) == 0x82) {
                    l.appSlot = i;
                    l.appOff = u32(d, 4);
                    l.appLen = u32(d, 8);
                }
            }
            if (l.appSlot < 0) throw new IllegalArgumentException("no app.bin");
            return l;
        }
    }

    static byte[] repackApp(byte[] oem, byte[] app, Layout l) {
        if (app.length != l.appLen) throw new IllegalArgumentException("app.bin must keep its size");
        int key = UfwFile.CHIP_KEY;
        byte[] u = oem.clone();
        byte[] flash = Arrays.copyOfRange(u, l.flashOff, l.flashOff + l.flashLen);
        // app.bin, encrypted by its address in the area, and its directory entry's data CRC.
        System.arraycopy(UfwFile.blocks(app, 0, app.length, key, l.appOff), 0, flash, l.base + l.appOff, app.length);
        byte[] entry = UfwFile.blocks(flash, l.base + l.appSlot * 32, 32, key, l.appSlot * 32);
        putU16(entry, 2, UfwFile.crc16(app, 0, app.length, 0));
        putEntry(flash, l.base, l.appSlot, entry, key);
        // app_area_head: CRC of the decrypted area after the head.
        byte[] head = UfwFile.blocks(flash, l.base, 32, key, 0);
        int areaLen = u32(head, 8);
        byte[] area = UfwFile.blocks(flash, l.base, areaLen, key, 0);
        putU16(head, 2, UfwFile.crc16(area, 0x20, areaLen - 0x20, 0));
        putEntry(flash, l.base, 0, head, key);
        // flash.bin back, its member CRC, the member table, the header.
        System.arraycopy(flash, 0, u, l.flashOff, flash.length);
        byte[] fe = UfwFile.xor(u, 0x40 + l.flashEntry * 0x50, 0x50, 0xFFFF);
        putU16(fe, 4, UfwFile.crc16(flash, 0, flash.length, 0));
        System.arraycopy(UfwFile.xor(fe, 0, 0x50, 0xFFFF), 0, u, 0x40 + l.flashEntry * 0x50, 0x50);
        byte[] hdr = UfwFile.xor(u, 0, 64, 0xFFFF);
        putU16(hdr, 2, UfwFile.crc16(u, 0x40, l.count * 0x50, 0));
        putU16(hdr, 0, UfwFile.crc16(hdr, 2, 62, 0));
        System.arraycopy(UfwFile.xor(hdr, 0, 64, 0xFFFF), 0, u, 0, 64);
        return u;
    }

    private static void putEntry(byte[] img, int base, int slot, byte[] entry, int key) {
        putU16(entry, 0, UfwFile.crc16(entry, 2, 30, 0));
        System.arraycopy(UfwFile.blocks(entry, 0, 32, key, slot * 32), 0, img, base + slot * 32, 32);
    }

    private static void putU16(byte[] b, int o, int v) {
        b[o] = (byte) v;
        b[o + 1] = (byte) (v >> 8);
    }

    private static int u16(byte[] b, int o) {
        return (b[o] & 0xFF) | (b[o + 1] & 0xFF) << 8;
    }

    private static int u32(byte[] b, int o) {
        return (b[o] & 0xFF) | (b[o + 1] & 0xFF) << 8 | (b[o + 2] & 0xFF) << 16 | (b[o + 3] & 0xFF) << 24;
    }

    private static String cstr(byte[] b, int o, int max) {
        int n = 0;
        while (n < max && o + n < b.length && b[o + n] != 0) n++;
        return new String(b, o, n, StandardCharsets.ISO_8859_1);
    }
}
