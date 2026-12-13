package com.example.dialsender.ble;

import android.content.Context;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * The Fogg firmware patches: those the app carries (assets/patches/index.json, from
 * firmware/patches/make.py) and newer ones published to GitHub Pages (firmware/patches/publish.py,
 * workflow firmware-pages-deploy.yml).
 *
 * <p>A published index is trusted only as {@link FoggStore}'s is: signed with the same key, a serial not
 * lower than the last one accepted, and every {@code .fpatch} checked against its SHA-256. The patch then
 * still has to rebuild the exact firmware its {@code result_sha256} names ({@link FoggPatch}). For each
 * patch id the newest Fogg version wins; on a tie the carried copy is used (nothing to download).
 */
public final class FoggPatches {
    public static final String BASE_URL = "https://migueldlm.github.io/Fogg/firmware/";
    public static final int FORMAT = 1;
    private static final int MAX_INDEX = 256 * 1024;
    private static final int MAX_PATCH = 4 * 1024 * 1024;

    private FoggPatches() {}

    public static final class Entry {
        public final String id, flag, variant, file, oemSha256, oemVersion, resultSha256, sha256;
        /** "1.0.0", or "" for a patch made before numbered versions. */
        public final String foggVersion;
        /** The code the firmware announces in 07FE (firmware/patches/make.py VARIANTS), -1 if unknown. */
        public final int variantCode;
        public final String notes;
        public final List<String> languages;
        /** From the published index (downloaded), not from the app's assets. */
        public final boolean remote;

        Entry(JSONObject o, boolean remote) throws Exception {
            id = o.getString("id");
            flag = o.getString("flag");
            variant = o.getString("variant");
            file = o.getString("file");
            oemSha256 = o.getString("oem_sha256");
            oemVersion = o.getString("oem_version");
            resultSha256 = o.getString("result_sha256");
            sha256 = o.optString("sha256", "").toLowerCase(Locale.ROOT);
            foggVersion = o.optString("fogg_version", "");
            variantCode = o.optInt("variant_code", -1);
            notes = o.optString("notes", "");
            languages = new ArrayList<>();
            JSONArray l = o.getJSONArray("languages");
            for (int i = 0; i < l.length(); i++) languages.add(l.getString(i));
            this.remote = remote;
            if (!file.matches("[A-Za-z0-9_]+/[A-Za-z0-9_.-]+\\.fpatch") || file.contains("..")) {
                throw new IOException("bad file name " + file);
            }
            if (remote && !sha256.matches("[0-9a-f]{64}")) throw new IOException("bad sha256 for " + file);
            if (!foggVersion.isEmpty() && !foggVersion.matches("\\d{1,3}\\.\\d{1,3}\\.\\d{1,3}")) {
                throw new IOException("bad fogg_version " + foggVersion);
            }
        }
    }

    /** A verified published index. */
    public static final class Index {
        public final int serial;
        public final List<Entry> patches;

        Index(int serial, List<Entry> patches) {
            this.serial = serial;
            this.patches = patches;
        }
    }

    /** Orders "MAJOR.MINOR.PATCH" versions; "" (unnumbered) is older than any number. */
    public static int compareVersions(String a, String b) {
        if (a.isEmpty() || b.isEmpty()) return Boolean.compare(!a.isEmpty(), !b.isEmpty());
        String[] x = a.split("\\."), y = b.split("\\.");
        for (int i = 0; i < 3; i++) {
            int c = Integer.compare(Integer.parseInt(x[i]), Integer.parseInt(y[i]));
            if (c != 0) return c;
        }
        return 0;
    }

    public static List<Entry> parse(String json) throws Exception {
        return parse(new JSONObject(json), false);
    }

    private static List<Entry> parse(JSONObject o, boolean remote) throws Exception {
        List<Entry> out = new ArrayList<>();
        JSONArray a = o.getJSONArray("patches");
        for (int i = 0; i < a.length(); i++) out.add(new Entry(a.getJSONObject(i), remote));
        return out;
    }

    /** The published index, if signed by {@code publicKeyB64} and not older than {@code minSerial}. */
    public static Index verify(byte[] json, byte[] sig, String publicKeyB64, int minSerial) throws IOException {
        if (json == null || sig == null) throw new IOException("index or signature missing");
        if (!FoggStore.signatureOk(json, sig, publicKeyB64)) throw new IOException("the index signature is not valid");
        try {
            JSONObject o = new JSONObject(new String(json, StandardCharsets.UTF_8));
            if (o.getInt("format") != FORMAT) throw new IOException("index format " + o.getInt("format"));
            int serial = o.getInt("serial");
            if (serial < minSerial) throw new IOException("index " + serial + " is older than " + minSerial);
            return new Index(serial, parse(o, true));
        } catch (IOException e) {
            throw e;
        } catch (Exception e) {
            throw new IOException("index: " + e.getMessage());
        }
    }

    /** Per patch id, the newest Fogg version; the carried one on a tie. Order: carried first. */
    public static List<Entry> merge(List<Entry> carried, List<Entry> published) {
        Map<String, Entry> m = new LinkedHashMap<>();
        for (Entry e : carried) m.put(e.id, e);
        for (Entry e : published) {
            Entry c = m.get(e.id);
            if (c == null || compareVersions(e.foggVersion, c.foggVersion) > 0) m.put(e.id, e);
        }
        return new ArrayList<>(m.values());
    }

    /** The newest patch of the given variant code, or {@code null}. */
    public static Entry forVariant(List<Entry> list, int variantCode) {
        for (Entry e : list) if (e.variantCode == variantCode && variantCode > 0) return e;
        return null;
    }

    // ------------------------------------------------------------------ app storage and network

    private static File cacheDir(Context c) {
        return new File(c.getFilesDir(), "fogg_patches");
    }

    private static List<Entry> carried(Context c) {
        try (InputStream in = c.getAssets().open("patches/index.json")) {
            return parse(new String(readAll(in), StandardCharsets.UTF_8));
        } catch (Exception e) {
            return new ArrayList<>();
        }
    }

    private static Index cached(Context c) {
        File d = cacheDir(c);
        try {
            return verify(FoggStore.readFile(new File(d, "index.json")), FoggStore.readFile(new File(d, "index.json.sig")),
                    FoggStore.PUBLIC_KEY, 0);
        } catch (IOException e) {
            return null;
        }
    }

    /**
     * The patches for a model ({@code mFirmwareFlag}, without any "&lt;&gt;" name override): the carried
     * ones merged with the last published index accepted. No network: see {@link #refresh}.
     */
    public static List<Entry> forFlag(Context c, String flag) {
        Index idx = cached(c);
        List<Entry> all = merge(carried(c), idx == null ? new ArrayList<>() : idx.patches);
        List<Entry> out = new ArrayList<>();
        for (Entry e : all) if (e.flag.equals(flag)) out.add(e);
        return out;
    }

    /**
     * Downloads the published index and keeps it if it verifies (blocking). Returns {@code false} and the
     * reason in {@code why} when it could not; what was accepted before stays.
     */
    public static boolean refresh(Context c, StringBuilder why) {
        Index old = cached(c);
        try {
            byte[] json = null, sig = null;
            IOException last = null;
            // The index and its signature are two files on a CDN: right after a release one can be
            // served new and the other old for a moment. One more try before giving up.
            for (int attempt = 0; attempt < 2; attempt++) {
                try {
                    json = FoggStore.get(BASE_URL + "index.json", MAX_INDEX);
                    sig = FoggStore.get(BASE_URL + "index.json.sig", 1024);
                    verify(json, sig, FoggStore.PUBLIC_KEY, old == null ? 0 : old.serial);
                    last = null;
                    break;
                } catch (IOException e) {
                    last = e;
                    if (attempt == 0) {
                        try {
                            Thread.sleep(1500);
                        } catch (InterruptedException ie) {
                            Thread.currentThread().interrupt();
                            break;
                        }
                    }
                }
            }
            if (last != null) throw last;
            File d = cacheDir(c);
            d.mkdirs();
            FoggStore.writeFile(new File(d, "index.json"), json);
            FoggStore.writeFile(new File(d, "index.json.sig"), sig);
            return true;
        } catch (IOException e) {
            if (why != null) why.append(e.getMessage());
            return false;
        }
    }

    /** The patch bytes: from the assets, or downloaded (kept by hash); checked against the index's SHA-256. */
    public static byte[] load(Context c, Entry e) throws Exception {
        byte[] d;
        if (!e.remote) {
            try (InputStream in = c.getAssets().open("patches/" + e.file)) {
                d = readAll(in);
            }
        } else {
            File f = new File(cacheDir(c), e.sha256 + ".fpatch");
            d = FoggStore.readFile(f);
            if (d == null || !FoggPatch.hex(FoggPatch.sha256(d)).equals(e.sha256)) {
                d = FoggStore.get(BASE_URL + e.file, MAX_PATCH);
                if (FoggPatch.hex(FoggPatch.sha256(d)).equals(e.sha256)) FoggStore.writeFile(f, d);
            }
        }
        if (!e.sha256.isEmpty() && !FoggPatch.hex(FoggPatch.sha256(d)).equals(e.sha256)) {
            throw new IOException(e.file + ": SHA-256 differs from the index");
        }
        return d;
    }

    static byte[] readAll(InputStream in) throws java.io.IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[16384];
        int n;
        while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
        return out.toByteArray();
    }
}
