package com.example.dialsender.ble;

import android.content.Context;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/** The Fogg patches the app carries (assets/patches/index.json, from firmware/patches/make.py). */
public final class FoggPatches {
    private FoggPatches() {}

    public static final class Entry {
        public final String id, flag, variant, file, oemSha256, oemVersion, resultSha256;
        public final List<String> languages;

        Entry(JSONObject o) throws Exception {
            id = o.getString("id");
            flag = o.getString("flag");
            variant = o.getString("variant");
            file = o.getString("file");
            oemSha256 = o.getString("oem_sha256");
            oemVersion = o.getString("oem_version");
            resultSha256 = o.getString("result_sha256");
            languages = new ArrayList<>();
            JSONArray l = o.getJSONArray("languages");
            for (int i = 0; i < l.length(); i++) languages.add(l.getString(i));
        }
    }

    public static List<Entry> parse(String json) throws Exception {
        List<Entry> out = new ArrayList<>();
        JSONArray a = new JSONObject(json).getJSONArray("patches");
        for (int i = 0; i < a.length(); i++) out.add(new Entry(a.getJSONObject(i)));
        return out;
    }

    /** The patches for a model ({@code mFirmwareFlag}, without any "&lt;&gt;" name override). */
    public static List<Entry> forFlag(Context c, String flag) {
        List<Entry> out = new ArrayList<>();
        try (InputStream in = c.getAssets().open("patches/index.json")) {
            for (Entry e : parse(new String(readAll(in), StandardCharsets.UTF_8))) {
                if (e.flag.equals(flag)) out.add(e);
            }
        } catch (Exception ignored) {
        }
        return out;
    }

    public static byte[] load(Context c, Entry e) throws Exception {
        try (InputStream in = c.getAssets().open("patches/" + e.file)) {
            return readAll(in);
        }
    }

    static byte[] readAll(InputStream in) throws java.io.IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[16384];
        int n;
        while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
        return out.toByteArray();
    }
}
