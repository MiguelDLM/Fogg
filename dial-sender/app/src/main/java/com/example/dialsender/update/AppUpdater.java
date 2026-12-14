package com.example.dialsender.update;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;

import androidx.core.app.NotificationCompat;
import androidx.core.content.FileProvider;

import com.example.dialsender.R;
import com.example.dialsender.UpdateActivity;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.Arrays;

/**
 * Updates of the app itself from its GitHub releases, as other open-source apps do.
 *
 * - <b>Check</b>: one GET of the public "latest release" API. Nothing about the user, the phone or the
 *   watch is sent; the User-Agent is the app's name only. Unauthenticated calls allow 60 an hour per IP;
 *   this makes at most one a day on its own, plus the ones the user asks for.
 * - <b>Automatic</b>: piggybacks on HealthSyncScheduler's checkpoints (no alarm of its own), at most once
 *   per {@link #AUTO_INTERVAL_MS}, and notifies once per new version.
 * - <b>Install</b>: the APK is downloaded to the app's cache, checked (size, SHA-256 when GitHub gives
 *   it, same signing certificate as the installed app) and handed to Android's package installer, which
 *   asks the user. An APK signed with another key cannot replace the app; that is said before, not after.
 */
public final class AppUpdater {

    public static final String LATEST_URL = "https://api.github.com/repos/MiguelDLM/Fogg/releases/latest";
    public static final String RELEASES_PAGE = "https://github.com/MiguelDLM/Fogg/releases";
    static final long AUTO_INTERVAL_MS = 20 * 3600_000L;
    static final String PREFS = "app_update";
    static final String K_AUTO = "auto_check";
    static final String K_LAST_CHECK = "last_check";
    static final String K_NOTIFIED = "notified_tag";
    static final String K_LATEST = "latest_tag";
    private static final String CHANNEL = "app_updates";
    private static final int NOTIF_ID = 2101;
    private static final String USER_AGENT = "Fogg-Android";

    public interface CheckResult {
        /** On the main thread: the latest release (null on error, with {@code error} set). */
        void onResult(AppRelease latest, String error);
    }

    public interface Progress {
        void onProgress(long done, long total);
        /** On the main thread: the verified APK, or null and why. */
        void onDone(File apk, String error);
    }

    private AppUpdater() { }

    // ------------------------------------------------------------------ version of this app

    public static String installedVersion(Context c) {
        try {
            String v = c.getPackageManager().getPackageInfo(c.getPackageName(), 0).versionName;
            return v != null ? v : "0";
        } catch (PackageManager.NameNotFoundException e) {
            return "0";
        }
    }

    // ------------------------------------------------------------------ check

    public static boolean autoEnabled(Context c) {
        return prefs(c).getBoolean(K_AUTO, true);
    }

    public static void setAutoEnabled(Context c, boolean on) {
        prefs(c).edit().putBoolean(K_AUTO, on).apply();
    }

    public static long lastCheck(Context c) {
        return prefs(c).getLong(K_LAST_CHECK, 0);
    }

    /** Asks GitHub for the latest release, off the main thread. */
    public static void check(Context c, CheckResult cb) {
        Context app = c.getApplicationContext();
        Handler main = new Handler(Looper.getMainLooper());
        new Thread(() -> {
            AppRelease r = null;
            String err = null;
            try {
                r = AppRelease.parse(get(LATEST_URL));
                prefs(app).edit().putLong(K_LAST_CHECK, System.currentTimeMillis()).putString(K_LATEST, r.tag).apply();
            } catch (Exception e) {
                err = e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName();
            }
            AppRelease fr = r;
            String fe = err;
            main.post(() -> cb.onResult(fr, fe));
        }, "fogg-update-check").start();
    }

    /**
     * The automatic check: if enabled and due, asks GitHub and notifies a newer version once. Called from
     * the health checkpoints, so it adds no wake-ups of its own.
     */
    public static void maybeCheckInBackground(Context c) {
        Context app = c.getApplicationContext();
        if (!autoEnabled(app) || System.currentTimeMillis() - lastCheck(app) < AUTO_INTERVAL_MS)
            return;
        check(app, (latest, err) -> {
            if (latest == null || !latest.isNewerThan(installedVersion(app)) || latest.apkUrl == null)
                return;
            if (latest.tag.equals(prefs(app).getString(K_NOTIFIED, null)))
                return;
            notifyUpdate(app, latest);
            prefs(app).edit().putString(K_NOTIFIED, latest.tag).apply();
        });
    }

    static void notifyUpdate(Context c, AppRelease r) {
        NotificationManager nm = c.getSystemService(NotificationManager.class);
        if (nm == null)
            return;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            NotificationChannel ch = new NotificationChannel(CHANNEL, c.getString(R.string.update_channel),
                    NotificationManager.IMPORTANCE_DEFAULT);
            ch.setDescription(c.getString(R.string.update_channel_desc));
            nm.createNotificationChannel(ch);
        }
        PendingIntent open = PendingIntent.getActivity(c, 0, new Intent(c, UpdateActivity.class),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        Notification n = new NotificationCompat.Builder(c, CHANNEL)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(c.getString(R.string.update_notif_title, r.version))
                .setContentText(c.getString(R.string.update_notif_text, installedVersion(c)))
                .setContentIntent(open)
                .setAutoCancel(true)
                .build();
        try {
            nm.notify(NOTIF_ID, n);
        } catch (SecurityException e) {
            // POST_NOTIFICATIONS denied: the update screen still shows it.
        }
    }

    // ------------------------------------------------------------------ download and install

    /** Where a release's APK is kept while it is installed. */
    static File apkFile(Context c, AppRelease r) {
        File dir = new File(c.getCacheDir(), "updates");
        dir.mkdirs();
        return new File(dir, "fogg-" + r.version.replaceAll("[^0-9A-Za-z.]", "_") + ".apk");
    }

    /** Downloads and checks the release's APK, off the main thread. */
    public static void download(Context c, AppRelease r, Progress p) {
        Context app = c.getApplicationContext();
        Handler main = new Handler(Looper.getMainLooper());
        new Thread(() -> {
            File out = apkFile(app, r), part = new File(out.getPath() + ".part");
            String err = null;
            try {
                if (r.apkUrl == null)
                    throw new IOException(app.getString(R.string.update_err_no_apk));
                File[] old = out.getParentFile().listFiles();
                for (int i = 0; old != null && i < old.length; i++)
                    if (!old[i].equals(part))
                        old[i].delete();                   // older downloads, and a stale copy of this one
                MessageDigest sha = MessageDigest.getInstance("SHA-256");
                HttpURLConnection con = open(r.apkUrl);
                long total = con.getContentLengthLong() > 0 ? con.getContentLengthLong() : r.apkSize, done = 0;
                long[] last = { 0 };
                try (InputStream in = con.getInputStream(); FileOutputStream fo = new FileOutputStream(part)) {
                    byte[] buf = new byte[64 * 1024];
                    int n;
                    while ((n = in.read(buf)) > 0) {
                        fo.write(buf, 0, n);
                        sha.update(buf, 0, n);
                        done += n;
                        long d = done, t = total;
                        if (d - last[0] >= 256 * 1024 || d == t) {
                            last[0] = d;
                            main.post(() -> p.onProgress(d, t));
                        }
                    }
                } finally {
                    con.disconnect();
                }
                if (r.apkSize > 0 && done != r.apkSize)
                    throw new IOException(app.getString(R.string.update_err_size, done, r.apkSize));
                String got = hex(sha.digest());
                if (r.apkSha256 != null && !r.apkSha256.equals(got))
                    throw new IOException(app.getString(R.string.update_err_hash));
                if (!part.renameTo(out))
                    throw new IOException("rename");
                if (!sameSigner(app, out))
                    throw new SignerMismatch(app.getString(R.string.update_err_signer));
            } catch (SignerMismatch e) {
                out.delete();                              // Android would refuse it anyway
                err = "SIGNER:" + e.getMessage();
            } catch (Exception e) {
                part.delete();
                err = e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName();
            }
            String fe = err;
            main.post(() -> p.onDone(fe == null ? out : null, fe));
        }, "fogg-update-download").start();
    }

    /** Whether Android will let this app install packages (the "install unknown apps" switch). */
    public static boolean canInstall(Context c) {
        return Build.VERSION.SDK_INT < Build.VERSION_CODES.O || c.getPackageManager().canRequestPackageInstalls();
    }

    /** The settings screen of the "install unknown apps" switch for this app. */
    public static Intent installPermissionSettings(Context c) {
        return new Intent(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:" + c.getPackageName()));
    }

    /** Hands the APK to Android's installer, which asks the user. */
    public static Intent installIntent(Context c, File apk) {
        Uri uri = FileProvider.getUriForFile(c, c.getPackageName() + ".provider", apk);
        Intent i = new Intent(Intent.ACTION_VIEW);
        i.setDataAndType(uri, "application/vnd.android.package-archive");
        i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_ACTIVITY_NEW_TASK);
        return i;
    }

    /**
     * Whether the downloaded APK is signed with the installed app's certificate(s). False only when both signers are known and differ. Some Android versions give no certificates
     * for a downloaded archive (signingInfo and signatures null): that used to read as "another
     * signer" and blocked the update of a correctly signed APK. Unknown is left to Android's
     * installer, which refuses a different signer anyway.
     */
    @SuppressWarnings("deprecation")
    static boolean sameSigner(Context c, File apk) {
        PackageManager pm = c.getPackageManager();
        int flags = PackageManager.GET_SIGNATURES
                | (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P ? PackageManager.GET_SIGNING_CERTIFICATES : 0);
        PackageInfo theirs = pm.getPackageArchiveInfo(apk.getPath(), flags);
        PackageInfo ours;
        try {
            ours = pm.getPackageInfo(c.getPackageName(), flags);
        } catch (PackageManager.NameNotFoundException e) {
            return true;
        }
        Signature[] a = ours == null ? null : signatures(ours), b = theirs == null ? null : signatures(theirs);
        if (a == null || b == null || a.length == 0 || b.length == 0)
            return true;
        return Arrays.equals(sorted(a), sorted(b));
    }

    @SuppressWarnings("deprecation")
    private static Signature[] signatures(PackageInfo p) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P && p.signingInfo != null) {
            Signature[] s = p.signingInfo.hasMultipleSigners() ? p.signingInfo.getApkContentsSigners()
                    : p.signingInfo.getSigningCertificateHistory();
            if (s != null && s.length > 0)
                return s;
        }
        return p.signatures;
    }

    private static String[] sorted(Signature[] s) {
        String[] out = new String[s.length];
        for (int i = 0; i < s.length; i++)
            out[i] = s[i].toCharsString();
        Arrays.sort(out);
        return out;
    }

    static final class SignerMismatch extends Exception {
        SignerMismatch(String m) {
            super(m);
        }
    }

    // ------------------------------------------------------------------ HTTP

    private static HttpURLConnection open(String url) throws IOException {
        HttpURLConnection con = (HttpURLConnection) new URL(url).openConnection();
        con.setRequestProperty("User-Agent", USER_AGENT);
        con.setRequestProperty("Accept", url.startsWith("https://api.github.com/") ? "application/vnd.github+json" : "*/*");
        con.setConnectTimeout(15_000);
        con.setReadTimeout(30_000);
        con.setInstanceFollowRedirects(true);           // release assets redirect to GitHub's object store
        int code = con.getResponseCode();
        if (code != HttpURLConnection.HTTP_OK) {
            con.disconnect();
            throw new IOException("HTTP " + code);
        }
        return con;
    }

    private static String get(String url) throws IOException {
        HttpURLConnection con = open(url);
        try (InputStream in = con.getInputStream()) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[8192];
            int n;
            while ((n = in.read(buf)) > 0)
                out.write(buf, 0, n);
            return new String(out.toByteArray(), StandardCharsets.UTF_8);
        } finally {
            con.disconnect();
        }
    }

    static String hex(byte[] d) {
        StringBuilder sb = new StringBuilder();
        for (byte b : d)
            sb.append(String.format("%02x", b & 0xFF));
        return sb.toString();
    }

    private static SharedPreferences prefs(Context c) {
        return c.getApplicationContext().getSharedPreferences(PREFS, Context.MODE_PRIVATE);
    }
}
