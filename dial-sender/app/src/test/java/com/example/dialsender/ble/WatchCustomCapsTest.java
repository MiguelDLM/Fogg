package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class WatchCustomCapsTest {

    @Test
    public void parseRejectsStockAndMalformedPayloads() {
        assertNull(WatchCustomCaps.parse(null));
        assertNull(WatchCustomCaps.parse(new byte[0]));
        assertNull(WatchCustomCaps.parse(new byte[] { 'F', 'O', 'G', 'G', 1 }));
        assertNull(WatchCustomCaps.parse(new byte[17])); // wrong magic
    }

    @Test
    public void parseReadsFoggDescriptor() {
        byte[] reply = new byte[] {
                'F', 'O', 'G', 'G',
                0x01,
                0x00, 0x00, 0x00, 0x02,
                0x01, 0x2C,
                0x01, 0x2C,
                0x00, 0x08, 0x00, 0x00
        };
        WatchCustomCaps.Caps caps = WatchCustomCaps.parse(reply);
        assertNotNull(caps);
        assertEquals(1, caps.version);
        assertEquals(WatchCustomCaps.CAP_EXT_IMAGE, caps.mask);
        assertTrue(caps.hasExtImage());
        assertFalse(caps.hasMemRead());
        assertEquals(300, caps.maxW);
        assertEquals(300, caps.maxH);
        assertEquals(512 * 1024, caps.maxBytes);
        assertEquals("ext-image", caps.describe());
        assertNull("format 1: no Fogg version", caps.foggVersion());
        assertFalse(caps.isDevBuild());
    }

    @Test
    public void parseReadsFoggVersionOfFormat2() {
        // As the es-en patch of Fogg 1.0.0 answers in the emulator (tests/patches.rs).
        byte[] reply = new byte[] {
                'F', 'O', 'G', 'G', 0x02,
                0x00, 0x00, 0x00, 0x02,
                0x01, (byte) 0xD2, 0x01, (byte) 0xD2,
                0x00, 0x08, 0x00, 0x00,
                1, 2, 3, 2
        };
        WatchCustomCaps.Caps caps = WatchCustomCaps.parse(reply);
        assertNotNull(caps);
        assertEquals("1.2.3", caps.foggVersion());
        assertEquals(2, caps.foggVariant);
        WatchCustomCaps.Caps more = caps.withMask(WatchCustomCaps.CAP_MEM_READ);
        assertTrue(more.hasMemRead());
        assertEquals("1.2.3", more.foggVersion());
        reply[17] = reply[18] = reply[19] = reply[20] = 0;
        caps = WatchCustomCaps.parse(reply);
        assertTrue("0.0.0 variant 0: built by hand", caps.isDevBuild());
        assertNull(caps.foggVersion());
    }

    @Test
    public void encodeImg1ProducesValidHeaderAndRle() {
        int w = 4;
        int h = 2;
        int[] px = new int[] {
                0xFFFF0000, 0xFFFF0000, 0xFFFF0000, 0xFFFF0000, // 4x pure red (RGB565 = 0xF800)
                0xFF00FF00, 0xFF0000FF, 0xFFFFFFFF, 0xFF000000  // 4 distinct pixels
        };
        byte[] img1 = WatchCustomCaps.encodeImg1Rgb565Rle(w, h, px, WatchCustomCaps.DEFAULT_MAX_BYTES);

        assertEquals('I', img1[0]);
        assertEquals('M', img1[1]);
        assertEquals('G', img1[2]);
        assertEquals('1', img1[3]);
        assertEquals(w, (img1[4] & 0xFF) | ((img1[5] & 0xFF) << 8));
        assertEquals(h, (img1[6] & 0xFF) | ((img1[7] & 0xFF) << 8));

        int kindSize = (img1[8] & 0xFF)
                | ((img1[9] & 0xFF) << 8)
                | ((img1[10] & 0xFF) << 16)
                | ((img1[11] & 0xFF) << 24);
        int blobLen = img1.length - 16;
        assertEquals(WatchCustomCaps.KIND_RGB565_RLE, kindSize & 0xFF);
        assertEquals(blobLen, kindSize >>> 8);

        // Row 0: offset 8 (2 rows * 4), len 3 (0x84, 0xF8, 0x00)
        int r0 = (img1[16] & 0xFF)
                | ((img1[17] & 0xFF) << 8)
                | ((img1[18] & 0xFF) << 16)
                | ((img1[19] & 0xFF) << 24);
        assertEquals(8, r0 & 0x1FFFFF);
        assertEquals(3, r0 >>> 21);
        assertEquals((byte) 0x84, img1[16 + 8]);
        assertEquals((byte) 0xF8, img1[16 + 9]);
        assertEquals((byte) 0x00, img1[16 + 10]);

        // Row 1: offset 11, len 9 (0x04 + 4*2 bytes)
        int r1 = (img1[20] & 0xFF)
                | ((img1[21] & 0xFF) << 8)
                | ((img1[22] & 0xFF) << 16)
                | ((img1[23] & 0xFF) << 24);
        assertEquals(11, r1 & 0x1FFFFF);
        assertEquals(9, r1 >>> 21);
        assertEquals((byte) 0x04, img1[16 + 11]);
    }

    @Test(expected = IllegalArgumentException.class)
    public void encodeImg1EnforcesMaxBytes() {
        int[] px = new int[16 * 16];
        for (int i = 0; i < px.length; i++) {
            px[i] = 0xFF000000 | (i * 0x010307);
        }
        WatchCustomCaps.encodeImg1Rgb565Rle(16, 16, px, 64);
    }
}
