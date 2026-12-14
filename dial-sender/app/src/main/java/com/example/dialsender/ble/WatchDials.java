package com.example.dialsender.ble;

import java.io.File;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * The watch's own dials, kept by the {@code dial-slots} mod in place of the factory ones (BLE key 07F7,
 * firmware/mods/dial-slots/main.c). Queries and commands are 07F7 reads (op 0x10); a dial's bytes go
 * as a 07F7 file into the place ALLOC reserved, then COMMIT lists it.
 *
 * <p>The store starts off: the phone turns it on (ENABLE) only once the watch's UI pack and font are
 * backed up, because the factory dials' images are overwritten. The CJK glyphs of the font give a
 * second region once the phone sent the font's header sector without its CJK section (FONT, then the
 * sector as a 07F7 file, made from the backup's font) and the watch restarted.
 */
public final class WatchDials {
    public static final byte KEY = (byte) 0xF7;
    public static final int CMD_INFO = 1, CMD_LIST = 2, CMD_ALLOC = 3, CMD_COMMIT = 4, CMD_REMOVE = 5,
            CMD_ORDER = 6, CMD_SELECT = 7, CMD_ENABLE = 8, CMD_FONT = 9;
    public static final int OK = 0, BAD = 1, NO_SPACE = 2, NOT_FOUND = 3, FULL = 4, NOT_READY = 5, FLASH = 6;
    public static final int R1 = 1, R2 = 2;
    public static final int CONFIRM = 0xA5;
    public static final int NAME_BYTES = 20;
    /** A dial is at most the custom slot. */
    public static final int MAX_SIZE = 0xF0000;
    /** One LIST answer holds this many entries. */
    public static final int LIST_PAGE = 8;
    /** The regions (firmware/mods/dial-slots/main.c): the factory dials' images, the font's CJK glyphs. */
    public static final long R1_START = 0x9F5000L, R1_END = 0xCBB000L, R2_START = 0x1AD000L, R2_END = 0x464000L;
    public static final int SECTOR = 4096;

    private WatchDials() {}

    /** What INFO says. */
    public static final class Info {
        public final int version, flags, count, active, max, curDial;
        /** No font the watch has loaded has CJK glyphs: the font's header was sent and the watch restarted. */
        public final boolean cjkGone;

        Info(int version, int flags, int count, int active, int max, boolean cjkGone, int curDial) {
            this.version = version;
            this.flags = flags;
            this.count = count;
            this.active = active;
            this.max = max;
            this.cjkGone = cjkGone;
            this.curDial = curDial;
        }

        public boolean on() {
            return flags != 0;
        }
    }

    /** One stored dial. */
    public static final class Entry {
        public final int index;
        public final long addr, size, fingerprint;
        public final String name;

        Entry(int index, long addr, long size, long fingerprint, String name) {
            this.index = index;
            this.addr = addr;
            this.size = size;
            this.fingerprint = fingerprint;
            this.name = name;
        }
    }

    /** A LIST answer: the totals and up to {@link #LIST_PAGE} entries from the asked index. */
    public static final class Page {
        public final int count, active;
        public final List<Entry> entries;

        Page(int count, int active, List<Entry> entries) {
            this.count = count;
            this.active = active;
            this.entries = Collections.unmodifiableList(entries);
        }
    }

    // ------------------------------------------------------------------ queries

    public static byte[] info() {
        return new byte[] {CMD_INFO};
    }

    public static byte[] list(int start) {
        return new byte[] {CMD_LIST, (byte) start};
    }

    public static byte[] alloc(long size) {
        return new byte[] {CMD_ALLOC, (byte) (size >> 24), (byte) (size >> 16), (byte) (size >> 8), (byte) size};
    }

    /** COMMIT the dial just sent to {@code addr}, listed under {@code name} (UTF-8, cut to 20 bytes). */
    public static byte[] commit(long addr, long size, String name) {
        byte[] n = cut(name);
        byte[] q = new byte[9 + n.length];
        q[0] = CMD_COMMIT;
        be32(q, 1, addr);
        be32(q, 5, size);
        System.arraycopy(n, 0, q, 9, n.length);
        return q;
    }

    public static byte[] remove(int index) {
        return new byte[] {CMD_REMOVE, (byte) index, (byte) CONFIRM};
    }

    /** The new order: entry k becomes the old entry {@code order[k]}; every old entry once. */
    public static byte[] order(int[] order) {
        byte[] q = new byte[2 + order.length];
        q[0] = CMD_ORDER;
        q[1] = (byte) order.length;
        boolean[] seen = new boolean[order.length];
        for (int k = 0; k < order.length; k++) {
            int o = order[k];
            if (o < 0 || o >= order.length || seen[o]) throw new IllegalArgumentException("not a permutation");
            seen[o] = true;
            q[2 + k] = (byte) o;
        }
        return q;
    }

    public static byte[] select(int index) {
        return new byte[] {CMD_SELECT, (byte) index};
    }

    public static byte[] enable(int flags) {
        return new byte[] {CMD_ENABLE, (byte) flags, (byte) CONFIRM};
    }

    /** The next 07F7 file is the font's header sector ({@link #fontWithoutCjk}). */
    public static byte[] font() {
        return new byte[] {CMD_FONT, (byte) CONFIRM};
    }

    // ------------------------------------------------------------------ answers

    /** INFO's answer, or {@code null} (no answer: a firmware without the mod). */
    public static Info parseInfo(byte[] p) {
        if (p == null || p.length < 8 || (p[0] & 0xFF) != OK) return null;
        return new Info(u8(p, 1), u8(p, 2), u8(p, 3), u8(p, 4), u8(p, 5), u8(p, 6) != 0, u8(p, 7));
    }

    /** LIST's answer, or {@code null}. */
    public static Page parseList(byte[] p) {
        if (p == null || p.length < 3 || (p[0] & 0xFF) != OK) return null;
        List<Entry> out = new ArrayList<>();
        // index, then the table entry as the watch keeps it: addr, size, fingerprint (little-endian), name
        for (int o = 3; o + 13 + NAME_BYTES <= p.length; o += 13 + NAME_BYTES) {
            out.add(new Entry(u8(p, o), le32(p, o + 1), le32(p, o + 5), le32(p, o + 9), name(p, o + 13)));
        }
        return new Page(u8(p, 1), u8(p, 2), out);
    }

    /** ALLOC's answer: the place, or a negative status. */
    public static long parseAlloc(byte[] p) {
        if (p == null || p.length < 5) return -BAD;
        return (p[0] & 0xFF) == OK ? be32(p, 1) : -(p[0] & 0xFF);
    }

    /**
     * The largest free stretch, in bytes, of the regions the store may use (flags; R2 only once the CJK
     * glyphs are gone), between the stored dials: what one more dial may take at most.
     */
    public static long largestFree(List<Entry> entries, int flags, boolean cjkGone) {
        long best = 0;
        long[][] regions = {{R1_START, R1_END, flags & R1}, {R2_START, R2_END, cjkGone ? flags & R2 : 0}};
        for (long[] r : regions) {
            if (r[2] == 0) continue;
            List<long[]> used = new ArrayList<>();
            for (Entry e : entries) {
                long a = e.addr, b = (e.addr + e.size + SECTOR - 1) / SECTOR * SECTOR;
                if (b > r[0] && a < r[1]) used.add(new long[] {Math.max(a, r[0]), Math.min(b, r[1])});
            }
            used.sort((x, y) -> Long.compare(x[0], y[0]));
            long at = r[0];
            for (long[] u : used) {
                best = Math.max(best, u[0] - at);
                at = Math.max(at, u[1]);
            }
            best = Math.max(best, r[1] - at);
        }
        return best;
    }

    /**
     * The font's header sector (its first 4 KB, as in the watch backup's font) without its CJK sections
     * (code points U+3000..U+9FA2; docs/01: count at +13, 8-byte entries from +40, first code point
     * first); {@code null} if it is not a font header or has no CJK section.
     */
    public static byte[] fontWithoutCjk(byte[] font) {
        if (font == null || font.length < SECTOR || font[0] != 'U' || font[1] != 'F' || font[2] != 'L') return null;
        byte[] h = java.util.Arrays.copyOf(font, SECTOR);
        int n = h[13] & 0xFF;
        if (n == 0 || n > 8) return null;
        int k = 0;
        for (int i = 0; i < n; i++) {
            int first = (h[40 + i * 8] & 0xFF) | (h[41 + i * 8] & 0xFF) << 8;
            if (first >= 0x3000 && first <= 0x9FA2) continue;
            System.arraycopy(h, 40 + i * 8, h, 40 + k * 8, 8);
            k++;
        }
        if (k == n) return null;
        java.util.Arrays.fill(h, 40 + k * 8, 40 + n * 8, (byte) 0xFF);
        h[13] = (byte) k;
        return h;
    }

    // ------------------------------------------------------------------ dials

    /**
     * What identifies a dial on the watch: CRC-32 of its first 4 KB, XOR its size (the mod's
     * fingerprint()), so a dial of the phone's library can be matched with the watch's list.
     */
    public static long fingerprint(byte[] head, long size) {
        java.util.zip.CRC32 c = new java.util.zip.CRC32();
        c.update(head, 0, (int) Math.min(head.length, Math.min(size, 4096)));
        return (c.getValue() ^ size) & 0xFFFFFFFFL;
    }

    public static long fingerprint(File f) throws IOException {
        try (RandomAccessFile r = new RandomAccessFile(f, "r")) {
            byte[] head = new byte[(int) Math.min(4096, r.length())];
            r.readFully(head);
            return fingerprint(head, r.length());
        }
    }

    private static byte[] cut(String name) {
        byte[] b = (name == null ? "" : name).getBytes(StandardCharsets.UTF_8);
        int n = Math.min(b.length, NAME_BYTES);
        // never cut a UTF-8 sequence in half
        while (n > 0 && n < b.length && (b[n] & 0xC0) == 0x80) n--;
        byte[] out = new byte[n];
        System.arraycopy(b, 0, out, 0, n);
        return out;
    }

    private static String name(byte[] p, int o) {
        int n = 0;
        while (n < NAME_BYTES && o + n < p.length && p[o + n] != 0) n++;
        return new String(p, o, n, StandardCharsets.UTF_8);
    }

    private static int u8(byte[] p, int o) {
        return p[o] & 0xFF;
    }

    private static long le32(byte[] p, int o) {
        return (p[o] & 0xFFL) | ((p[o + 1] & 0xFFL) << 8) | ((p[o + 2] & 0xFFL) << 16) | ((p[o + 3] & 0xFFL) << 24);
    }

    private static long be32(byte[] p, int o) {
        return ((p[o] & 0xFFL) << 24) | ((p[o + 1] & 0xFFL) << 16) | ((p[o + 2] & 0xFFL) << 8) | (p[o + 3] & 0xFFL);
    }

    private static void be32(byte[] q, int o, long v) {
        q[o] = (byte) (v >> 24);
        q[o + 1] = (byte) (v >> 16);
        q[o + 2] = (byte) (v >> 8);
        q[o + 3] = (byte) v;
    }
}
