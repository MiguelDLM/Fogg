package com.example.dialsender.ble;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.List;

/**
 * Fogg apps: packages ({@code .fapp}, from {@code firmware/apps/sdk/build.py}) and the watch's app store
 * ({@code firmware/mods/app-host}, BLE key {@code 07F4}). Java port of {@code jlufw::fapp}; the formats
 * are described in {@code firmware/apps/README.md}.
 *
 * <p>Install: ask the watch where the app fits ({@link #allocQuery}), relocate the image to that address
 * ({@link Package#installBlob}), send the blob as a {@code 07F4} file. The watch checks the header on the
 * first block and the CRC on the last one before the app shows up.
 */
public final class FoggApps {
    public static final byte KEY = (byte) 0xF4;
    /** The newest app interface; the watch also runs older ones (1: no app data). */
    public static final int ABI = 3;
    public static final int HDR_SIZE = 64;
    public static final int NAME_LEN = 12;
    public static final int STATE_PENDING = 0xFFFFFFFF;
    public static final int HDR_MAGIC = 0x31444846;    // "FHD1"
    public static final int IMAGE_MAGIC = 0x50504146;  // "FAPP"
    public static final int CPU_WINDOW = 0x04000000;
    public static final int RAM_MAX = 0x40000;
    public static final int SECTOR = 0x1000;

    public static final byte CMD_MEM = 1;
    public static final byte CMD_LIST = 2;
    public static final byte CMD_ALLOC = 3;
    public static final byte CMD_REMOVE = 4;
    /** ABI 2: the app's data follows as a 07F4 file ({@link #dataBlob}). */
    public static final byte CMD_DATA = 5;
    public static final byte REMOVE_CONFIRM = (byte) 0xA5;
    public static final int ENTRY_LEN = 18 + 2 * NAME_LEN;

    /** Status codes of the watch's answers (io_read). */
    public static final int ST_OK = 0, ST_UNKNOWN = 1, ST_NO_SPACE = 3, ST_TOO_MUCH_RAM = 4,
            ST_NOT_FOUND = 5, ST_RUNNING = 6, ST_BAD = 7;

    private FoggApps() {}

    /** CRC-32 (IEEE, as zlib), as the watch computes it. */
    public static int crc32(byte[] d, int off, int len) {
        int c = ~0;
        for (int i = off; i < off + len; i++) {
            c ^= d[i] & 0xFF;
            for (int k = 0; k < 8; k++) {
                c = (c & 1) != 0 ? (c >>> 1) ^ 0xEDB88320 : c >>> 1;
            }
        }
        return ~c;
    }

    static int roundSector(long n) {
        return (int) ((n + SECTOR - 1) & ~(long) (SECTOR - 1));
    }

    private static String nameOf(char[] units) {
        int n = 0;
        while (n < units.length && units[n] != 0) n++;
        return new String(units, 0, n);
    }

    // ------------------------------------------------------------------ package

    public static final class Package {
        public final int abi;
        public final int version;
        public final int appId;
        public final int ramSize;
        public final char[] name;
        public final int[] relocs;
        /** Linked at 0. */
        public final byte[] image;

        /** Bytes reserved after the image for the app's data (ABI 2; whole sectors, 0: none). */
        public final int dataSize;

        Package(int abi, int version, int appId, int ramSize, char[] name, int[] relocs, byte[] image, int dataSize) {
            this.abi = abi;
            this.dataSize = dataSize;
            this.version = version;
            this.appId = appId;
            this.ramSize = ramSize;
            this.name = name;
            this.relocs = relocs;
            this.image = image;
        }

        /** @throws IllegalArgumentException with a message for the user when this is not an app for this watch. */
        public static Package parse(byte[] d) {
            if (d == null || d.length < 64 || d[0] != 'F' || d[1] != 'P' || d[2] != 'K' || d[3] != '1') {
                throw new IllegalArgumentException("not a Fogg app package (.fapp)");
            }
            ByteBuffer b = ByteBuffer.wrap(d).order(ByteOrder.LITTLE_ENDIAN);
            int abi = b.getShort(4) & 0xFFFF;
            int version = b.getShort(6) & 0xFFFF;
            int appId = b.getInt(8);
            int ram = b.getInt(12);
            long len = b.getInt(16) & 0xFFFFFFFFL;
            long n = b.getInt(20) & 0xFFFFFFFFL;
            char[] name = new char[NAME_LEN];
            for (int i = 0; i < NAME_LEN; i++) {
                name[i] = (char) (b.getShort(24 + 2 * i) & 0xFFFF);
            }
            long start = 64 + 4 * n;
            if (start + len != d.length) {
                throw new IllegalArgumentException("truncated package: " + d.length + " B, expected " + (start + len));
            }
            int dataSize = b.getInt(48);
            if (abi < 1 || abi > ABI) {
                throw new IllegalArgumentException("app interface " + abi + "; this app knows up to " + ABI);
            }
            if (dataSize < 0 || dataSize % SECTOR != 0 || (abi < 2 && dataSize != 0)) {
                throw new IllegalArgumentException("invalid data area: " + dataSize + " B");
            }
            if (ram < 0 || ram > RAM_MAX) {
                throw new IllegalArgumentException("asks for " + (ram & 0xFFFFFFFFL) + " B of RAM; the limit is " + RAM_MAX);
            }
            int[] relocs = new int[(int) n];
            for (int i = 0; i < n; i++) {
                relocs[i] = b.getInt(64 + 4 * i);
            }
            byte[] image = new byte[(int) len];
            System.arraycopy(d, (int) start, image, 0, (int) len);
            ByteBuffer im = ByteBuffer.wrap(image).order(ByteOrder.LITTLE_ENDIAN);
            if (image.length < 32 || im.getInt(0) != IMAGE_MAGIC || im.getInt(8) != ram) {
                throw new IllegalArgumentException("the image does not start with a valid fapp_t");
            }
            for (int r : relocs) {
                if (r < 0 || r % 2 != 0 || r + 4 > image.length) {
                    throw new IllegalArgumentException("relocation outside the image");
                }
            }
            return new Package(abi, version, appId, ram, name, relocs, image, dataSize);
        }

        public String name() {
            return nameOf(name);
        }

        /** Bytes the app takes in the store: header + image. */
        public int total() {
            return HDR_SIZE + image.length;
        }

        /** What it takes in the store: whole sectors for header + image, then its data area (the ALLOC size). */
        public int footprint() {
            return roundSector(total()) + dataSize;
        }

        /**
         * What goes over {@code 07F4} to install at {@code addr} (external flash): the store header in state
         * PENDING, then the image relocated to the CPU address it will run at.
         */
        public byte[] installBlob(int addr) {
            int base = CPU_WINDOW + addr + HDR_SIZE;
            byte[] img = image.clone();
            ByteBuffer ib = ByteBuffer.wrap(img).order(ByteOrder.LITTLE_ENDIAN);
            for (int r : relocs) {
                ib.putInt(r, ib.getInt(r) + base);
            }
            ByteBuffer h = ByteBuffer.allocate(HDR_SIZE + img.length).order(ByteOrder.LITTLE_ENDIAN);
            h.putInt(STATE_PENDING);
            h.putInt(HDR_MAGIC);
            h.putInt(addr);
            h.putInt(total());
            h.putInt(crc32(img, 0, img.length));
            h.putInt(ramSize);
            h.putInt(appId);
            h.putShort((short) version);
            h.putShort((short) abi);
            for (char c : name) {
                h.putShort((short) c);
            }
            h.putInt(dataSize);
            byte[] out = h.array();
            h.putInt(crc32(out, 4, 56));
            h.put(img);
            return out;
        }
    }

    // ------------------------------------------------------------------ the store

    /** Why a package cannot be installed now; {@link #NONE} when it can. */
    public enum Refusal { NONE, RUNNING, ABI, RAM, SPACE }

    /** The store and memory as the watch reports them ({@code CMD_MEM}). */
    public static final class Memory {
        public final int abi;
        public final long storeStart, storeEnd, used, largest, apps, psramFree, psramMin, ramMax;
        public final boolean running;

        Memory(int abi, long storeStart, long storeEnd, long used, long largest, long apps,
               long psramFree, long psramMin, long ramMax, boolean running) {
            this.abi = abi;
            this.storeStart = storeStart;
            this.storeEnd = storeEnd;
            this.used = used;
            this.largest = largest;
            this.apps = apps;
            this.psramFree = psramFree;
            this.psramMin = psramMin;
            this.ramMax = ramMax;
            this.running = running;
        }

        /** {@code null} when the watch does not carry the app-host mod (stock firmware answers empty). */
        public static Memory parse(byte[] d) {
            if (d == null || d.length < 35 || d[0] != ST_OK) return null;
            ByteBuffer b = ByteBuffer.wrap(d).order(ByteOrder.BIG_ENDIAN);
            return new Memory(d[1] & 0xFF, u32(b, 2), u32(b, 6), u32(b, 10), u32(b, 14), u32(b, 18),
                    u32(b, 22), u32(b, 26), u32(b, 30), d[34] != 0);
        }

        public long size() {
            return storeEnd - storeStart;
        }

        public long free() {
            return size() - used;
        }

        /** The validator: the same checks the watch makes, before anything is sent. */
        public Refusal refuse(Package p) {
            if (running) return Refusal.RUNNING;
            if (p.abi > abi) return Refusal.ABI;
            if ((p.ramSize & 0xFFFFFFFFL) > ramMax) return Refusal.RAM;
            if (p.footprint() > largest) return Refusal.SPACE;
            return Refusal.NONE;
        }
    }

    /** One installed app ({@code CMD_LIST}). */
    public static final class Entry {
        public final int addr, total, ramSize, appId, version;
        public final String name;

        Entry(int addr, int total, int ramSize, int appId, int version, String name) {
            this.addr = addr;
            this.total = total;
            this.ramSize = ramSize;
            this.appId = appId;
            this.version = version;
            this.name = name;
        }
    }

    /** A {@code CMD_LIST} page. */
    public static final class ListPage {
        public final int total;
        public final List<Entry> entries;

        ListPage(int total, List<Entry> entries) {
            this.total = total;
            this.entries = entries;
        }
    }

    public static ListPage parseList(byte[] d) {
        if (d == null || d.length < 2 || d[0] != ST_OK) return null;
        ByteBuffer b = ByteBuffer.wrap(d).order(ByteOrder.BIG_ENDIAN);
        List<Entry> out = new ArrayList<>();
        for (int o = 2; o + ENTRY_LEN <= d.length; o += ENTRY_LEN) {
            char[] units = new char[NAME_LEN];
            for (int i = 0; i < NAME_LEN; i++) {
                units[i] = (char) ((d[o + 18 + 2 * i] & 0xFF) | (d[o + 19 + 2 * i] & 0xFF) << 8);
            }
            out.add(new Entry(b.getInt(o), b.getInt(o + 4), b.getInt(o + 8), b.getInt(o + 12),
                    b.getShort(o + 16) & 0xFFFF, nameOf(units)));
        }
        return new ListPage(d[1] & 0xFF, out);
    }

    private static long u32(ByteBuffer b, int o) {
        return b.getInt(o) & 0xFFFFFFFFL;
    }

    // ------------------------------------------------------------------ requests (07F4 op 0x10 data)

    public static byte[] memQuery() {
        return new byte[] { CMD_MEM };
    }

    public static byte[] listQuery(int first) {
        return new byte[] { CMD_LIST, (byte) first };
    }

    public static byte[] allocQuery(Package p) {
        return ByteBuffer.allocate(9).order(ByteOrder.BIG_ENDIAN).put(CMD_ALLOC).putInt(p.footprint()).putInt(p.ramSize).array();
    }

    public static byte[] removeQuery(int addr) {
        return ByteBuffer.allocate(6).order(ByteOrder.BIG_ENDIAN).put(CMD_REMOVE).putInt(addr).put(REMOVE_CONFIRM).array();
    }

    /** {@code CMD_DATA}: the app at {@code addr} will receive a 07F4 file of {@code blobLen} bytes. */
    public static byte[] dataQuery(int addr, int blobLen) {
        return ByteBuffer.allocate(9).order(ByteOrder.BIG_ENDIAN).put(CMD_DATA).putInt(addr).putInt(blobLen).array();
    }

    /** The 07F4 file with an app's data: its length (u32 LE), then the bytes. */
    public static byte[] dataBlob(byte[] data) {
        ByteBuffer b = ByteBuffer.allocate(4 + data.length).order(ByteOrder.LITTLE_ENDIAN);
        b.putInt(data.length).put(data);
        return b.array();
    }

    /** {@code CMD_ALLOC} answer: {status, address}; {@code null} if malformed. */
    public static int[] parseAlloc(byte[] d) {
        if (d == null || d.length < 5) return null;
        return new int[] { d[0] & 0xFF, ByteBuffer.wrap(d, 1, 4).order(ByteOrder.BIG_ENDIAN).getInt() };
    }
}
