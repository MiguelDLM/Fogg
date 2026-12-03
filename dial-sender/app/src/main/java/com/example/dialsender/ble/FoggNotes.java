package com.example.dialsender.ble;

import android.content.Context;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.util.ArrayList;
import java.util.List;

/**
 * The notes of the Notas app (firmware/apps/notas): kept on the phone, which is their source, and sent
 * to the watch as Notas' data (ABI 2, {@link FoggAppData}).
 *
 * <p>Data format (firmware/apps/notas/main.c), little-endian UTF-16: u16 version 1, u16 count, then for
 * each note u16 n + n units of title, u16 m + m units of text.
 */
public final class FoggNotes {
    /** Notas' id in the store (firmware/apps/notas/app.txt). */
    public static final int APP_ID = 1;
    /** What the watch shows of each note (the rest is not sent). */
    public static final int TITLE_MAX = 64;
    public static final int BODY_MAX = 480;
    private static final String PREFS = "fogg_notes";

    private FoggNotes() {}

    public static final class Note {
        public final String title;
        public final String body;

        public Note(String title, String body) {
            this.title = title == null ? "" : title;
            this.body = body == null ? "" : body;
        }
    }

    /** The bytes Notas reads; {@code null} when they would not fit in {@code room} bytes. */
    public static byte[] encode(List<Note> notes, int room) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        u16(out, 1);
        u16(out, notes.size());
        for (Note n : notes) {
            text(out, n.title, TITLE_MAX);
            text(out, n.body, BODY_MAX);
        }
        byte[] d = out.toByteArray();
        return d.length > room ? null : d;
    }

    private static void u16(ByteArrayOutputStream out, int v) {
        out.write(v & 0xFF);
        out.write((v >>> 8) & 0xFF);
    }

    private static void text(ByteArrayOutputStream out, String s, int max) {
        int n = Math.min(s.length(), max);
        u16(out, n);
        for (int i = 0; i < n; i++) u16(out, s.charAt(i));
    }

    // ------------------------------------------------------------------ kept on the phone

    public static List<Note> load(Context c) {
        List<Note> out = new ArrayList<>();
        try {
            JSONArray a = new JSONArray(c.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString("notes", "[]"));
            for (int i = 0; i < a.length(); i++) {
                JSONObject o = a.getJSONObject(i);
                out.add(new Note(o.optString("title"), o.optString("body")));
            }
        } catch (Exception ignored) {
        }
        return out;
    }

    public static void save(Context c, List<Note> notes) {
        JSONArray a = new JSONArray();
        try {
            for (Note n : notes) a.put(new JSONObject().put("title", n.title).put("body", n.body));
        } catch (Exception ignored) {
        }
        c.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString("notes", a.toString())
                .putBoolean("synced", false).apply();
    }

    /** Whether the watch has the notes as they are now. */
    public static boolean synced(Context c) {
        return c.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean("synced", false);
    }

    public static void setSynced(Context c) {
        c.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("synced", true).apply();
    }
}
