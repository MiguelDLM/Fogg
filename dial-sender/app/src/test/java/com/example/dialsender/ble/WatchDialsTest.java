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
        assertArrayEquals(new byte[] {9, (byte) 0xA5}, WatchDials.font());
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
        WatchDials.Info i = WatchDials.parseInfo(new byte[] {0, 1, 3, 2, 1, 16, 1, 7});
        assertTrue(i.on());
        assertEquals(2, i.count);
        assertEquals(1, i.active);
        assertEquals(16, i.max);
        assertTrue(i.cjkGone);
        assertEquals(7, i.curDial);
        assertNull("no answer: no mod", WatchDials.parseInfo(new byte[0]));
        assertFalse(WatchDials.parseInfo(new byte[] {0, 1, 0, 0, 0, 16, 0, 7}).on());

        // per entry: index, then the table entry as stored: addr, size, fingerprint little-endian, name
        byte[] list = new byte[3 + 33];
        list[1] = 1;
        java.nio.ByteBuffer.wrap(list, 4, 12).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                .putInt(0x9F5000).putInt(591164).putInt(0x2A);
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

    private static WatchDials.Entry entry(long addr, long size) throws Exception {
        byte[] list = new byte[3 + 33];
        list[1] = 1;
        java.nio.ByteBuffer.wrap(list, 4, 8).order(java.nio.ByteOrder.LITTLE_ENDIAN).putInt((int) addr).putInt((int) size);
        return WatchDials.parseList(list).entries.get(0);
    }

    @Test
    public void the_free_room_is_the_largest_gap_of_the_regions_in_use() throws Exception {
        long r1 = WatchDials.R1_END - WatchDials.R1_START, r2 = WatchDials.R2_END - WatchDials.R2_START;
        java.util.List<WatchDials.Entry> none = new java.util.ArrayList<>();
        assertEquals(r1, WatchDials.largestFree(none, WatchDials.R1, false));
        // R2 counts only once the CJK glyphs are gone
        assertEquals(r1, WatchDials.largestFree(none, WatchDials.R1 | WatchDials.R2, false));
        assertEquals(r2 > r1 ? r2 : r1, WatchDials.largestFree(none, WatchDials.R1 | WatchDials.R2, true));
        // a dial in the middle of R1: the larger side, its end rounded to a sector
        long mid = WatchDials.R1_START + 0x100000;
        java.util.List<WatchDials.Entry> one = java.util.Collections.singletonList(entry(mid, 591164));
        long end = mid + ((591164 + 4095) / 4096) * 4096;
        assertEquals(Math.max(mid - WatchDials.R1_START, WatchDials.R1_END - end), WatchDials.largestFree(one, WatchDials.R1, false));
    }

    @Test
    public void the_font_header_loses_only_its_cjk_section() {
        byte[] font = new byte[8192];
        font[0] = 'U';
        font[1] = 'F';
        font[2] = 'L';
        font[13] = 3;
        int[][] sec = {{0x20, 0x27FF, 0x1000}, {0x3000, 0x9FA2, 0x8000}, {0xA900, 0xFFE5, 0x300000}};
        java.nio.ByteBuffer bb = java.nio.ByteBuffer.wrap(font).order(java.nio.ByteOrder.LITTLE_ENDIAN);
        for (int i = 0; i < 3; i++) {
            bb.putShort(40 + i * 8, (short) sec[i][0]).putShort(42 + i * 8, (short) sec[i][1]).putInt(44 + i * 8, sec[i][2]);
        }
        font[100] = 0x5A;   // something after the table that must stay
        byte[] h = WatchDials.fontWithoutCjk(font);
        assertEquals(4096, h.length);
        assertEquals(2, h[13]);
        java.nio.ByteBuffer hb = java.nio.ByteBuffer.wrap(h).order(java.nio.ByteOrder.LITTLE_ENDIAN);
        assertEquals(0x20, hb.getShort(40));
        assertEquals((short) 0xA900, hb.getShort(48));
        assertEquals(0x300000, hb.getInt(52));
        for (int k = 56; k < 64; k++) assertEquals((byte) 0xFF, h[k]);
        assertEquals(0x5A, h[100]);
        assertNull("already without CJK", WatchDials.fontWithoutCjk(h));
        assertNull("not a font", WatchDials.fontWithoutCjk(new byte[4096]));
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
