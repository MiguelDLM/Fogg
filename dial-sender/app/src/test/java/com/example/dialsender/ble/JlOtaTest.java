package com.example.dialsender.ble;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.io.BufferedReader;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * The firmware update against the firmware itself: {@code rcsp/phase1.txt} is what the watch's
 * code sent and received in the emulator ({@code jlufw-emu/tests/rcsp.rs}, run with
 * RCSP_TRANSCRIPT), with the pieces of the .ufw left out ("P E5 sn offset length").
 */
public class JlOtaTest {

    /** Results of the firmware's own E1 (0x6080980), from the emulator. */
    @Test
    public void e1IsTheWatchs() {
        String[][] v = {
                {"000102030405060708090a0b0c0d0e0f", "e5807e887bde07630b4d0e715b3e8991"},
                {"11111111111111111111111111111111", "2253b8a2d229a5434340aa0e2efa5eff"},
                {"fffdfbf9f7f5f3f1efedebe9e7e5e3e1", "b60dac91342efbc8885c93efeef421ed"},
        };
        for (String[] p : v) {
            assertArrayEquals(JlAuth.hex(p[1]), JlAuth.answer(JlAuth.hex(p[0])));
        }
    }

    @Test
    public void framesAsTheFirmwareBuildsThem() {
        assertArrayEquals(JlAuth.hex("fedcbac003000501ffffffffef"),
                Rcsp.command(0x03, 1, new byte[]{-1, -1, -1, -1}));
        assertArrayEquals(JlAuth.hex("fedcba00e500020081ef"), Rcsp.response(0xE5, 0x81, 0, new byte[0]));
        // Split anywhere, with noise before: the reader still finds both.
        byte[] two = JlAuth.hex("00fedcba00e20003000300effedcba80d10003011110ef");
        Rcsp.Reader r = new Rcsp.Reader();
        List<Rcsp> got = new ArrayList<>(r.feed(Arrays.copyOf(two, 9)));
        got.addAll(r.feed(Arrays.copyOfRange(two, 9, two.length)));
        assertEquals(2, got.size());
        assertEquals(0xE2, got.get(0).op);
        assertEquals(3, got.get(0).sn);
        assertArrayEquals(new byte[]{0}, got.get(0).data);
        assertTrue(got.get(1).isCommand());
        assertFalse(got.get(1).wantsAnswer());
        assertEquals(0xD1, got.get(1).op);
    }

    /** Fixed "random" bytes: the challenge the emulator's phone sent, 01..10. */
    private static final class Counting extends SecureRandom {
        @Override
        public void nextBytes(byte[] b) {
            for (int i = 0; i < b.length; i++) {
                b[i] = (byte) i;
            }
        }
    }

    @Test
    public void theLoaderHalfAsTheFirmwareRanIt() throws Exception {
        List<String> lines = new ArrayList<>();
        try (InputStream in = getClass().getClassLoader().getResourceAsStream("rcsp/phase1.txt");
             BufferedReader br = new BufferedReader(new InputStreamReader(in, StandardCharsets.US_ASCII))) {
            for (String l; (l = br.readLine()) != null; ) {
                lines.add(l);
            }
        }
        int size = Integer.parseInt(lines.get(0).substring(5));
        byte[] ufw = new byte[size];
        for (int i = 0; i < size; i++) {
            ufw[i] = (byte) (i * 31 + (i >> 8));
        }
        List<byte[]> writes = new ArrayList<>();
        boolean[] reconnect = {false};
        List<String> events = new ArrayList<>();
        JlOta.Link link = new JlOta.Link() {
            @Override public void write(byte[] b) { writes.add(b); }
            @Override public void progress(int stage, long done, long total) { events.add(stage + ":" + done + "/" + total); }
            @Override public void reconnect(boolean byAdv, byte[] addr) { reconnect[0] = byAdv; events.add("reconnect"); }
            @Override public void done() { events.add("done"); }
            @Override public void failed(int reason, int code) { events.add("failed " + reason + " " + code); }
        };
        JlOta ota = new JlOta(ufw, link, new Counting());
        ota.start();
        int w = 0, pieces = 0;
        for (String l : lines.subList(1, lines.size())) {
            String[] f = l.split(" ");
            if (f[0].equals("W")) {
                ota.received(JlAuth.hex(f[1]));
            } else if (f.length == 2) {
                assertArrayEquals("phone write " + w + ": " + l, JlAuth.hex(f[1]), writes.get(w++));
            } else {
                int sn = Integer.parseInt(f[2]), off = Integer.parseInt(f[3]), len = Integer.parseInt(f[4]);
                assertArrayEquals("piece at " + off, Rcsp.response(0xE5, sn, 0, Arrays.copyOfRange(ufw, off, off + len)), writes.get(w++));
                pieces++;
            }
        }
        assertEquals("nothing more than the original app's library sent", writes.size(), w);
        assertTrue(pieces > 100);
        assertTrue(reconnect[0]);
        assertEquals("reconnect", events.get(events.size() - 1));
        assertTrue(events.contains("1:0/59587")); // E8: the loader, 0xE8C3 bytes
        JlOta.Info info = ota.info();
        assertFalse(info.doubleBackup);
        assertTrue(info.needLoader);
        assertFalse(info.mandatory);
        assertEquals(6, info.version);
    }

    @Test
    public void aWrongAnswerStops() {
        List<String> events = new ArrayList<>();
        JlOta ota = new JlOta(new byte[0], new JlOta.Link() {
            @Override public void write(byte[] b) { }
            @Override public void progress(int stage, long done, long total) { }
            @Override public void reconnect(boolean byAdv, byte[] addr) { }
            @Override public void done() { }
            @Override public void failed(int reason, int code) { events.add("failed " + reason); }
        }, new Counting());
        ota.start();
        byte[] bad = new byte[17];
        bad[0] = 1;
        ota.received(bad);
        assertEquals(Arrays.asList("failed " + JlOta.FAIL_AUTH), events);
        assertNull(JlAuth.reply(new byte[]{2, 1}));
    }
}
