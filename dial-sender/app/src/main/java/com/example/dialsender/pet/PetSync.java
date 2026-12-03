package com.example.dialsender.pet;

import android.content.Context;
import android.content.SharedPreferences;
import android.util.Log;

import java.io.IOException;
import java.util.TimeZone;

/**
 * Feeds the pet's ledger from the health data the app already synced. Runs after every health sync,
 * in the background too (HealthSyncScheduler); does nothing until a pet exists.
 */
public final class PetSync {

    private static final String TAG = "PetSync";
    static final String PREFS = "dial_sender_prefs";
    static final String PREF_STEPS = "health_steps";
    static final String PREF_GOAL = "goal_steps";

    private PetSync() { }

    /** Folds the app's synced steps and current goal into {@code pet}'s ledger; true if it changed. */
    public static boolean mergeInto(Context context, PetStore.Pet pet) {
        SharedPreferences prefs = context.getApplicationContext().getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        TimeZone tz = TimeZone.getDefault();
        long today = PetLedger.localDay(System.currentTimeMillis() / 1000L, tz);
        return PetLedger.merge(pet.ledger, PetLedger.stepsPerDay(prefs.getString(PREF_STEPS, ""), tz),
                today, userGoal(context));
    }

    /** The step goal set in the app (and on the watch, 0207). */
    public static int userGoal(Context context) {
        return context.getApplicationContext().getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .getInt(PREF_GOAL, PetLedger.DEFAULT_GOAL);
    }

    /**
     * Merges the synced steps into the pet's ledger. Returns whether the pet file changed. Does nothing
     * unless {@link PetAccess} last found a Fogg watch with the pet app.
     */
    public static boolean update(Context context) {
        Context app = context.getApplicationContext();
        if (!PetAccess.isAllowed(app))
            return false;
        PetStore.Pet pet = PetStore.load(app.getFilesDir());
        if (pet == null)
            return false;
        if (!mergeInto(app, pet))
            return false;
        try {
            PetStore.save(app.getFilesDir(), pet);
            return true;
        } catch (IOException e) {
            Log.w(TAG, "could not save the pet", e);
            return false;
        }
    }
}
