package com.example.dialsender.ble;

import java.io.ByteArrayOutputStream;
import java.util.ArrayList;
import java.util.List;

/**
 * Custom firmware capability discovery (0x07FE) and external-flash image encoding (0x07F1).
 *
 * <p>Stock firmware returns an empty payload for {@code 07FE op 0x10}. A Fogg custom firmware
 * responds with a 17-byte descriptor (format 1), or 21 bytes (format 2, since Fogg 1.0.0):
 * <pre>
 *   0..4   "FOGG" (0x46 0x4F 0x47 0x47)
 *   4      format (u8, >= 1)
 *   5..9   caps_mask (u32 BE)
 *   9..11  max_w (u16 BE)
 *   11..13 max_h (u16 BE)
 *   13..17 max_bytes (u32 BE)
 *   17..20 Fogg version major, minor, patch (u8 each)      [format 2]
 *   20     variant code (firmware/patches/make.py; 0 = hand-built)   [format 2]
 * </pre>
 *
 * <p>Images sent via {@code 07F1} use the {@code IMG1} container:
 * <pre>
 *   0..4   "IMG1"
 *   4..6   width (u16 LE)
 *   6..8   height (u16 LE)
 *   8..12  kind_size (u32 LE) = 0x11 | (blob.length << 8)   [RGB565-RLE]
 *   12..16 reserved (0u32)
 *   16..   RGB565-RLE row table (h * 4 bytes) + RLE scanlines
 * </pre>
 */
public final class WatchCustomCaps {
    public static final byte CMD_IO = 0x07;
    public static final byte KEY_CUSTOM_CAPS = (byte) 0xFE;
    public static final byte KEY_CUSTOM_IMAGE = (byte) 0xF1;

    public static final int CAP_MEM_READ = 1 << 0;
    public static final int CAP_EXT_IMAGE = 1 << 1;
    public static final int CAP_SECOND_TZ = 1 << 2;
    public static final int CAP_MY_QR = 1 << 3;

    public static final int KIND_RGB565_RLE = 0x11;
    public static final int DEFAULT_MAX_BYTES = 512 * 1024;

    private WatchCustomCaps() {}

    public static final class Caps {
        public final int version;
        public final int mask;
        public final int maxW;
        public final int maxH;
        public final int maxBytes;
        /** Fogg version (major, minor, patch) and variant code; -1 when the firmware does not say (format 1). */
        public final int foggMajor, foggMinor, foggPatch, foggVariant;

        public Caps(int version, int mask, int maxW, int maxH, int maxBytes) {
            this(version, mask, maxW, maxH, maxBytes, -1, -1, -1, -1);
        }

        public Caps(int version, int mask, int maxW, int maxH, int maxBytes,
                    int foggMajor, int foggMinor, int foggPatch, int foggVariant) {
            this.version = version;
            this.mask = mask;
            this.maxW = maxW;
            this.maxH = maxH;
            this.maxBytes = maxBytes;
            this.foggMajor = foggMajor;
            this.foggMinor = foggMinor;
            this.foggPatch = foggPatch;
            this.foggVariant = foggVariant;
        }

        /** The same capabilities with more bits in the mask (keeps the version). */
        public Caps withMask(int extra) {
            return new Caps(version, mask | extra, maxW, maxH, maxBytes, foggMajor, foggMinor, foggPatch, foggVariant);
        }

        /** "1.0.0", or {@code null} for a firmware older than numbered versions or built by hand. */
        public String foggVersion() {
            if (foggMajor < 0 || isDevBuild()) return null;
            return foggMajor + "." + foggMinor + "." + foggPatch;
        }

        /** Built by hand (jlufw mod build without make.py): version 0.0.0, variant 0. */
        public boolean isDevBuild() {
            return foggVariant == 0;
        }

        public boolean hasMemRead() {
            return (mask & CAP_MEM_READ) != 0;
        }

        public boolean hasExtImage() {
            return (mask & CAP_EXT_IMAGE) != 0;
        }

        public String describe() {
            List<String> parts = new ArrayList<>();
            if (hasMemRead()) parts.add("mem-read");
            if (hasExtImage()) parts.add("ext-image");
            if ((mask & CAP_SECOND_TZ) != 0) parts.add("second-tz");
            if ((mask & CAP_MY_QR) != 0) parts.add("my-qr");
            return parts.isEmpty()
                    ? String.format("0x%08X", mask)
                    : String.join(", ", parts);
        }
    }

    /**
     * Parses the payload of a {@code 07FE} read reply.
     * Returns {@code null} for stock firmware (empty or non-FOGG payload).
     */
    public static Caps parse(byte[] body) {
        if (body == null || body.length < 17) return null;
        if (body[0] != 'F' || body[1] != 'O' || body[2] != 'G' || body[3] != 'G') return null;
        int version = body[4] & 0xFF;
        if (version < 1) return null;
        int mask = readU32Be(body, 5);
        int maxW = readU16Be(body, 9);
        int maxH = readU16Be(body, 11);
        int maxBytes = readU32Be(body, 13);
        if (version >= 2 && body.length >= 21) {
            return new Caps(version, mask, maxW, maxH, maxBytes,
                    body[17] & 0xFF, body[18] & 0xFF, body[19] & 0xFF, body[20] & 0xFF);
        }
        return new Caps(version, mask, maxW, maxH, maxBytes);
    }

    /**
     * Encodes an ARGB_8888 pixel buffer into the {@code IMG1} + {@code RGB565-RLE} format
     * expected by the {@code static-image} firmware mod over BLE key {@code 07F1}.
     *
     * <p>Matches {@code jlufw::uipack::encode(..., Kind::Rgb565Rle)} bit-for-bit.
     */
    public static byte[] encodeImg1Rgb565Rle(int w, int h, int[] argbPixels, int maxBytes) {
        if (w <= 0 || h <= 0 || argbPixels == null || argbPixels.length != w * h) {
            throw new IllegalArgumentException("Invalid image dimensions or pixel buffer");
        }
        int[] rgb565 = new int[w * h];
        for (int i = 0; i < argbPixels.length; i++) {
            int p = argbPixels[i];
            int a = (p >>> 24) & 0xFF;
            int r = ((p >>> 16) & 0xFF) * a / 255;
            int g = ((p >>> 8) & 0xFF) * a / 255;
            int b = (p & 0xFF) * a / 255;
            rgb565[i] = ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3);
        }

        byte[] a = encodeRle(rgb565, w, h, 3);
        byte[] b = encodeRle(rgb565, w, h, 2);
        byte[] blob = (b.length < a.length) ? b : a;

        int total = 16 + blob.length;
        if (maxBytes > 0 && total > maxBytes) {
            throw new IllegalArgumentException(
                    "Encoded image (" + total + " B) exceeds limit (" + maxBytes + " B)");
        }

        byte[] out = new byte[total];
        out[0] = 'I';
        out[1] = 'M';
        out[2] = 'G';
        out[3] = '1';
        writeU16Le(out, 4, w);
        writeU16Le(out, 6, h);
        writeU32Le(out, 8, KIND_RGB565_RLE | (blob.length << 8));
        writeU32Le(out, 12, 0);
        System.arraycopy(blob, 0, out, 16, blob.length);
        return out;
    }

    private static byte[] encodeRle(int[] px, int w, int h, int minRun) {
        ByteArrayOutputStream out = new ByteArrayOutputStream(h * 4 + w * h);
        byte[] table = new byte[h * 4];
        out.write(table, 0, table.length);

        for (int y = 0; y < h; y++) {
            int rowStart = y * w;
            int off = out.size();
            encodeRow(px, rowStart, w, minRun, out);
            int len = out.size() - off;
            if (off >= (1 << 21) || len >= (1 << 11)) {
                throw new IllegalArgumentException("Image too large for RLE row table");
            }
            int entry = (off & 0xFFFF) | ((off >>> 16) << 16) | (len << 21);
            writeU32Le(table, y * 4, entry);
        }

        byte[] blob = out.toByteArray();
        System.arraycopy(table, 0, blob, 0, table.length);
        return blob;
    }

    private static void encodeRow(int[] px, int rowStart, int w, int minRun, ByteArrayOutputStream out) {
        int i = 0;
        while (i < w) {
            int run = runLength(px, rowStart, w, i);
            if (run >= minRun) {
                int v = px[rowStart + i];
                out.write(0x80 | run);
                out.write((v >>> 8) & 0xFF);
                out.write(v & 0xFF);
                i += run;
            } else {
                int s = i;
                while (i < w && (i - s) < 127 && runLength(px, rowStart, w, i) < minRun) {
                    i++;
                }
                out.write(i - s);
                for (int j = s; j < i; j++) {
                    int v = px[rowStart + j];
                    out.write((v >>> 8) & 0xFF);
                    out.write(v & 0xFF);
                }
            }
        }
    }

    private static int runLength(int[] px, int rowStart, int w, int i) {
        int first = px[rowStart + i];
        int r = 1;
        while (i + r < w && r < 127 && px[rowStart + i + r] == first) {
            r++;
        }
        return r;
    }

    private static int readU16Be(byte[] b, int o) {
        return ((b[o] & 0xFF) << 8) | (b[o + 1] & 0xFF);
    }

    private static int readU32Be(byte[] b, int o) {
        return ((b[o] & 0xFF) << 24)
                | ((b[o + 1] & 0xFF) << 16)
                | ((b[o + 2] & 0xFF) << 8)
                | (b[o + 3] & 0xFF);
    }

    private static void writeU16Le(byte[] b, int o, int v) {
        b[o] = (byte) (v & 0xFF);
        b[o + 1] = (byte) ((v >>> 8) & 0xFF);
    }

    private static void writeU32Le(byte[] b, int o, int v) {
        b[o] = (byte) (v & 0xFF);
        b[o + 1] = (byte) ((v >>> 8) & 0xFF);
        b[o + 2] = (byte) ((v >>> 16) & 0xFF);
        b[o + 3] = (byte) ((v >>> 24) & 0xFF);
    }
}
