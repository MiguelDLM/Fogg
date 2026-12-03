package com.example.dialsender.pet;

import android.content.Context;
import android.content.SharedPreferences;

import com.example.dialsender.R;
import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.FoggAppData;

import java.io.IOException;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.TimeZone;

/**
 * What the watch shows: the pet as {@link PetEngine} has it today, with its sprite and a label in the
 * app's language, sent as the Mascota app's data ({@link PetWatchData}).
 *
 * Sending erases and writes the watch's flash and takes a few seconds of radio (~26 KB), so it is sent
 * only when the bytes differ from the last ones the watch accepted, or when the app sits at another
 * store address (reinstalled: its data is gone). The state changes once a day at most (the day's close,
 * the pet one day older), plus whatever the user changes on the phone.
 */
public final class PetWatch {

    static final String PREFS = "pet_watch";
    static final String K_SENT_HASH = "sent_hash";
    static final String K_SENT_ADDR = "sent_addr";

    public interface Done {
        /** {@code error} null: sent, or nothing to send. */
        void onDone(FoggAppData.Error error, String detail);
    }

    /** The pet as of today, ready to show or send. */
    public static final class Snapshot {
        public final PetStore.Pet pet;
        public final PetSpecies species;
        public final PetEngine.State state;
        public final long today;
        public final String sprite, label;

        Snapshot(PetStore.Pet pet, PetSpecies species, PetEngine.State state, long today, String sprite, String label) {
            this.pet = pet;
            this.species = species;
            this.state = state;
            this.today = today;
            this.sprite = sprite;
            this.label = label;
        }
    }

    private PetWatch() { }

    /** Today's pet, or null when there is none (or its species is not in this app). */
    public static Snapshot snapshot(Context c) {
        Context app = c.getApplicationContext();
        PetStore.Pet pet = PetStore.load(app.getFilesDir());
        if (pet == null)
            return null;
        PetSpecies sp = PetSpecies.load(app, pet.species);
        if (sp == null)
            return null;
        long today = PetLedger.localDay(System.currentTimeMillis() / 1000L, TimeZone.getDefault());
        PetEngine.State s = PetEngine.replay(pet.hatchDay, pet.ledger, pet.modes, today, null);
        String sprite = PetWatchData.spriteFor(s);
        return new Snapshot(pet, sp, s, today, sprite, label(app, s, sprite));
    }

    /** "Adulto · gordita": the stage and, when it has one, the shape it shows. */
    public static String label(Context c, PetEngine.State s, String sprite) {
        String stage = c.getResources().getStringArray(R.array.pet_stages)[s.stage.ordinal()];
        String v = PetWatchData.variantOf(sprite);
        if (v == null)
            return stage;
        int id = "chubby".equals(v) ? R.string.pet_variant_chubby
                : "athletic".equals(v) ? R.string.pet_variant_athletic : R.string.pet_variant_balanced;
        return c.getString(R.string.pet_label_fmt, stage, c.getString(id));
    }

    public static byte[] build(Context c, Snapshot snap) throws IOException {
        PetSpecies.Sprite meta = snap.species.sprites.get(snap.sprite);
        if (meta == null)
            throw new IOException("no sprite " + snap.sprite);
        String name = snap.pet.name.isEmpty() ? snap.species.name : snap.pet.name;
        return PetWatchData.encode(snap.state, snap.today, name, snap.label, meta.w, meta.h,
                snap.species.rle(c, snap.sprite));
    }

    /** Whether the watch lacks these bytes: different from the last ones sent, or a reinstalled app. */
    static boolean needsSend(Context c, byte[] data) {
        SharedPreferences p = prefs(c);
        return !sha256(data).equals(p.getString(K_SENT_HASH, null))
                || PetAccess.appAddress(c) != p.getLong(K_SENT_ADDR, -2);
    }

    /** Sends the pet if the watch needs it. {@code force} sends anyway (the user asked). */
    public static void push(Context c, boolean force, Done done) {
        Context app = c.getApplicationContext();
        Snapshot snap = snapshot(app);
        if (snap == null) {
            done.onDone(null, null);
            return;
        }
        byte[] data;
        try {
            data = build(app, snap);
        } catch (IOException e) {
            done.onDone(FoggAppData.Error.REFUSED, e.getMessage());
            return;
        }
        if (!force && !needsSend(app, data)) {
            done.onDone(null, null);
            return;
        }
        BleManager ble = BleManager.getInstance(app);
        ble.log("Pet: sending " + data.length + " B (" + snap.sprite + ")");
        new FoggAppData(ble).send(PetAccess.APP_ID, data, (err, detail) -> {
            if (err == null) {
                prefs(app).edit()
                        .putString(K_SENT_HASH, sha256(data))
                        .putLong(K_SENT_ADDR, PetAccess.appAddress(app))
                        .apply();
            }
            ble.log("Pet: " + (err == null ? "sent" : "not sent: " + err + (detail != null ? " " + detail : "")));
            done.onDone(err, detail);
        });
    }

    /** Forget what was sent: the next push sends again (a new pet, or the pet deleted). */
    public static void forgetSent(Context c) {
        prefs(c).edit().clear().apply();
    }

    static String sha256(byte[] d) {
        try {
            byte[] h = MessageDigest.getInstance("SHA-256").digest(d);
            StringBuilder sb = new StringBuilder();
            for (byte b : h)
                sb.append(String.format("%02x", b & 0xFF));
            return sb.toString();
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException(e);
        }
    }

    private static SharedPreferences prefs(Context c) {
        return c.getApplicationContext().getSharedPreferences(PREFS, Context.MODE_PRIVATE);
    }
}
