package com.example.dialsender.ble;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.nio.charset.StandardCharsets;

/** The 07F7 messages as firmware/mods/dial-slots/main.c reads and writes them. */
public class WatchDialsTest {

    @Test
    public void commands_are_laid_out_as_the_mod_reads_them() {
        assertArrayEquals(new byte[] {1}, WatchDials.info());
        assertArrayEquals(new byte[] {2, 8}, WatchDials.list(8));
        assertArrayEquals(new byte[] {3, 0, 0x09, 0x05, 0x3C}, WatchDials.alloc(591164));
        assertArrayEquals(new byte[] {5, 2, (byte) 0xA5}, WatchDials.remove(2));
        assertArrayEquals(new byte[] {6, 3, 1, 2, 0}, WatchDials.order(new int[] {1, 2, 0}));
        assertArrayEquals(new byte[] {7, 4}, WatchDials.select(4));
        assertArrayEquals(new byte[] {8, 1, (byte) 0xA5}, WatchDials.enable(WatchDials.R1));
        assertArrayEquals(new byte[] {9, (byte) 0xA5}, WatchDials.dropCjk());
        byte[] c = WatchDials.commit(0x9F5000L, 591164, "Time Lord");
        assertEquals(9 + 9, c.length);
        assertArrayEquals(new byte[] {4, 0, (byte) 0x9F, 0x50, 0, 0, 0x09, 0x05, 0x3C}, java.util.Arrays.copyOf(c, 9));
    }

    @Test(expected = IllegalArgumentException.class)
    public void an_order_must_be_a_permutation() {
        WatchDials.order(new int[] {0, 0, 1});
    }

    @Test
    public void a_name_is_cut_to_20_bytes_never_inside_a_character() {
        // 19 ASCII bytes and an "ñ" (2 bytes): the ñ does not fit whole and is left out.
        byte[] c = WatchDials.commit(0, 100, "abcdefghijklmnopqrsñ");
        assertEquals(9 + 19, c.length);
        byte[] ok = WatchDials.commit(0, 100, "Café");
        assertEquals("Café", new String(ok, 9, ok.length - 9, StandardCharsets.UTF_8));
    }

    @Test
    public void info_and_list_answers_are_read() {
        java.nio.ByteBuffer bb = java.nio.ByteBuffer.allocate(24); // big-endian, as fw_resp_u32
        bb.put(new byte[] {0, 1, 3, 2, 1, 16, 3, 7}).putInt(0x120000).putInt(0x2B7000).putInt(591164).putInt(0x12345678);
        byte[] info = bb.array();
        WatchDials.Info i = WatchDials.parseInfo(info);
        assertTrue(i.on());
        assertEquals(2, i.count);
        assertEquals(1, i.active);
        assertTrue(i.cjkGone());
        assertEquals(0x120000L, i.freeR1);
        assertEquals(0x2B7000L, i.freeR2);
        assertEquals(0x2B7000L, i.free());
        assertEquals(591164L, i.slotSize);
        assertEquals(0x12345678L, i.slotFingerprint);
        assertNull("no answer: no mod", WatchDials.parseInfo(new byte[0]));
        assertFalse(WatchDials.parseInfo(new byte[] {0, 1, 0, 0, 0, 16, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}).on());

        byte[] list = new byte[3 + 33];
        list[1] = 1;
        list[3] = 0;
        list[4] = 0;
        list[5] = (byte) 0x9F;
        list[6] = 0x50;
        // entry: index (3), addr (4..7), size (8..11), fingerprint (12..15), name (16..35)
        list[9] = 9;
        list[10] = 5;
        list[11] = 0x3C;
        list[15] = 0x2A;
        byte[] n = "Beta".getBytes(StandardCharsets.UTF_8);
        System.arraycopy(n, 0, list, 3 + 13, n.length);
        WatchDials.Page p = WatchDials.parseList(list);
        assertEquals(1, p.count);
        assertEquals(1, p.entries.size());
        assertEquals(0x9F5000L, p.entries.get(0).addr);
        assertEquals(591164L, p.entries.get(0).size);
        assertEquals(0x2AL, p.entries.get(0).fingerprint);
        assertEquals("Beta", p.entries.get(0).name);
    }

    @Test
    public void alloc_answer_gives_the_place_or_the_status() {
        assertEquals(0x9F5000L, WatchDials.parseAlloc(new byte[] {0, 0, (byte) 0x9F, 0x50, 0}));
        assertEquals(-WatchDials.NO_SPACE, WatchDials.parseAlloc(new byte[] {2, 0, 0, 0, 0}));
    }

    @Test
    public void the_fingerprint_is_the_watchs() {
        // CRC-32 of "123456789" is 0xCBF43926 (the mod's crc32 gives it too, tests/dial_slots.rs), XOR the size.
        byte[] b = "123456789".getBytes(StandardCharsets.US_ASCII);
        assertEquals(0xCBF43926L ^ 9, WatchDials.fingerprint(b, 9));
        // only the first 4 KB count
        byte[] big = new byte[8192];
        byte[] same = big.clone();
        same[5000] = 1;
        assertEquals(WatchDials.fingerprint(big, 8192), WatchDials.fingerprint(same, 8192));
    }
}
