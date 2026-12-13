package com.example.dialsender;

import android.content.Context;
import android.content.SharedPreferences;

import java.util.HashSet;
import java.util.Set;

/**
 * Which dials of the library (files/user_dials) were made with the phone's editor: the Create tab lists
 * those. Every dial lives in the same folder whatever its source, so the editor records its file names
 * here; dials made before this record existed show only in the library.
 */
public final class DialLibrary {
    private static final String PREFS = "dial_library";
    private static final String CREATED = "created";

    private DialLibrary() {}

    private static SharedPreferences p(Context c) {
        return c.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
    }

    private static Set<String> created(Context c) {
        return new HashSet<>(p(c).getStringSet(CREATED, new HashSet<>()));
    }

    public static boolean isCreated(Context c, String fileName) {
        return created(c).contains(fileName);
    }

    public static void markCreated(Context c, String fileName) {
        Set<String> s = created(c);
        s.add(fileName);
        p(c).edit().putStringSet(CREATED, s).apply();
    }

    public static void renamed(Context c, String from, String to) {
        Set<String> s = created(c);
        if (s.remove(from)) {
            s.add(to);
            p(c).edit().putStringSet(CREATED, s).apply();
        }
    }

    public static void removed(Context c, String fileName) {
        Set<String> s = created(c);
        if (s.remove(fileName)) p(c).edit().putStringSet(CREATED, s).apply();
    }
}
