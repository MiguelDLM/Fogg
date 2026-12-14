package com.example.dialsender.ble;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Locale;

/**
 * The Fogg dial store, published from the repository (dial-store/tools/store.py, GitHub Actions workflow
 * dial-store-pages-deploy.yml) to GitHub Pages under /dials.
 *
 * <p>Same trust rules as the app store ({@link FoggStore}), with the same key:
 * <ul>
 *   <li>{@code index.json} must carry a valid ECDSA P-256 / SHA-256 signature by the store key and say
 *       {@code "kind": "dials"} (an app index signed by the same key is not a dial index);</li>
 *   <li>its {@code serial} may not be lower than the highest this phone has accepted;</li>
 *   <li>every {@code .bin} and preview must hash to the index's SHA-256, and the {@code .bin} must have the
 *       header the firmware loads (firmware/docs/03-watchfaces.md section 3) and fit the dial slot.</li>
 * </ul>
 * The download is a plain GET of public files: nothing about the user or the watch is sent.
 */
public final class DialStore {
    public static final String BASE_URL = "https://migueldlm.github.io/Fogg/dials/";
    public static final int FORMAT = 1;
    /** The custom dial slot at 0x4A4000: 0xF0000 bytes. */
    public static final int SLOT = 0xF0000;
    private static final int MAX_INDEX = 256 * 1024;
    private static final int MAX_PREVIEW = 512 * 1024;

    private DialStore() {}

    /** One dial of the index. */
    public static final class Dial {
        public final String id, name, author, about, aboutEs, file, sha256, preview, previewSha256;
        /** The animated preview (WebP) of a dial with an animation, else null. */
        public final String previewAnim, previewAnimSha256;
        /** The Fogg firmware that draws this dial as designed ("1.1.0": inclined numbers), else null. */
        public final String foggMin;
        /** What the dial does beyond the time ("dual": two time zones), for a badge. Unknown names are
         *  kept (a newer index), the app shows only those it knows. */
        public final List<String> features;
        /** Variants of one design share a family (null: none); the store shows them as one tile with a
         *  selector of their labels. */
        public final String family, variant, variantEs;
        public final int version, screen, size;

        Dial(JSONObject o) throws Exception {
            id = o.getString("id");
            name = o.getString("name");
            version = o.getInt("version");
            author = o.optString("author", "");
            screen = o.getInt("screen");
            about = o.optString("about", "");
            aboutEs = o.optString("about_es", "");
            file = o.getString("file");
            size = o.getInt("size");
            sha256 = o.getString("sha256").toLowerCase(Locale.ROOT);
            preview = o.getString("preview");
            previewSha256 = o.getString("preview_sha256").toLowerCase(Locale.ROOT);
            previewAnim = o.has("preview_anim") ? o.getString("preview_anim") : null;
            previewAnimSha256 = previewAnim == null ? null
                    : o.getString("preview_anim_sha256").toLowerCase(Locale.ROOT);
            foggMin = o.has("fogg") ? o.getString("fogg") : null;
            List<String> fs = new ArrayList<>();
            JSONArray fa = o.optJSONArray("features");
            if (fa != null) for (int i = 0; i < fa.length(); i++) fs.add(fa.getString(i));
            features = Collections.unmodifiableList(fs);
            String fam = o.optString("family", ""), var = o.optString("variant", "");
            // A family without its label is no family (the dial is still listed on its own).
            boolean grouped = fam.matches("[a-z0-9]+(-[a-z0-9]+)*") && !var.isEmpty();
            family = grouped ? fam : null;
            variant = grouped ? var : null;
            variantEs = grouped ? o.optString("variant_es", var) : null;
            if (foggMin != null && !foggMin.matches("\\d{1,3}\\.\\d{1,3}\\.\\d{1,3}"))
                throw new IOException("bad fogg version " + foggMin);
            if (previewAnim != null && (!previewAnim.equals(id + "-" + version + ".webp")
                    || !previewAnimSha256.matches("[0-9a-f]{64}")))
                throw new IOException("bad animated preview " + previewAnim);
            if (!id.matches("[a-z0-9]+(-[a-z0-9]+)*")) throw new IOException("bad dial id " + id);
            if (!file.equals(id + "-" + version + ".bin")) throw new IOException("bad file name " + file);
            if (!preview.equals(id + "-" + version + ".png")) throw new IOException("bad preview name " + preview);
            if (!sha256.matches("[0-9a-f]{64}") || !previewSha256.matches("[0-9a-f]{64}"))
                throw new IOException("bad sha256 for " + file);
            if (size <= 0 || size > SLOT) throw new IOException(file + ": size " + size);
        }

        /** The variant's label in the phone's language ("2 zones" / "2 zonas"), or null. */
        public String variant(boolean spanish) {
            return spanish && variantEs != null && !variantEs.isEmpty() ? variantEs : variant;
        }

        public boolean has(String feature) {
            return features.contains(feature);
        }

        /** The description in the phone's language. */
        public String about(boolean spanish) {
            return spanish && !aboutEs.isEmpty() ? aboutEs : about;
        }

        /**
         * The file name in the phone's dial list (files/user_dials/), which shows names without ".bin":
         * "Time Circuits.bin".
         */
        public String localName() {
            String n = name.replaceAll("[^\\p{L}\\p{N} ._-]", "").trim();
            return (n.isEmpty() || n.startsWith(".") ? id : n) + ".bin";
        }
    }

    /** A verified index. */
    public static final class Index {
        public final int serial;
        public final List<Dial> dials;

        Index(int serial, List<Dial> dials) {
            this.serial = serial;
            this.dials = Collections.unmodifiableList(dials);
        }

        public Dial byId(String id) {
            for (Dial d : dials) if (d.id.equals(id)) return d;
            return null;
        }
    }

    // ------------------------------------------------------------------ verification (pure, tested)

    /**
     * Whether a watch draws the dial as designed, so the store lists it: a dial without foggMin on every
     * watch; one with foggMin only on a Fogg firmware at least that version. {@code watchFogg} is the
     * watch's Fogg version, null for stock firmware (or a watch never seen); {@code devBuild} = a
     * hand-built Fogg firmware, which does not say which mods it has (given the benefit of the doubt).
     */
    /**
     * The tiles of the store: each dial on its own, except variants of one family, which share a tile
     * placed where the first of them is. Order is kept.
     */
    public static List<List<Dial>> tiles(List<Dial> dials) {
        List<List<Dial>> out = new ArrayList<>();
        java.util.Map<String, List<Dial>> byFamily = new java.util.HashMap<>();
        for (Dial d : dials) {
            if (d.family == null) {
                out.add(Collections.singletonList(d));
                continue;
            }
            List<Dial> g = byFamily.get(d.family);
            if (g == null) {
                g = new ArrayList<>();
                byFamily.put(d.family, g);
                out.add(g);
            }
            g.add(d);
        }
        return out;
    }

    public static boolean draws(Dial d, String watchFogg, boolean devBuild) {
        if (d.foggMin == null) return true;
        if (devBuild) return true;
        return watchFogg != null && FoggPatches.compareVersions(watchFogg, d.foggMin) >= 0;
    }

    /**
     * The index, if it is a dial index signed by {@code publicKeyB64} and not older than {@code minSerial};
     * otherwise an {@link IOException} that says why.
     */
    public static Index verify(byte[] json, byte[] sig, String publicKeyB64, int minSerial) throws IOException {
        if (json == null || sig == null) throw new IOException("index or signature missing");
        if (!FoggStore.signatureOk(json, sig, publicKeyB64)) throw new IOException("the index signature is not valid");
        try {
            JSONObject o = new JSONObject(new String(json, StandardCharsets.UTF_8));
            if (o.getInt("format") != FORMAT) throw new IOException("index format " + o.getInt("format"));
            if (!"dials".equals(o.optString("kind"))) throw new IOException("not a dial index");
            int serial = o.getInt("serial");
            if (serial < minSerial) throw new IOException("index " + serial + " is older than " + minSerial);
            JSONArray a = o.getJSONArray("dials");
            List<Dial> dials = new ArrayList<>();
            for (int i = 0; i < a.length(); i++) {
                Dial d = new Dial(a.getJSONObject(i));
                for (Dial e : dials) if (e.id.equals(d.id)) throw new IOException("dial " + d.id + " twice");
                dials.add(d);
            }
            return new Index(serial, dials);
        } catch (IOException e) {
            throw e;
        } catch (Exception e) {
            throw new IOException("index: " + e.getMessage());
        }
    }

    /** Problem with a dial file's header, or {@code null} when the firmware would load it. */
    public static String headerProblem(byte[] d) {
        if (d == null || d.length < 4) return "too short";
        if (d.length > SLOT) return "larger than the dial slot";
        int elements = d[2] & 0xFF, format = d[3] & 0xFF;
        int pl = (d[0] & 0xFF) | (d[1] & 0xFF) << 8;
        // dial_bin_load_header: byte 3 <= 2 and fewer than 25 elements, else nothing is drawn.
        if (format > 2 || elements == 0 || elements >= 25) return "not a dial (header)";
        if (4L + elements * 20L + pl * 4L > d.length) return "truncated";
        // Each descriptor: image offset inside the file, a size that fits the screen, 1..24 frames and
        // a known element type (low 7 bits; bit 7 = alpha), the Fogg ones included. Keeps other .bin files (UI packs, flash
        // dumps) from passing for a dial.
        for (int i = 0; i < elements; i++) {
            int o = 4 + i * 20;
            long off = (d[o] & 0xFFL) | (d[o + 1] & 0xFFL) << 8 | (d[o + 2] & 0xFFL) << 16 | (d[o + 3] & 0xFFL) << 24;
            int w = (d[o + 6] & 0xFF) | (d[o + 7] & 0xFF) << 8;
            int h = (d[o + 8] & 0xFF) | (d[o + 9] & 0xFF) << 8;
            int frames = d[o + 14] & 0xFF, type = d[o + 15] & 0x7F;
            if (off < 4L + elements * 20L + pl * 4L || off >= d.length) return "element " + i + ": offset";
            if (w == 0 || h == 0 || w > 466 || h > 466) return "element " + i + ": size";
            if (frames == 0 || frames > 24) return "element " + i + ": frames";
            // 0x01..0x2A: the firmware's own types; 0x30..0x36: the second time zone of the Fogg
            // firmware's dial-ext mod (BLK_ZONE*, 0x35 / 0x36 its hands; stock firmware skips them).
            if (type == 0 || (type > 0x2A && (type < 0x30 || type > 0x36))) return "element " + i + ": type";
        }
        return null;
    }

    /** The dial's bytes, if they are those the index lists. */
    public static byte[] checkDial(Dial dial, byte[] d) throws IOException {
        if (d == null) throw new IOException(dial.file + ": not downloaded");
        if (!FoggPatch.hex(FoggPatch.sha256(d)).equals(dial.sha256))
            throw new IOException(dial.file + ": SHA-256 differs from the index");
        if (d.length != dial.size) throw new IOException(dial.file + ": size differs from the index");
        String bad = headerProblem(d);
        if (bad != null) throw new IOException(dial.file + ": " + bad);
        return d;
    }

    /** The preview's bytes, if they are those the index lists. */
    public static byte[] checkPreview(Dial dial, byte[] d) throws IOException {
        if (d == null) throw new IOException(dial.preview + ": not downloaded");
        if (!FoggPatch.hex(FoggPatch.sha256(d)).equals(dial.previewSha256))
            throw new IOException(dial.preview + ": SHA-256 differs from the index");
        return d;
    }

    // ------------------------------------------------------------------ network and cache (blocking)

    /**
     * The newest verified index: downloaded, or the last one accepted (in {@code cacheDir}) when offline or
     * when the download does not verify. {@code null} when there is neither.
     */
    public static Index load(File cacheDir, StringBuilder why) {
        Index cached = cached(cacheDir);
        File j = new File(cacheDir, "index.json"), s = new File(cacheDir, "index.json.sig");
        int minSerial = cached == null ? 0 : cached.serial;
        try {
            // Mirrors in turn (FoggStore.MIRRORS): a network that cannot reach GitHub Pages still gets
            // the signed index from another copy.
            return FoggStore.getSigned("dials/index.json", MAX_INDEX, (json, sig) -> {
                Index fresh = verify(json, sig, FoggStore.PUBLIC_KEY, minSerial);
                cacheDir.mkdirs();
                FoggStore.writeFile(j, json);
                FoggStore.writeFile(s, sig);
                return fresh;
            });
        } catch (IOException e) {
            if (why != null) why.append(e.getMessage());
            return cached;
        }
    }

    /** The last index accepted (no network), or {@code null}. */
    public static Index cached(File cacheDir) {
        try {
            return verify(FoggStore.readFile(new File(cacheDir, "index.json")),
                    FoggStore.readFile(new File(cacheDir, "index.json.sig")), FoggStore.PUBLIC_KEY, 0);
        } catch (IOException e) {
            return null;
        }
    }

    /** The dial's .bin from the store, checked against the index; kept in {@code cacheDir} by hash. */
    public static byte[] fetchDial(Dial dial, File cacheDir) throws IOException {
        return fetch(dial.file, dial.sha256 + ".bin", SLOT, cacheDir, d -> checkDial(dial, d));
    }

    /** The dial's preview (PNG) from the store, checked against the index; cached by hash. */
    public static byte[] fetchPreview(Dial dial, File cacheDir) throws IOException {
        return fetch(dial.preview, dial.previewSha256 + ".png", MAX_PREVIEW, cacheDir, d -> checkPreview(dial, d));
    }

    /** The dial's animated preview (WebP), checked against the index; cached by hash. Null if it has none. */
    public static byte[] fetchPreviewAnim(Dial dial, File cacheDir) throws IOException {
        if (dial.previewAnim == null) return null;
        return fetch(dial.previewAnim, dial.previewAnimSha256 + ".webp", MAX_PREVIEW, cacheDir, d -> {
            if (!FoggPatch.hex(FoggPatch.sha256(d)).equals(dial.previewAnimSha256))
                throw new IOException(dial.previewAnim + ": SHA-256 differs from the index");
            return d;
        });
    }

    private interface Check {
        byte[] apply(byte[] d) throws IOException;
    }

    private static byte[] fetch(String remote, String local, int max, File cacheDir, Check check) throws IOException {
        File f = new File(cacheDir, local);
        byte[] d = FoggStore.readFile(f);
        if (d != null) {
            try {
                return check.apply(d);
            } catch (IOException e) {
                f.delete();
            }
        }
        d = FoggStore.getChecked("dials/" + remote, max, check::apply);
        cacheDir.mkdirs();
        FoggStore.writeFile(f, d);
        return d;
    }
}
