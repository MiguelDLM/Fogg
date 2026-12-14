package com.example.dialsender.ble;

import android.util.Base64;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.KeyFactory;
import java.security.MessageDigest;
import java.security.PublicKey;
import java.security.Signature;
import java.security.spec.X509EncodedKeySpec;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * The Fogg app store published from the repository (firmware/apps/sdk/store.py, GitHub Actions workflow
 * store-pages-deploy.yml) to GitHub Pages.
 *
 * <p>Apps are native code that runs on the watch without isolation, so nothing from the network is trusted
 * until it checks out:
 * <ul>
 *   <li>{@code index.json} must carry a valid ECDSA P-256 / SHA-256 signature by the store key, whose
 *       public half is {@link #PUBLIC_KEY} (firmware/apps/sdk/store_public.pem);</li>
 *   <li>its {@code serial} may not be lower than the highest this phone has accepted (no replay of an old
 *       index with an old, faulty app);</li>
 *   <li>every {@code .fapp} must hash to the index's SHA-256, and parse to the id and version it lists.</li>
 * </ul>
 * The download is a plain GET of public files: nothing about the user or the watch is sent.
 */
public final class FoggStore {
    public static final String BASE_URL = "https://migueldlm.github.io/Fogg/store/";
    public static final int FORMAT = 1;
    /** firmware/apps/sdk/store_public.pem, DER, base64. FoggStoreTest checks they are the same key. */
    public static final String PUBLIC_KEY =
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE4kRtk6/jS8RNy/YQOgjt5U1VhAppint5Ytr5emTkpsl5JZvZZzgzQ9wr70aTx6ZKsvajx0CC/O+FuGwnhTfafQ==";
    private static final int MAX_INDEX = 256 * 1024;
    private static final int MAX_APP = 2 * 1024 * 1024;

    private FoggStore() {}

    /** One app of the index. */
    public static final class App {
        public final int id, version, abi, size, ram;
        public final String name, about, aboutEs, file, sha256;

        App(JSONObject o) throws Exception {
            id = o.getInt("id");
            version = o.getInt("version");
            abi = o.getInt("abi");
            size = o.getInt("size");
            ram = o.getInt("ram");
            name = o.getString("name");
            about = o.optString("about", "");
            aboutEs = o.optString("about_es", "");
            file = o.getString("file");
            sha256 = o.getString("sha256").toLowerCase(java.util.Locale.ROOT);
            if (!file.matches("[A-Za-z0-9_.-]+\\.fapp")) throw new IOException("bad file name " + file);
            if (!sha256.matches("[0-9a-f]{64}")) throw new IOException("bad sha256 for " + file);
        }

        /** The description in the phone's language. */
        public String about(boolean spanish) {
            return spanish && !aboutEs.isEmpty() ? aboutEs : about;
        }
    }

    /** A verified index. */
    public static final class Index {
        public final int serial;
        public final List<App> apps;

        Index(int serial, List<App> apps) {
            this.serial = serial;
            this.apps = Collections.unmodifiableList(apps);
        }

        public App byId(int id) {
            for (App a : apps) if (a.id == id) return a;
            return null;
        }
    }

    // ------------------------------------------------------------------ verification (pure, tested)

    public static boolean signatureOk(byte[] data, byte[] sig, String publicKeyB64) {
        try {
            PublicKey k = KeyFactory.getInstance("EC")
                    .generatePublic(new X509EncodedKeySpec(Base64.decode(publicKeyB64, Base64.DEFAULT)));
            Signature s = Signature.getInstance("SHA256withECDSA");
            s.initVerify(k);
            s.update(data);
            return s.verify(sig);
        } catch (Exception e) {
            return false;
        }
    }

    /**
     * The index, if it is signed by {@code publicKeyB64} and not older than {@code minSerial}; otherwise an
     * {@link IOException} that says why.
     */
    public static Index verify(byte[] json, byte[] sig, String publicKeyB64, int minSerial) throws IOException {
        if (json == null || sig == null) throw new IOException("index or signature missing");
        if (!signatureOk(json, sig, publicKeyB64)) throw new IOException("the index signature is not valid");
        try {
            JSONObject o = new JSONObject(new String(json, StandardCharsets.UTF_8));
            if (o.getInt("format") != FORMAT) throw new IOException("index format " + o.getInt("format"));
            int serial = o.getInt("serial");
            if (serial < minSerial) throw new IOException("index " + serial + " is older than " + minSerial);
            JSONArray a = o.getJSONArray("apps");
            List<App> apps = new ArrayList<>();
            for (int i = 0; i < a.length(); i++) apps.add(new App(a.getJSONObject(i)));
            return new Index(serial, apps);
        } catch (IOException e) {
            throw e;
        } catch (Exception e) {
            throw new IOException("index: " + e.getMessage());
        }
    }

    /** The package, if its bytes are those the index lists. */
    public static FoggApps.Package checkPackage(App a, byte[] d) throws IOException {
        if (d == null) throw new IOException(a.file + ": not downloaded");
        if (!FoggPatch.hex(FoggPatch.sha256(d)).equals(a.sha256)) throw new IOException(a.file + ": SHA-256 differs from the index");
        FoggApps.Package p = FoggApps.Package.parse(d);
        if (p.appId != a.id || p.version != a.version) throw new IOException(a.file + ": id or version differs from the index");
        return p;
    }

    // ------------------------------------------------------------------ network and cache (blocking)

    /**
     * The newest verified index: downloaded, or the last one accepted (in {@code cacheDir}) when offline or
     * when the download does not verify. {@code null} when there is neither.
     */
    public static Index load(File cacheDir, StringBuilder why) {
        File j = new File(cacheDir, "index.json"), s = new File(cacheDir, "index.json.sig");
        Index cached = null;
        try {
            cached = verify(readFile(j), readFile(s), PUBLIC_KEY, 0);
        } catch (IOException ignored) {
        }
        int minSerial = cached == null ? 0 : cached.serial;
        try {
            return getSigned("store/index.json", MAX_INDEX, (json, sig) -> {
                Index fresh = verify(json, sig, PUBLIC_KEY, minSerial);
                cacheDir.mkdirs();
                writeFile(j, json);
                writeFile(s, sig);
                return fresh;
            });
        } catch (IOException e) {
            if (why != null) why.append(e.getMessage());
            return cached;
        }
    }

    /** The app's package from the store, checked against the index; kept in {@code cacheDir} by hash. */
    public static FoggApps.Package fetch(App a, File cacheDir) throws IOException {
        File f = new File(cacheDir, a.sha256 + ".fapp");
        byte[] d = readFile(f);
        if (d != null) {
            try {
                return checkPackage(a, d);
            } catch (IOException e) {
                f.delete();
            }
        }
        d = getChecked("store/" + a.file, MAX_APP, x -> {
            checkPackage(a, x);
            return x;
        });
        FoggApps.Package p = checkPackage(a, d);
        cacheDir.mkdirs();
        writeFile(f, d);
        return p;
    }

    /**
     * Where the published files (gh-pages) can be read: GitHub Pages, the same branch raw, and jsDelivr
     * (another CDN, another network). Some mobile networks cannot reach GitHub's addresses at all; every
     * index is signed and every file checked by its hash, so any copy is as good as the first.
     */
    public static final String[] MIRRORS = {
            "https://migueldlm.github.io/Fogg/",
            "https://raw.githubusercontent.com/MiguelDLM/Fogg/gh-pages/",
            "https://cdn.jsdelivr.net/gh/MiguelDLM/Fogg@gh-pages/",
    };
    /** The mirror that answered last: tried first next time. */
    private static volatile int preferred = 0;

    public interface SignedCheck<T> {
        T apply(byte[] json, byte[] sig) throws IOException;
    }

    public interface FileCheck<T> {
        T apply(byte[] d) throws IOException;
    }

    /**
     * A signed index ({@code path} and {@code path + ".sig"}, both from the same mirror) that passes
     * {@code check}: from the first mirror where it does. A mirror that fails or serves a copy that does
     * not check (older, or caught mid-update) is skipped.
     */
    public static <T> T getSigned(String path, int max, SignedCheck<T> check) throws IOException {
        StringBuilder why = new StringBuilder();
        int start = preferred;
        for (int k = 0; k < MIRRORS.length; k++) {
            int i = (start + k) % MIRRORS.length;
            try {
                byte[] json = get(MIRRORS[i] + path, max);
                byte[] sig = get(MIRRORS[i] + path + ".sig", 1024);
                T t = check.apply(json, sig);
                preferred = i;
                return t;
            } catch (IOException e) {
                if (why.length() > 0) why.append("; ");
                why.append(e.getMessage());
            }
        }
        throw new IOException(why.toString());
    }

    /** A published file that passes {@code check}, from the first mirror where it does. */
    public static <T> T getChecked(String path, int max, FileCheck<T> check) throws IOException {
        StringBuilder why = new StringBuilder();
        int start = preferred;
        for (int k = 0; k < MIRRORS.length; k++) {
            int i = (start + k) % MIRRORS.length;
            try {
                T t = check.apply(get(MIRRORS[i] + path, max));
                preferred = i;
                return t;
            } catch (IOException e) {
                if (why.length() > 0) why.append("; ");
                why.append(e.getMessage());
            }
        }
        throw new IOException(why.toString());
    }

    static byte[] get(String url, int max) throws IOException {
        HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
        c.setConnectTimeout(6000);   // a mirror that cannot be reached gives way to the next one soon
        c.setReadTimeout(20000);
        c.setInstanceFollowRedirects(true);
        try {
            if (c.getResponseCode() != 200) throw new IOException(url + ": HTTP " + c.getResponseCode());
            try (InputStream in = c.getInputStream()) {
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                byte[] buf = new byte[8192];
                int n;
                while ((n = in.read(buf)) > 0) {
                    out.write(buf, 0, n);
                    if (out.size() > max) throw new IOException(url + ": too big");
                }
                return out.toByteArray();
            }
        } finally {
            c.disconnect();
        }
    }

    static byte[] readFile(File f) {
        try {
            return f.exists() ? WatchBackup.readFile(f) : null;
        } catch (IOException e) {
            return null;
        }
    }

    static void writeFile(File f, byte[] d) throws IOException {
        File tmp = new File(f.getPath() + ".tmp");
        try (FileOutputStream out = new FileOutputStream(tmp)) {
            out.write(d);
        }
        if (!tmp.renameTo(f)) throw new IOException("cannot write " + f.getName());
    }
}
