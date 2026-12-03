package com.example.dialsender.pet;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.TreeMap;

/**
 * What is kept about the pet: who it is and the ledger. Its stats are not stored; {@link PetEngine}
 * replays them.
 *
 * A small line-based text file, written to a temporary file and renamed over the old one, so a crash
 * or a full disk never leaves half a pet:
 * <pre>
 * fogg-pet 1
 * species draco
 * hatch 20425
 * name Chispa
 * mode 20425 progressive
 * day 20426 8421 10000
 * </pre>
 * {@code mode} lines record each change of difficulty with the day it applies from.
 * Unknown lines are skipped, so a later version can add some. {@code name} is last of the header lines
 * that matter and takes the rest of the line.
 */
public final class PetStore {

    public static final String FILE_NAME = "pet.txt";
    static final String MAGIC = "fogg-pet 1";
    static final int MAX_NAME = 24;

    public static final class Pet {
        public String species;
        public String name;
        public long hatchDay;
        public final TreeMap<Long, PetLedger.Day> ledger = new TreeMap<>();
        /** Day of each difficulty change → the mode from that day on. */
        public final TreeMap<Long, PetEngine.Mode> modes = new TreeMap<>();

        public Pet(String species, String name, long hatchDay) {
            this.species = species;
            this.name = cleanName(name);
            this.hatchDay = hatchDay;
        }

        /** The difficulty from {@code today} on; days already lived keep theirs. */
        public void setMode(long today, PetEngine.Mode mode) {
            if (PetEngine.modeOn(modes, today) == mode && !modes.isEmpty())
                return;
            modes.put(today, mode);
        }

        public PetEngine.Mode modeOn(long day) {
            return PetEngine.modeOn(modes, day);
        }
    }

    private PetStore() { }

    /** One line, no control characters, at most {@link #MAX_NAME} characters. */
    static String cleanName(String name) {
        if (name == null)
            return "";
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < name.length() && sb.length() < MAX_NAME; i++) {
            char c = name.charAt(i);
            sb.append(Character.isISOControl(c) ? ' ' : c);
        }
        return sb.toString().trim();
    }

    static String encode(Pet pet) {
        StringBuilder sb = new StringBuilder(MAGIC).append('\n');
        sb.append("species ").append(pet.species).append('\n');
        sb.append("hatch ").append(pet.hatchDay).append('\n');
        sb.append("name ").append(cleanName(pet.name)).append('\n');
        for (java.util.Map.Entry<Long, PetEngine.Mode> m : pet.modes.entrySet())
            sb.append("mode ").append(m.getKey()).append(' ').append(m.getValue().code).append('\n');
        for (PetLedger.Day d : pet.ledger.values())
            sb.append("day ").append(d.epochDay).append(' ').append(d.steps).append(' ').append(d.goal).append('\n');
        return sb.toString();
    }

    /** The pet in {@code text}, or null if it is not a pet file or lacks species or hatch day. */
    static Pet decode(String text) {
        if (text == null)
            return null;
        String[] lines = text.split("\n");
        if (lines.length == 0 || !MAGIC.equals(lines[0].trim()))
            return null;
        String species = null, name = "";
        Long hatch = null;
        TreeMap<Long, PetLedger.Day> days = new TreeMap<>();
        TreeMap<Long, PetEngine.Mode> modes = new TreeMap<>();
        for (int i = 1; i < lines.length; i++) {
            String line = lines[i];
            int sp = line.indexOf(' ');
            if (sp <= 0)
                continue;
            String key = line.substring(0, sp), rest = line.substring(sp + 1);
            try {
                switch (key) {
                    case "species": species = rest.trim(); break;
                    case "name": name = rest; break;
                    case "hatch": hatch = Long.parseLong(rest.trim()); break;
                    case "mode": {
                        String[] f = rest.trim().split(" ");
                        PetEngine.Mode m = f.length == 2 ? PetEngine.Mode.fromCode(f[1]) : null;
                        if (m != null)
                            modes.put(Long.parseLong(f[0]), m);
                        break;
                    }
                    case "day": {
                        String[] f = rest.trim().split(" ");
                        if (f.length < 3) break;
                        long day = Long.parseLong(f[0]);
                        int steps = Integer.parseInt(f[1]), goal = Integer.parseInt(f[2]);
                        if (steps >= 0)
                            days.put(day, new PetLedger.Day(day, steps, goal));
                        break;
                    }
                    default: break;
                }
            } catch (NumberFormatException ignored) {
                // a damaged line: skip it, keep the rest
            }
        }
        if (species == null || species.isEmpty() || hatch == null)
            return null;
        Pet pet = new Pet(species, name, hatch);
        pet.ledger.putAll(days);
        pet.modes.putAll(modes);
        return pet;
    }

    /** The saved pet, or null when there is none (or the file is not readable as one). */
    public static Pet load(File dir) {
        File f = new File(dir, FILE_NAME);
        if (!f.isFile())
            return null;
        try (InputStream in = new FileInputStream(f)) {
            ByteArrayOutputStream bos = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
            int n;
            while ((n = in.read(buf)) > 0)
                bos.write(buf, 0, n);
            return decode(new String(bos.toByteArray(), StandardCharsets.UTF_8));
        } catch (IOException e) {
            return null;
        }
    }

    /** Writes the pet atomically: a temporary file, synced, then renamed over the old one. */
    public static void save(File dir, Pet pet) throws IOException {
        File tmp = new File(dir, FILE_NAME + ".tmp");
        File dst = new File(dir, FILE_NAME);
        try (FileOutputStream out = new FileOutputStream(tmp)) {
            out.write(encode(pet).getBytes(StandardCharsets.UTF_8));
            out.getFD().sync();
        }
        if (!tmp.renameTo(dst)) {
            tmp.delete();
            throw new IOException("could not replace " + dst);
        }
    }

    /** Removes the pet (a new one can then hatch). */
    public static boolean delete(File dir) {
        return new File(dir, FILE_NAME).delete();
    }
}
