package com.example.dialsender.ble;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;

/** The bytes Notas reads (firmware/apps/notas/main.c), as the emulator test app_host.rs sends them. */
public class FoggNotesTest {

    @Test
    public void the_format_notas_reads() {
        byte[] d = FoggNotes.encode(Arrays.asList(new FoggNotes.Note("Hi", "ñ")), 1000);
        assertArrayEquals(new byte[] {
                1, 0,               // version 1
                1, 0,               // one note
                2, 0, 'H', 0, 'i', 0,
                1, 0, (byte) 0xF1, 0 // "ñ" = U+00F1
        }, d);
    }

    @Test
    public void no_notes() {
        assertArrayEquals(new byte[] { 1, 0, 0, 0 }, FoggNotes.encode(Collections.emptyList(), 4));
    }

    @Test
    public void what_the_watch_does_not_show_is_not_sent() {
        StringBuilder t = new StringBuilder(), b = new StringBuilder();
        for (int i = 0; i < 100; i++) t.append('t');
        for (int i = 0; i < 1000; i++) b.append('b');
        byte[] d = FoggNotes.encode(Collections.singletonList(new FoggNotes.Note(t.toString(), b.toString())), 1 << 20);
        assertEquals(4 + 2 + 2 * FoggNotes.TITLE_MAX + 2 + 2 * FoggNotes.BODY_MAX, d.length);
    }

    @Test
    public void too_much_for_the_data_area() {
        StringBuilder b = new StringBuilder();
        for (int i = 0; i < FoggNotes.BODY_MAX; i++) b.append('x');
        FoggNotes.Note n = new FoggNotes.Note("x", b.toString());
        assertNull(FoggNotes.encode(Collections.nCopies(20, n), 16384 - 4));
    }

    @Test
    public void the_data_file_carries_its_length() {
        assertArrayEquals(new byte[] { 2, 0, 0, 0, 7, 8 }, FoggApps.dataBlob(new byte[] { 7, 8 }));
    }
}
