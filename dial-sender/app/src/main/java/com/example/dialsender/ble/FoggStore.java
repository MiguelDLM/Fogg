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
        try {
            byte[] json = get(BASE_URL + "index.json", MAX_INDEX);
            byte[] sig = get(BASE_URL + "index.json.sig", 1024);
            Index fresh = verify(json, sig, PUBLIC_KEY, cached == null ? 0 : cached.serial);
            cacheDir.mkdirs();
            writeFile(j, json);
            writeFile(s, sig);
            return fresh;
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
        d = get(BASE_URL + a.file, MAX_APP);
        FoggApps.Package p = checkPackage(a, d);
        cacheDir.mkdirs();
        writeFile(f, d);
        return p;
    }

    static byte[] get(String url, int max) throws IOException {
        HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
        c.setConnectTimeout(10000);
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

    private static byte[] readFile(File f) {
        try {
            return f.exists() ? WatchBackup.readFile(f) : null;
        } catch (IOException e) {
            return null;
        }
    }

    private static void writeFile(File f, byte[] d) throws IOException {
        File tmp = new File(f.getPath() + ".tmp");
        try (FileOutputStream out = new FileOutputStream(tmp)) {
            out.write(d);
        }
        if (!tmp.renameTo(f)) throw new IOException("cannot write " + f.getName());
    }
}
