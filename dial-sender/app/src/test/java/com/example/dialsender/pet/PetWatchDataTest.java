package com.example.dialsender.pet;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.io.File;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.Arrays;

/** The bytes the watch's Mascota app reads: the layout of pet_hdr_t in firmware/apps/mascota/main.c. */
public class PetWatchDataTest {

    private static PetEngine.State state() {
        PetEngine.State s = new PetEngine.State();
        s.stage = PetEngine.Stage.ADULT;
        s.form = PetEngine.Form.CHUBBY;
        s.weight = 90;
        s.strength = 26;
        s.mood = 80;
        s.streak = 3;
        s.bestStreak = 4;
        s.ageDays = 102;
        s.xp = 1710;
        return s;
    }

    @Test
    public void headerLayoutMatchesTheWatchApp() {
        byte[] sprite = { 1, 2, 3, 4, 5 };
        byte[] d = PetWatchData.encode(state(), 20790, "Magdymon", "Adulto · gordita", 258, 207, sprite);
        ByteBuffer b = ByteBuffer.wrap(d).order(ByteOrder.LITTLE_ENDIAN);
        assertEquals(128 + 5, d.length);
        assertEquals(0x3147414D, b.getInt(0));
        assertEquals("MAG1", new String(d, 0, 4, StandardCharsets.US_ASCII));
        assertEquals(1, b.getShort(4));
        assertEquals(1, b.getShort(6));
        assertEquals(4, d[8]);                          // ADULT
        assertEquals(3, d[9]);                          // CHUBBY
        assertEquals(1, d[10]);                         // FLAG_CHUBBY
        assertEquals(80, d[11]);
        assertEquals(90, d[12]);
        assertEquals(26, d[13]);
        assertEquals(3, b.getShort(14));
        assertEquals(4, b.getShort(16));
        assertEquals(102, b.getShort(18));
        assertEquals(1710, b.getInt(20));
        assertEquals(20790, b.getInt(24));
        assertEquals('M', b.getShort(28));
        assertEquals(0, b.getShort(28 + 2 * 8));        // 0-terminated
        assertEquals('A', b.getShort(52));
        assertEquals(128, b.getInt(92));                // sprite[0].off
        assertEquals(258, b.getShort(96));
        assertEquals(207, b.getShort(98));
        assertEquals(5 << 8 | 0x31, b.getInt(100));     // RGBA5658-RLE, size 5
        for (int i = 104; i < 128; i++)
            assertEquals("sprite[1] and reserved are 0 at " + i, 0, d[i]);
        assertArrayEquals(sprite, Arrays.copyOfRange(d, 128, d.length));
    }

    @Test
    public void namesAreCutToTheirFieldAndStayTerminated() {
        byte[] d = PetWatchData.encode(state(), 1, "Un nombre larguísimo", "x", 1, 1, new byte[0]);
        ByteBuffer b = ByteBuffer.wrap(d).order(ByteOrder.LITTLE_ENDIAN);
        assertEquals('U', b.getShort(28));
        assertEquals('l', b.getShort(28 + 2 * 10));     // 11 units kept
        assertEquals(0, b.getShort(28 + 2 * 11));       // the 12th is the terminator
        // Never half a surrogate pair.
        String emoji = "abcdefghij🐴";            // 10 + a pair = 12 units
        d = PetWatchData.encode(state(), 1, emoji, "x", 1, 1, new byte[0]);
        b = ByteBuffer.wrap(d).order(ByteOrder.LITTLE_ENDIAN);
        assertEquals('j', b.getShort(28 + 2 * 9));
        assertEquals(0, b.getShort(28 + 2 * 10));
    }

    @Test
    public void statsAreClampedToABytesRange() {
        PetEngine.State s = state();
        s.mood = 250;
        s.weight = -3;
        byte[] d = PetWatchData.encode(s, 1, "a", "b", 1, 1, new byte[0]);
        assertEquals(100, d[11]);
        assertEquals(0, d[12]);
    }

    @Test
    public void spriteFollowsStageFormAndWeight() {
        PetEngine.State s = new PetEngine.State();
        assertEquals("egg", PetWatchData.spriteFor(s));
        s.stage = PetEngine.Stage.BABY;
        assertEquals("baby", PetWatchData.spriteFor(s));
        s.weight = PetEngine.CHUBBY_WEIGHT;
        assertEquals("baby_chubby", PetWatchData.spriteFor(s));
        s.stage = PetEngine.Stage.CHILD;
        assertEquals("child_chubby", PetWatchData.spriteFor(s));
        s.weight = 50;
        assertEquals("child", PetWatchData.spriteFor(s));
        s.stage = PetEngine.Stage.TEEN;
        s.form = PetEngine.Form.ATHLETIC;
        assertEquals("teen_athletic", PetWatchData.spriteFor(s));
        s.stage = PetEngine.Stage.ADULT;
        s.form = PetEngine.Form.BALANCED;
        assertEquals("adult_balanced", PetWatchData.spriteFor(s));
        // An athletic adult that stops walking shows it.
        s.form = PetEngine.Form.ATHLETIC;
        s.weight = 80;
        assertEquals("adult_chubby", PetWatchData.spriteFor(s));
        assertEquals("chubby", PetWatchData.variantOf("adult_chubby"));
        assertNull(PetWatchData.variantOf("child"));
    }

    /** The packed species (pack_species.py) agrees with its index and fits the watch app's data area. */
    @Test
    public void shippedSpritesMatchTheirIndexAndFit() throws Exception {
        File dir = new File("src/main/assets/pets/magdymon");
        if (!dir.isDirectory())
            dir = new File("app/src/main/assets/pets/magdymon");
        String json = new String(Files.readAllBytes(new File(dir, "species.json").toPath()), StandardCharsets.UTF_8);
        int dataArea = 32768;                            // firmware/apps/mascota/app.txt `data`
        for (String name : new String[] { "egg", "baby", "baby_chubby", "child", "child_chubby", "teen_athletic",
                "teen_balanced", "teen_chubby", "adult_athletic", "adult_balanced", "adult_chubby" }) {
            File rle = new File(dir, name + ".rle");
            assertTrue(name, rle.isFile() && new File(dir, name + ".png").isFile());
            byte[] b = Files.readAllBytes(rle.toPath());
            assertTrue(name + " listed with its size", json.contains("\"size\": " + b.length));
            assertTrue(name + " fits: " + b.length, 4 + PetWatchData.HEADER + b.length <= dataArea);
            // Row table: the first entry points right after the table (h entries of 4 bytes).
            int first = (b[0] & 0xFF) | (b[1] & 0xFF) << 8 | (b[2] & 0x1F) << 16;
            assertEquals(name, 0, first % 4);
        }
    }
}
