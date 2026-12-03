package com.example.dialsender.pet;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;

public class PetStoreTest {

    @Rule
    public TemporaryFolder tmp = new TemporaryFolder();

    private static PetStore.Pet sample() {
        PetStore.Pet p = new PetStore.Pet("draco", "Chispa del Sol", 20425);
        p.ledger.put(20426L, new PetLedger.Day(20426, 8421, 10000));
        p.ledger.put(20427L, new PetLedger.Day(20427, 12000, 8000));
        return p;
    }

    @Test
    public void roundTrip() throws Exception {
        File dir = tmp.newFolder();
        assertNull(PetStore.load(dir));
        PetStore.save(dir, sample());
        PetStore.Pet p = PetStore.load(dir);
        assertNotNull(p);
        assertEquals("draco", p.species);
        assertEquals("Chispa del Sol", p.name);
        assertEquals(20425, p.hatchDay);
        assertEquals(sample().ledger, p.ledger);
        assertFalse(new File(dir, PetStore.FILE_NAME + ".tmp").exists());
    }

    @Test
    public void saveReplacesThePreviousFile() throws Exception {
        File dir = tmp.newFolder();
        PetStore.save(dir, sample());
        PetStore.Pet p = PetStore.load(dir);
        p.ledger.put(20428L, new PetLedger.Day(20428, 300, 10000));
        PetStore.save(dir, p);
        assertEquals(3, PetStore.load(dir).ledger.size());
    }

    @Test
    public void namesStayOnOneLine() {
        assertEquals("a b", PetStore.cleanName("a\nb"));
        assertEquals(PetStore.MAX_NAME, PetStore.cleanName("xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx").length());
        assertEquals("", PetStore.cleanName(null));
        // A name that tries to forge a ledger line stays a name.
        PetStore.Pet p = new PetStore.Pet("draco", "x\nday 1 99999 1", 5);
        PetStore.Pet back = PetStore.decode(PetStore.encode(p));
        assertTrue(back.ledger.isEmpty());
    }

    @Test
    public void damagedLinesAreSkippedNotFatal() {
        String text = "fogg-pet 1\nspecies draco\nhatch 10\nname Bo\nday 11 500 10000\nday 12 x 1\nday 13\nfuture-key 1\n";
        PetStore.Pet p = PetStore.decode(text);
        assertNotNull(p);
        assertEquals(1, p.ledger.size());
        assertEquals("Bo", p.name);
    }

    @Test
    public void notAPetFile() throws Exception {
        assertNull(PetStore.decode("hello"));
        assertNull(PetStore.decode("fogg-pet 1\nspecies draco\n"));       // no hatch day
        assertNull(PetStore.decode("fogg-pet 1\nhatch 3\n"));             // no species
        File dir = tmp.newFolder();
        try (FileOutputStream out = new FileOutputStream(new File(dir, PetStore.FILE_NAME))) {
            out.write("garbage".getBytes(StandardCharsets.UTF_8));
        }
        assertNull(PetStore.load(dir));
    }

    @Test
    public void deleteRemovesThePet() throws Exception {
        File dir = tmp.newFolder();
        PetStore.save(dir, sample());
        assertTrue(PetStore.delete(dir));
        assertNull(PetStore.load(dir));
    }
}
