package com.example.dialsender.ble;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;

/**
 * The phone side of the Fogg app store. The golden files come from the Rust tool that the emulator
 * test drives end to end: {@code notas.fapp} (firmware/apps/sdk/build.py) and
 * {@code notas_at_f83000.blob} ({@code jlufw fapp notas.fapp 0xF83000 out.bin}).
 */
public class FoggAppsTest {

    private static byte[] resource(String name) throws Exception {
        try (InputStream in = FoggAppsTest.class.getClassLoader().getResourceAsStream("fapp/" + name)) {
            assertNotNull(name, in);
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[4096];
            int n;
            while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
            return out.toByteArray();
        }
    }

    @Test
    public void crc32MatchesZlib() {
        byte[] d = "123456789".getBytes(StandardCharsets.US_ASCII);
        assertEquals(0xCBF43926, FoggApps.crc32(d, 0, d.length));
    }

    @Test
    public void installBlobIsByteForByteWhatTheRustToolSends() throws Exception {
        FoggApps.Package p = FoggApps.Package.parse(resource("notas.fapp"));
        assertEquals("Notas", p.name());
        assertEquals(1, p.appId);
        assertEquals(8, p.ramSize);
        assertEquals(8192, p.footprint());
        assertArrayEquals(resource("notas_at_f83000.blob"), p.installBlob(0xF83000));
    }

    @Test
    public void installBlobHeader() throws Exception {
        FoggApps.Package p = FoggApps.Package.parse(resource("notas.fapp"));
        byte[] b = p.installBlob(0xF81000);
        ByteBuffer h = ByteBuffer.wrap(b).order(ByteOrder.LITTLE_ENDIAN);
        assertEquals(FoggApps.STATE_PENDING, h.getInt(0));
        assertEquals(FoggApps.HDR_MAGIC, h.getInt(4));
        assertEquals(0xF81000, h.getInt(8));
        assertEquals(p.total(), h.getInt(12));
        assertEquals(FoggApps.crc32(b, 64, b.length - 64), h.getInt(16));
        assertEquals(FoggApps.crc32(b, 4, 56), h.getInt(60));
        // Every relocated word now points into the image as the watch runs it.
        int lo = FoggApps.CPU_WINDOW + 0xF81000 + 64;
        for (int r : p.relocs) {
            int v = h.getInt(64 + r);
            assertTrue(Integer.toHexString(v), v >= lo && v <= lo + p.image.length);
        }
    }

    @Test
    public void parseRejectsWhatIsNotAnApp() throws Exception {
        assertThrows(IllegalArgumentException.class, () -> FoggApps.Package.parse(new byte[10]));
        byte[] d = resource("notas.fapp");
        byte[] cut = java.util.Arrays.copyOf(d, d.length - 1);
        assertThrows(IllegalArgumentException.class, () -> FoggApps.Package.parse(cut));
        byte[] abi = d.clone();
        abi[4] = (byte) (FoggApps.ABI + 1); // newer than this app knows
        assertThrows(IllegalArgumentException.class, () -> FoggApps.Package.parse(abi));
    }

    private static byte[] memReply(long used, long largest, boolean running) {
        ByteBuffer b = ByteBuffer.allocate(35).order(ByteOrder.BIG_ENDIAN);
        b.put((byte) 0).put((byte) 1);
        b.putInt(0xF81000).putInt(0xFE0000).putInt((int) used).putInt((int) largest).putInt(2)
                .putInt(354264).putInt(300000).putInt(FoggApps.RAM_MAX);
        b.put((byte) (running ? 1 : 0));
        return b.array();
    }

    @Test
    public void memoryReportAndValidator() throws Exception {
        assertNull("stock firmware answers empty", FoggApps.Memory.parse(new byte[0]));
        FoggApps.Memory m = FoggApps.Memory.parse(memReply(0x4000, 0x5B000, false));
        assertNotNull(m);
        assertEquals(389120, m.size());
        assertEquals(389120 - 0x4000, m.free());
        assertEquals(2, m.apps);
        assertFalse(m.running);
        FoggApps.Package p = FoggApps.Package.parse(resource("notas.fapp"));
        assertEquals(FoggApps.Refusal.NONE, m.refuse(p));

        FoggApps.Memory full = FoggApps.Memory.parse(memReply(0x5D000, 0x1000, false));
        assertEquals("needs 2 sectors, 1 left", FoggApps.Refusal.SPACE, full.refuse(p));
        FoggApps.Memory busy = FoggApps.Memory.parse(memReply(0, 0x5F000, true));
        assertEquals(FoggApps.Refusal.RUNNING, busy.refuse(p));
    }

    @Test
    public void listAllocAndRequests() {
        ByteBuffer b = ByteBuffer.allocate(2 + FoggApps.ENTRY_LEN).order(ByteOrder.BIG_ENDIAN);
        b.put((byte) 0).put((byte) 1);
        b.putInt(0xF81000).putInt(5404).putInt(8).putInt(1).putShort((short) 3);
        byte[] name = "Notas".getBytes(StandardCharsets.UTF_16LE);
        b.put(name);
        FoggApps.ListPage page = FoggApps.parseList(b.array());
        assertEquals(1, page.total);
        assertEquals(1, page.entries.size());
        FoggApps.Entry e = page.entries.get(0);
        assertEquals(0xF81000, e.addr);
        assertEquals(3, e.version);
        assertEquals("Notas", e.name);

        assertArrayEquals(new int[] { 0, 0xF83000 }, FoggApps.parseAlloc(new byte[] { 0, 0, (byte) 0xF8, 0x30, 0, 0, 0, 0, 0 }));
        assertArrayEquals(new byte[] { 4, 0, (byte) 0xF8, 0x10, 0, (byte) 0xA5 }, FoggApps.removeQuery(0xF81000));
        assertArrayEquals(new byte[] { 2, 6 }, FoggApps.listQuery(6));
    }
}
