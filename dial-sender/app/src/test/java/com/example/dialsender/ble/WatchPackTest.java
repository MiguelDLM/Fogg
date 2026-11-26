package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import org.junit.Test;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/** The checks of the V006 firmware: 0x602E1EE (GPS), 0x6037F98 (UI), 0x6055242 (sizes). */
public class WatchPackTest {
    private static byte[] gps(int total, int boot, int length) {
        return ByteBuffer.allocate(length).order(ByteOrder.LITTLE_ENDIAN).putInt(total).putInt(boot).putInt(8).array();
    }

    private static byte[] ui(String version, String build) {
        byte[] f = new byte[200];
        f[0] = 'U';
        f[1] = 'I';
        System.arraycopy(version.getBytes(), 0, f, 0x13, 5);
        System.arraycopy(build.getBytes(), 0, f, 0x18, 15);
        return f;
    }

    @Test
    public void gpsFirmware() {
        // The published 0.0.8: 219848 + 16 bytes of header, boot loader of 16068
        assertNull(WatchPack.problem(WatchPack.GPS, gps(219848, 16068, 219864)));
        assertEquals(WatchPack.Problem.NOT_A_PACK, WatchPack.problem(WatchPack.GPS, gps(219848, 16068, 200000)));
        assertEquals(WatchPack.Problem.NOT_A_PACK, WatchPack.problem(WatchPack.GPS, gps(100, 100, 116)));
        assertEquals(WatchPack.Problem.TOO_BIG, WatchPack.problem(WatchPack.GPS, new byte[352257]));
        assertEquals("0.0.8", WatchPack.gpsVersion(new byte[] { 0, 0, 8 }));
        assertEquals("", WatchPack.gpsVersion(new byte[] { -1, -1, -1 }));
    }

    @Test
    public void uiPack() {
        assertNull(WatchPack.problem(WatchPack.UI, ui("0.0.1", "20240330_172129")));
        assertEquals(WatchPack.Problem.OTHER_BUILD, WatchPack.problem(WatchPack.UI, ui("0.0.2", "20241227_102056")));
        assertEquals(WatchPack.Problem.NOT_A_PACK, WatchPack.problem(WatchPack.UI, new byte[200]));
    }
}
