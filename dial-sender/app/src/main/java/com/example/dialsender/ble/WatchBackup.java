package com.example.dialsender.ble;

import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;

/**
 * The backup of the two packs that live only in the watch's external flash: the font ({@code UFL}) and the
 * UI pack ({@code UI\0}). The manufacturer's server has the firmware but not these for the Thunder
 * (docs/protocols/06-OTA-FIRMWARE.md §13), so this copy is the only way to put them back (0703 / 0705)
 * and it must exist, verified, before anything that frees flash is offered.
 *
 * <p>Read through the {@code mem-read} mod (key 07F0, op 0x10): region u8, address u32 BE, length u16 BE,
 * at most {@link #CHUNK} bytes. The answer echoes the request after a status byte, then the bytes
 * (firmware/mods/mem-read/main.c). Each pack's length comes from its own header.
 *
 * <p>Verified before it counts: the UI pack by the CRC-16 in its header (over everything after byte
 * {@code 0x40}); the font, which carries no checksum, by its structure and by a second full read that must
 * give the same bytes. On top, every frame is checked against its own CRC by {@link BleManager}.
 */
public final class WatchBackup {
    public static final byte KEY = (byte) 0xF0;
    public static final int REGION_EXT = 0;
    public static final int CHUNK = 1000;
    public static final int HEAD = 64;
    /** The only model whose addresses are known (the patches exist only for it). */
    public static final String THUNDER_FLAG = "G6_NEW_Kronos_Thunder";
    public static final String MANIFEST = "backup.json";

    private WatchBackup() {}

    /** One pack: where it starts and the address it may not reach (the next known area). */
    public enum Part {
        /** {@code 0x12D000}; the custom-dial slot starts at {@code 0x4A4000} (doc 01 §2). */
        FONT("font", "font.bin", 0x12D000, 0x4A4000),
        /** {@code 0x594000}; the app store starts at {@code 0xF81000}. */
        UI_PACK("ui_pack", "ui_pack.bin", 0x594000, 0xF81000);

        public final String id;
        public final String file;
        public final int addr;
        public final int limit;

        Part(String id, String file, int addr, int limit) {
            this.id = id;
            this.file = file;
            this.addr = addr;
            this.limit = limit;
        }
    }

    public static boolean supported(String flag) {
        return THUNDER_FLAG.equals(flag);
    }

    // ------------------------------------------------------------------ the 07F0 request and answer

    public static byte[] query(int region, int addr, int len) {
        return new byte[] { (byte) region, (byte) (addr >>> 24), (byte) (addr >>> 16), (byte) (addr >>> 8),
                (byte) addr, (byte) (len >>> 8), (byte) len };
    }

    /** The bytes of an answer to {@link #query}; anything else is an {@link IOException}. */
    public static byte[] parseReply(byte[] p, int region, int addr, int len) throws IOException {
        if (p == null) throw new IOException("no answer");
        if (p.length < 8) throw new Fatal("the watch does not have mem-read");
        int status = p[0] & 0xFF;
        if (status == 1) throw new Fatal("unknown memory region");
        if (status != 0) throw new Fatal(String.format("0x%X+%d is outside what mem-read reads", addr, len));
        byte[] q = query(region, addr, len);
        for (int i = 0; i < 7; i++) {
            if (p[1 + i] != q[i]) throw new IOException("answer to another request");
        }
        if (p.length - 8 != len) throw new IOException("answer of " + (p.length - 8) + " B, asked " + len);
        byte[] d = new byte[len];
        System.arraycopy(p, 8, d, 0, len);
        return d;
    }

    /** An error that retrying will not fix. */
    public static final class Fatal extends IOException {
        public Fatal(String m) {
            super(m);
        }
    }

    // ------------------------------------------------------------------ the packs' own headers

    /** The pack's length from its first {@link #HEAD} bytes, checked against where it may end. */
    public static int declaredLength(Part part, byte[] head) throws Fatal {
        if (head == null || head.length < HEAD) throw new Fatal("short header");
        int len;
        if (part == Part.FONT) {
            if (head[0] != 'U' || head[1] != 'F' || head[2] != 'L') throw new Fatal("no font (UFL) at 0x12D000");
            len = u32(head, 4);
        } else {
            if (head[0] != 'U' || head[1] != 'I' || head[2] != 0) throw new Fatal("no UI pack at 0x594000");
            len = u32(head, 0x38);
        }
        if (len <= HEAD || (long) part.addr + (len & 0xFFFFFFFFL) > part.limit) {
            throw new Fatal(part.id + ": implausible length " + (len & 0xFFFFFFFFL));
        }
        return len;
    }

    /** {@code null} when the pack is whole, or why it is not. */
    public static String verify(Part part, byte[] d) {
        try {
            if (d == null || d.length != declaredLength(part, d)) return part.id + ": length differs from its header";
        } catch (Fatal e) {
            return e.getMessage();
        }
        if (part == Part.UI_PACK) {
            long declared = u32(d, 0x3C) & 0xFFFFFFFFL;
            int crc = crc16(d, 0x40, d.length);
            return declared == crc ? null : String.format("UI pack: CRC %04X, header says %04X", crc, declared);
        }
        // Font: header 40 B, then the section table (first, last code point u16, offset of a u32 per code
        // point table of absolute glyph offsets) (doc 01, "Font pack").
        int hdr = u32(d, 8), n = d[13] & 0xFF;
        if (hdr < 40 || n == 0 || n > 16 || hdr + n * 8L > d.length) return "font: bad section table";
        for (int i = 0; i < n; i++) {
            int o = hdr + i * 8;
            int first = u16(d, o), last = u16(d, o + 2), table = u32(d, o + 4);
            long tableEnd = (table & 0xFFFFFFFFL) + 4L * (last - first + 1);
            if (last < first || tableEnd > d.length) return "font: section " + i + " outside the pack";
            for (int c = 0; c <= last - first; c++) {
                long g = u32(d, table + 4 * c) & 0xFFFFFFFFL;
                if (g >= d.length) return String.format("font: glyph U+%04X outside the pack", first + c);
            }
        }
        return null;
    }

    // ------------------------------------------------------------------ what is kept on the phone

    /** Per model: the packs are the same on every watch of a model and firmware. */
    public static File dir(File filesDir, String flag) {
        return new File(new File(filesDir, "watch_backup"), flag.replaceAll("[^A-Za-z0-9_.-]", "_"));
    }

    public static File partial(File dir, Part p) {
        return new File(dir, p.file + ".part");
    }

    /** The finished backup, or {@code null}. */
    public static final class Status {
        public final long time;
        public final long[] sizes = new long[Part.values().length];

        Status(long time) {
            this.time = time;
        }

        public long total() {
            long t = 0;
            for (long s : sizes) t += s;
            return t;
        }
    }

    /** Fast check: the manifest and both files of the sizes it records. */
    public static Status status(File dir) {
        try {
            JSONObject m = new JSONObject(readText(new File(dir, MANIFEST)));
            Status s = new Status(m.getLong("time"));
            for (Part p : Part.values()) {
                long len = m.getJSONObject("parts").getJSONObject(p.id).getLong("len");
                if (new File(dir, p.file).length() != len) return null;
                s.sizes[p.ordinal()] = len;
            }
            return s;
        } catch (Exception e) {
            return null;
        }
    }

    /** Full check: every file hashes to what the manifest says and still passes {@link #verify}. */
    public static String check(File dir) {
        try {
            JSONObject m = new JSONObject(readText(new File(dir, MANIFEST)));
            for (Part p : Part.values()) {
                byte[] d = readFile(new File(dir, p.file));
                JSONObject e = m.getJSONObject("parts").getJSONObject(p.id);
                if (!FoggPatch.hex(FoggPatch.sha256(d)).equals(e.getString("sha256"))) return p.id + ": changed on the phone";
                String why = verify(p, d);
                if (why != null) return why;
            }
            return null;
        } catch (Exception e) {
            return "no backup";
        }
    }

    static void writeManifest(File dir, String flag, long time) throws Exception {
        JSONObject parts = new JSONObject();
        for (Part p : Part.values()) {
            byte[] d = readFile(new File(dir, p.file));
            parts.put(p.id, new JSONObject().put("addr", p.addr).put("len", d.length)
                    .put("sha256", FoggPatch.hex(FoggPatch.sha256(d))));
        }
        JSONObject m = new JSONObject().put("version", 1).put("flag", flag).put("time", time).put("parts", parts);
        File tmp = new File(dir, MANIFEST + ".tmp");
        try (FileOutputStream out = new FileOutputStream(tmp)) {
            out.write(m.toString(2).getBytes(StandardCharsets.UTF_8));
            out.getFD().sync();
        }
        if (!tmp.renameTo(new File(dir, MANIFEST))) throw new IOException("cannot write the manifest");
    }

    // ------------------------------------------------------------------ helpers

    private static final int[] CRC_TABLE = new int[256];

    static {
        for (int i = 0; i < 256; i++) {
            int c = i << 8;
            for (int k = 0; k < 8; k++) c = (c & 0x8000) != 0 ? (c << 1) ^ 0x1021 : c << 1;
            CRC_TABLE[i] = c & 0xFFFF;
        }
    }

    /** CRC-16/XMODEM, as {@code jlufw::crc::crc16(d, 0)}. */
    public static int crc16(byte[] d, int from, int to) {
        int c = 0;
        for (int i = from; i < to; i++) c = ((c << 8) ^ CRC_TABLE[((c >>> 8) ^ d[i]) & 0xFF]) & 0xFFFF;
        return c;
    }

    static int u16(byte[] b, int o) {
        return (b[o] & 0xFF) | (b[o + 1] & 0xFF) << 8;
    }

    static int u32(byte[] b, int o) {
        return (b[o] & 0xFF) | (b[o + 1] & 0xFF) << 8 | (b[o + 2] & 0xFF) << 16 | (b[o + 3] & 0xFF) << 24;
    }

    public static byte[] readFile(File f) throws IOException {
        long n = f.length();
        if (n > 64L * 1024 * 1024) throw new IOException("too big");
        byte[] d = new byte[(int) n];
        try (InputStream in = new FileInputStream(f)) {
            int o = 0;
            while (o < d.length) {
                int r = in.read(d, o, d.length - o);
                if (r < 0) throw new IOException("short read");
                o += r;
            }
        }
        return d;
    }

    private static String readText(File f) throws IOException {
        return new String(readFile(f), StandardCharsets.UTF_8);
    }

    static MessageDigest sha() {
        try {
            return MessageDigest.getInstance("SHA-256");
        } catch (Exception e) {
            throw new IllegalStateException(e);
        }
    }
}
