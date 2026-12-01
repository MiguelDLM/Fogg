package com.example.dialsender.ble;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assume.assumeTrue;

import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;

import java.io.File;
import java.nio.file.Files;
import java.util.ArrayDeque;
import java.util.Arrays;
import java.util.function.IntPredicate;

/**
 * The backup against a simulated mem-read watch (firmware/mods/mem-read/main.c's answers): synthetic packs
 * always, and the real font and UI pack dumped from the user's watch when they are in firmware/dumps
 * (never in the repository). Robolectric for org.json.
 */
@RunWith(RobolectricTestRunner.class)
public class WatchBackupTest {
    @Rule
    public TemporaryFolder tmp = new TemporaryFolder();

    private static final File DUMPS = new File("../../firmware/dumps");

    /** External flash as the mod reads it, with faults to inject. Answers asynchronously, like BLE. */
    static final class FakeWatch implements WatchBackupRunner.Reader {
        final byte[] flash = new byte[0x1000000];
        final ArrayDeque<Runnable> pending = new ArrayDeque<>();
        int requests;
        /** Request numbers that get no answer, or an answer to another address, or flipped bytes. */
        IntPredicate silent = n -> false, stale = n -> false, flip = n -> false;

        FakeWatch() {
            Arrays.fill(flash, (byte) 0xFF);
        }

        @Override
        public void read(byte[] q, BleManager.AppsReply cb) {
            int n = ++requests;
            int addr = (q[1] & 0xFF) << 24 | (q[2] & 0xFF) << 16 | (q[3] & 0xFF) << 8 | (q[4] & 0xFF);
            int len = (q[5] & 0xFF) << 8 | (q[6] & 0xFF);
            if (silent.test(n)) {
                pending.add(() -> cb.onReply(null));
                return;
            }
            int src = stale.test(n) ? addr + 1000 : addr;
            byte[] p = new byte[8 + len];
            p[0] = 0;
            System.arraycopy(WatchBackup.query(q[0], src, len), 0, p, 1, 7);
            System.arraycopy(flash, src, p, 8, len);
            if (flip.test(n)) p[8 + len / 2] ^= 0x10;
            pending.add(() -> cb.onReply(p));
        }

        /** Runs the answers until the runner stops asking. */
        void drain() {
            Runnable r;
            while ((r = pending.poll()) != null) r.run();
        }
    }

    static final class Result implements WatchBackupRunner.Listener {
        String error = "not finished";
        boolean done;
        long lastDone;

        @Override
        public void onProgress(WatchBackup.Part part, long d, long total, boolean checking) {
            lastDone = d;
        }

        @Override
        public void onDone(String e) {
            done = true;
            error = e;
        }
    }

    // ------------------------------------------------------------------ synthetic packs

    /** A UFL font of 3 sections, like the Thunder's layout but small. */
    static byte[] font() {
        int n = 3, hdr = 40;
        int[][] sec = { { 0x20, 0x7E }, { 0xA0, 0xFF }, { 0x3000, 0x3010 } };
        int tables = hdr + n * 8, glyphs = tables;
        for (int[] s : sec) glyphs += 4 * (s[1] - s[0] + 1);
        int len = glyphs + 32 * 300;
        byte[] d = new byte[len];
        d[0] = 'U';
        d[1] = 'F';
        d[2] = 'L';
        d[3] = (byte) 0x81;
        put32(d, 4, len);
        put32(d, 8, hdr);
        d[13] = (byte) n;
        int t = tables, g = glyphs;
        for (int i = 0; i < n; i++) {
            put16(d, hdr + i * 8, sec[i][0]);
            put16(d, hdr + i * 8 + 2, sec[i][1]);
            put32(d, hdr + i * 8 + 4, t);
            for (int c = sec[i][0]; c <= sec[i][1]; c++, t += 4) {
                put32(d, t, c % 7 == 0 ? 0 : g); // some empty
                g = glyphs + (g - glyphs + 32) % (32 * 300);
            }
        }
        for (int i = glyphs; i < len; i++) d[i] = (byte) (i * 31);
        return d;
    }

    static byte[] uiPack(int len) {
        byte[] d = new byte[len];
        d[0] = 'U';
        d[1] = 'I';
        d[2] = 0;
        d[3] = 'K';
        for (int i = 0x40; i < len; i++) d[i] = (byte) (i * 13 + (i >> 9));
        put32(d, 0x38, len);
        put32(d, 0x3C, WatchBackup.crc16(d, 0x40, len));
        return d;
    }

    static void put16(byte[] b, int o, int v) {
        b[o] = (byte) v;
        b[o + 1] = (byte) (v >> 8);
    }

    static void put32(byte[] b, int o, int v) {
        put16(b, o, v);
        put16(b, o + 2, v >> 16);
    }

    private FakeWatch watchWith(byte[] font, byte[] ui) {
        FakeWatch w = new FakeWatch();
        System.arraycopy(font, 0, w.flash, WatchBackup.Part.FONT.addr, font.length);
        System.arraycopy(ui, 0, w.flash, WatchBackup.Part.UI_PACK.addr, ui.length);
        return w;
    }

    private Result run(FakeWatch w, File dir) {
        Result r = new Result();
        WatchBackupRunner runner = new WatchBackupRunner(w, dir, WatchBackup.THUNDER_FLAG, r, 1_700_000_000_000L);
        runner.start();
        w.drain();
        assertTrue("the run finished", r.done);
        assertFalse(runner.isRunning());
        return r;
    }

    @Test
    public void syntheticPacksVerify() {
        assertNull(WatchBackup.verify(WatchBackup.Part.FONT, font()));
        assertNull(WatchBackup.verify(WatchBackup.Part.UI_PACK, uiPack(54_321)));
        byte[] bad = uiPack(54_321);
        bad[40_000] ^= 1;
        assertNotNull(WatchBackup.verify(WatchBackup.Part.UI_PACK, bad));
        byte[] f = font();
        put32(f, 40 + 4, f.length); // a section table past the end
        assertNotNull(WatchBackup.verify(WatchBackup.Part.FONT, f));
    }

    @Test
    public void lengthsComeFromTheHeadersAndStayInTheirAreas() throws Exception {
        byte[] ui = uiPack(10_000);
        assertEquals(10_000, WatchBackup.declaredLength(WatchBackup.Part.UI_PACK, ui));
        put32(ui, 0x38, 0xF81000 - 0x594000 + 1);
        try {
            WatchBackup.declaredLength(WatchBackup.Part.UI_PACK, ui);
            throw new AssertionError("a UI pack into the app store must be refused");
        } catch (WatchBackup.Fatal expected) {
        }
        byte[] empty = new byte[64];
        Arrays.fill(empty, (byte) 0xFF);
        try {
            WatchBackup.declaredLength(WatchBackup.Part.FONT, empty);
            throw new AssertionError("erased flash is not a font");
        } catch (WatchBackup.Fatal expected) {
        }
    }

    @Test
    public void wholeBackupWithLostAndStaleAnswers() throws Exception {
        byte[] font = font(), ui = uiPack(123_457);
        FakeWatch w = watchWith(font, ui);
        w.silent = n -> n % 17 == 0;
        w.stale = n -> n % 23 == 0;
        File dir = tmp.newFolder("b");
        Result r = run(w, dir);
        assertNull(r.error);
        assertArrayEquals(font, Files.readAllBytes(new File(dir, "font.bin").toPath()));
        assertArrayEquals(ui, Files.readAllBytes(new File(dir, "ui_pack.bin").toPath()));
        WatchBackup.Status st = WatchBackup.status(dir);
        assertNotNull(st);
        assertEquals(font.length + ui.length, st.total());
        assertEquals(1_700_000_000_000L, st.time);
        assertNull(WatchBackup.check(dir));
        // The font is read twice, the UI pack once, plus one header each.
        int chunks = 2 * ((font.length + 999) / 1000) + (ui.length + 999) / 1000 + 2;
        assertTrue("retries only add requests: " + w.requests, w.requests > chunks);
    }

    @Test
    public void resumesWhereItStopped() throws Exception {
        byte[] font = font(), ui = uiPack(80_000);
        FakeWatch w = watchWith(font, ui);
        File dir = tmp.newFolder("b");
        // The watch goes away for good in the middle of the UI pack.
        int cut = 2 * ((font.length + 999) / 1000) + 2 + 30;
        w.silent = n -> n > cut;
        Result r = run(w, dir);
        assertNotNull(r.error);
        assertNull(WatchBackup.status(dir));
        assertTrue(new File(dir, "font.bin").isFile());
        long kept = WatchBackup.partial(dir, WatchBackup.Part.UI_PACK).length();
        assertTrue("part of the UI pack is kept: " + kept, kept >= 25_000);
        // Back: only the rest is read.
        FakeWatch w2 = watchWith(font, ui);
        Result r2 = run(w2, dir);
        assertNull(r2.error);
        assertEquals(1 + (ui.length - kept + 999) / 1000, w2.requests);
        assertNull(WatchBackup.check(dir));
    }

    @Test
    public void corruptUiPackIsNotKept() throws Exception {
        byte[] font = font(), ui = uiPack(50_000);
        FakeWatch w = watchWith(font, ui);
        int fontReqs = 2 * ((font.length + 999) / 1000) + 1;
        w.flip = n -> n == fontReqs + 10; // a bad byte that got past the frame CRC
        File dir = tmp.newFolder("b");
        Result r = run(w, dir);
        assertTrue(r.error, r.error.startsWith("UI pack: CRC"));
        assertFalse(new File(dir, "ui_pack.bin").exists());
        assertFalse(WatchBackup.partial(dir, WatchBackup.Part.UI_PACK).exists());
        assertNull(WatchBackup.status(dir));
        // Next time it is read again from the start and comes out right.
        assertNull(run(watchWith(font, ui), dir).error);
        assertNull(WatchBackup.check(dir));
    }

    @Test
    public void fontReadsThatDisagreeAreNotKept() throws Exception {
        byte[] font = font(), ui = uiPack(5_000);
        FakeWatch w = watchWith(font, ui);
        int first = 1 + (font.length + 999) / 1000;
        w.flip = n -> n == first + 3; // the second read differs
        File dir = tmp.newFolder("b");
        Result r = run(w, dir);
        assertTrue(r.error, r.error.contains("two reads differ"));
        assertFalse(new File(dir, "font.bin").exists());
        assertFalse(WatchBackup.partial(dir, WatchBackup.Part.FONT).exists());
    }

    @Test
    public void aWatchWithoutMemReadStopsAtOnce() throws Exception {
        WatchBackupRunner.Reader stock = (q, cb) -> cb.onReply(new byte[0]); // stock replies empty
        Result r = new Result();
        File dir = tmp.newFolder("b");
        new WatchBackupRunner(stock, dir, WatchBackup.THUNDER_FLAG, r, 0).start();
        assertTrue(r.done);
        assertNotNull(r.error);
    }

    @Test
    public void changedFilesFailTheCheck() throws Exception {
        File dir = tmp.newFolder("b");
        assertNull(run(watchWith(font(), uiPack(9_999)), dir).error);
        byte[] f = Files.readAllBytes(new File(dir, "font.bin").toPath());
        f[100] ^= 1;
        Files.write(new File(dir, "font.bin").toPath(), f);
        assertNotNull(WatchBackup.check(dir));
    }

    // ------------------------------------------------------------------ the real packs

    @Test
    public void realDumpsVerifyAndBackUp() throws Exception {
        File uiF = new File(DUMPS, "ui_pack.bin"), fontF = new File(DUMPS, "fonts.bin");
        assumeTrue("no dumps of the user's watch", uiF.isFile() && fontF.isFile());
        byte[] ui = Files.readAllBytes(uiF.toPath());
        byte[] fontRaw = Files.readAllBytes(fontF.toPath());
        byte[] font = Arrays.copyOf(fontRaw, WatchBackup.declaredLength(WatchBackup.Part.FONT, fontRaw));
        assertNull(WatchBackup.verify(WatchBackup.Part.UI_PACK, ui));
        assertNull(WatchBackup.verify(WatchBackup.Part.FONT, font));
        File dir = tmp.newFolder("real");
        FakeWatch w = watchWith(fontRaw, ui); // the bytes after the font's end are flash too
        w.silent = n -> n % 997 == 0;
        assertNull(run(w, dir).error);
        assertArrayEquals(ui, Files.readAllBytes(new File(dir, "ui_pack.bin").toPath()));
        assertArrayEquals(font, Files.readAllBytes(new File(dir, "font.bin").toPath()));
        assertNull(WatchBackup.check(dir));
    }
}
