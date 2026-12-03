package com.example.dialsender;

/**
 * Watch apps that have a phone side (a "companion"): the screen of this app that manages what the watch
 * app shows, by the app's store id. A store app that needs one ships with it in the same release.
 */
public final class FoggCompanions {
    private FoggCompanions() {}

    /** The companion screen of the watch app {@code appId}, or {@code null} when it has none. */
    public static Class<?> forApp(int appId) {
        switch (appId) {
            case com.example.dialsender.ble.FoggNotes.APP_ID: return NotesActivity.class;
            case com.example.dialsender.ble.FoggRadar.APP_ID: return RadarActivity.class;
            case com.example.dialsender.pet.PetAccess.APP_ID: return PetActivity.class;
            default: return null;
        }
    }
}
