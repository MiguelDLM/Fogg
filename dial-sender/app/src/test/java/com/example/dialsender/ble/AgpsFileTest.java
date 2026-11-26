package com.example.dialsender.ble;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import org.junit.Test;

import java.nio.ByteBuffer;

/** Layout read from the firmware (0x602CCF8) and from a file of 2026-11-25. */
public class AgpsFileTest {
    private static final int START = 1479643200;        // 2026-11-25 12:00, GPS seconds
    private static final long NOW = 1479643200L + 315964800L;

    private static byte[] file() {
        ByteBuffer b = ByteBuffer.allocate(24 + 2 * (5 + 20));
        b.position(24);
        for (int[] c : new int[][] { { 0, START }, { 3, (int) (NOW - 1136073600L) } }) {
            b.put((byte) 0x13).putInt(20);
            b.put((byte) 1).put((byte) c[0]).putInt(c[1]).put((byte) 28).put((byte) 6);
            b.position(b.position() + 12);
        }
        return b.array();
    }

    @Test
    public void acceptsSevenDaysFromItsStart() {
        assertEquals(NOW + 7 * 86400, AgpsFile.validUntil(file(), NOW));
        assertEquals(NOW + 7 * 86400, AgpsFile.validUntil(file(), NOW + 7 * 86400 - 1));
        assertEquals(0, AgpsFile.validUntil(file(), NOW + 7 * 86400));
        assertEquals(0, AgpsFile.validUntil(file(), NOW - 1));
    }

    @Test
    public void refusesWhatTheWatchWouldNotUnderstand() {
        byte[] cut = java.util.Arrays.copyOf(file(), file().length - 1);
        assertEquals(0, AgpsFile.validUntil(cut, NOW));
        assertEquals(0, AgpsFile.validUntil(new byte[1000], NOW));
        assertEquals(0, AgpsFile.validUntil("<html>404 not found</html> and some more text".getBytes(), NOW));
    }

    @Test
    public void theKronosGetsItsOwnFile() {
        assertEquals("https://api-oss.iot-solution.net/a-gps/f1e1G7C7J7.pgl", AgpsFile.url(AgpsFile.TYPE_6228));
        assertNull(AgpsFile.url(0));
    }

    @Test
    public void positionIsLittleEndianLongitudeFirst() {
        assertArrayEquals(new byte[] { 0, 0, (byte) 0x80, 0x3F, 0, 0, 0, 0x40, 3, 0 }, AgpsFile.position(1f, 2f, 3));
    }
}
