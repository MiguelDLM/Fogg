package com.example.dialsender.update;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * A published release of the app, as GitHub's "latest release" API gives it
 * ({@code GET /repos/MiguelDLM/Fogg/releases/latest}), and the version arithmetic to compare it.
 *
 * Releases are made by .github/workflows/android-release.yml from a tag {@code vX.Y.Z}: the APK
 * ({@code dial-sender-vX.Y.Z.apk}) is the release's asset and the app's versionName is X.Y.Z.
 */
public final class AppRelease {

    public final String tag, version, name, notes, htmlUrl;
    /** The APK asset; null when the release has none. */
    public final String apkUrl, apkName;
    public final long apkSize;
    /** SHA-256 of the APK in lowercase hex, when GitHub gives it ({@code "digest": "sha256:…"}); else null. */
    public final String apkSha256;

    AppRelease(String tag, String name, String notes, String htmlUrl, String apkUrl, String apkName,
               long apkSize, String apkSha256) {
        this.tag = tag;
        this.version = stripV(tag);
        this.name = name;
        this.notes = notes;
        this.htmlUrl = htmlUrl;
        this.apkUrl = apkUrl;
        this.apkName = apkName;
        this.apkSize = apkSize;
        this.apkSha256 = apkSha256;
    }

    /** The release in a "latest release" API answer. Drafts and prereleases are not offered. */
    public static AppRelease parse(String json) throws JSONException {
        JSONObject o = new JSONObject(json);
        if (o.optBoolean("draft") || o.optBoolean("prerelease"))
            throw new JSONException("not a published release");
        String tag = o.getString("tag_name");
        String apkUrl = null, apkName = null, sha = null;
        long size = 0;
        JSONArray assets = o.optJSONArray("assets");
        for (int i = 0; assets != null && i < assets.length(); i++) {
            JSONObject a = assets.getJSONObject(i);
            String n = a.optString("name", "");
            if (!n.toLowerCase(java.util.Locale.ROOT).endsWith(".apk") || !"uploaded".equals(a.optString("state", "uploaded")))
                continue;
            apkName = n;
            apkUrl = a.getString("browser_download_url");
            size = a.optLong("size", 0);
            String d = a.optString("digest", "");
            sha = d.startsWith("sha256:") && d.length() == 7 + 64 ? d.substring(7).toLowerCase(java.util.Locale.ROOT) : null;
            break;
        }
        return new AppRelease(tag, o.optString("name", tag), o.optString("body", ""), o.optString("html_url", ""),
                apkUrl, apkName, size, sha);
    }

    /** Whether this release is newer than the installed {@code installedVersion}. */
    public boolean isNewerThan(String installedVersion) {
        return compare(version, installedVersion) > 0;
    }

    static String stripV(String v) {
        String t = v == null ? "" : v.trim();
        return t.startsWith("v") || t.startsWith("V") ? t.substring(1) : t;
    }

    /**
     * Compares dotted versions numerically ("0.10" > "0.9", "0.9" == "0.9.0"); a leading "v" and a
     * suffix after '-' or '+' are ignored ("0.9.0-beta" counts as 0.9.0). Non-numbers count as 0.
     */
    public static int compare(String a, String b) {
        String[] x = core(a), y = core(b);
        for (int i = 0; i < Math.max(x.length, y.length); i++) {
            long p = i < x.length ? num(x[i]) : 0, q = i < y.length ? num(y[i]) : 0;
            if (p != q)
                return p < q ? -1 : 1;
        }
        return 0;
    }

    /**
     * The versionCode a version gets in the release build (app/build.gradle does the same):
     * major * 10000 + minor * 100 + patch, each part capped at 99.
     */
    public static int versionCode(String version) {
        String[] c = core(version);
        long code = 0;
        for (int i = 0; i < 3; i++)
            code = code * 100 + Math.min(99, i < c.length ? num(c[i]) : 0);
        return (int) code;
    }

    private static String[] core(String v) {
        String t = stripV(v);
        int cut = t.length();
        for (char c : new char[] { '-', '+', ' ' }) {
            int i = t.indexOf(c);
            if (i >= 0 && i < cut)
                cut = i;
        }
        t = t.substring(0, cut);
        return t.isEmpty() ? new String[0] : t.split("\\.");
    }

    private static long num(String s) {
        try {
            return Long.parseLong(s.trim());
        } catch (NumberFormatException e) {
            return 0;
        }
    }
}
