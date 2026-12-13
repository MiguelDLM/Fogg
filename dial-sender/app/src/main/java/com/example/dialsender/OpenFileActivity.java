package com.example.dialsender;

import android.app.Activity;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.OpenableColumns;
import android.widget.Toast;

import com.example.dialsender.ble.FoggFile;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;

/**
 * Entry point for files shared to Fogg ("Share" → Fogg) or opened with it ("Open with" → Fogg): dials,
 * firmware and watch apps. The file is copied into the app's cache (the sender's read grant ends with this
 * activity), recognised by its bytes ({@link FoggFile}) and handed to the screen that installs that kind:
 * Dials (keep it and offer to send it), Device (the firmware check and update), the app store (install).
 * Nothing is sent to the watch without the user confirming it there.
 */
public class OpenFileActivity extends Activity {

    /** MainActivity extras: what to open, and the copied file. */
    public static final String EXTRA_KIND = "fogg_open_kind";
    public static final String EXTRA_PATH = "fogg_open_path";
    public static final String EXTRA_NAME = "fogg_open_name";

    /** Larger than any firmware (a few MB); a guard against sharing a video by mistake. */
    private static final int MAX = 32 * 1024 * 1024;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Uri uri = uriOf(getIntent());
        if (uri == null) {
            finish();
            return;
        }
        String name = displayName(uri);
        new Thread(() -> {
            String error = null;
            FoggFile.Kind kind = FoggFile.Kind.UNKNOWN;
            File copy = null;
            try {
                byte[] d = read(uri);
                kind = FoggFile.detect(d);
                if (kind != FoggFile.Kind.UNKNOWN) copy = keep(d, name);
            } catch (Exception e) {
                error = e.getMessage();
            }
            FoggFile.Kind k = kind;
            File f = copy;
            String why = error;
            new Handler(Looper.getMainLooper()).post(() -> route(k, f, name, why));
        }).start();
    }

    private void route(FoggFile.Kind kind, File f, String name, String error) {
        if (error != null) {
            Toast.makeText(this, getString(R.string.open_file_failed, error), Toast.LENGTH_LONG).show();
        } else if (kind == FoggFile.Kind.UNKNOWN || f == null) {
            Toast.makeText(this, getString(R.string.open_file_unknown, name), Toast.LENGTH_LONG).show();
        } else if (kind == FoggFile.Kind.APP) {
            startActivity(new Intent(this, AppStoreActivity.class)
                    .putExtra(EXTRA_PATH, f.getAbsolutePath()).putExtra(EXTRA_NAME, name));
        } else {
            startActivity(new Intent(this, MainActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP)
                    .putExtra(EXTRA_KIND, kind.name())
                    .putExtra(EXTRA_PATH, f.getAbsolutePath())
                    .putExtra(EXTRA_NAME, name));
        }
        finish();
    }

    private static Uri uriOf(Intent i) {
        if (i == null) return null;
        if (Intent.ACTION_SEND.equals(i.getAction())) {
            Object o = i.getParcelableExtra(Intent.EXTRA_STREAM);
            return o instanceof Uri ? (Uri) o : null;
        }
        return Intent.ACTION_VIEW.equals(i.getAction()) ? i.getData() : null;
    }

    private String displayName(Uri uri) {
        String n = null;
        try (Cursor c = getContentResolver().query(uri, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null)) {
            if (c != null && c.moveToFirst() && !c.isNull(0)) n = c.getString(0);
        } catch (Exception ignored) {
        }
        if (n == null) n = uri.getLastPathSegment();
        if (n == null) n = "file";
        int slash = n.lastIndexOf('/');
        return slash >= 0 ? n.substring(slash + 1) : n;
    }

    private byte[] read(Uri uri) throws IOException {
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            if (in == null) throw new IOException(getString(R.string.open_file_unreadable));
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] b = new byte[64 * 1024];
            int n;
            while ((n = in.read(b)) > 0) {
                out.write(b, 0, n);
                if (out.size() > MAX) throw new IOException(getString(R.string.open_file_too_big));
            }
            return out.toByteArray();
        }
    }

    /** cache/incoming/<name>: only the latest shared file is kept. */
    private File keep(byte[] d, String name) throws IOException {
        File dir = new File(getCacheDir(), "incoming");
        File[] old = dir.listFiles();
        if (old != null) for (File o : old) o.delete();
        dir.mkdirs();
        String safe = name.replaceAll("[^\\p{L}\\p{N} ._-]", "_");
        if (safe.isEmpty() || safe.startsWith(".")) safe = "file" + safe;
        File f = new File(dir, safe);
        try (FileOutputStream out = new FileOutputStream(f)) {
            out.write(d);
        }
        return f;
    }
}
