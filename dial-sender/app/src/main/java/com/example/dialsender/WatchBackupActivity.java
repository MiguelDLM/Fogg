package com.example.dialsender;

import android.content.Context;
import android.net.Uri;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.View;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;

import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.annotation.Nullable;
import androidx.appcompat.app.AppCompatActivity;

import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.WatchBackup;
import com.example.dialsender.ble.WatchBackupRunner;
import com.example.dialsender.ble.WatchCustomCaps;
import com.example.dialsender.theme.ThemeManager;

import java.io.File;
import java.io.FileInputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.text.DateFormat;
import java.util.Date;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

/**
 * Backup of the watch's font and UI pack (ble/WatchBackup): the only copy of both, needed before freeing
 * any flash and to put the watch back as it was. Resumable; the run outlives this screen (rotation,
 * leaving it) and the screen picks it up again.
 */
public class WatchBackupActivity extends AppCompatActivity {

    /** The run in progress, kept across screens; touched on the main thread only. */
    private static WatchBackupRunner runner;
    private static WatchBackupActivity attached;
    private static final long[] progress = new long[4]; // part, done, total, checking
    private static String lastError;
    private static long startedAt, startedDone;

    private BleManager bleManager;
    private ProgressBar barFont, barUi;
    private TextView txtFont, txtUi, txtState;
    private Button btnStart, btnExport;
    private String flag;

    private final ActivityResultLauncher<String> exportTo = registerForActivityResult(
            new ActivityResultContracts.CreateDocument("application/zip"), this::export);

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(LocaleHelper.wrap(base));
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        ThemeManager.applyTheme(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_watch_backup);
        bleManager = BleManager.getInstance(this);
        flag = getSharedPreferences("dial_sender_prefs", MODE_PRIVATE).getString("device_info_firmware_flag", "");

        barFont = findViewById(R.id.barFont);
        barUi = findViewById(R.id.barUi);
        txtFont = findViewById(R.id.txtFont);
        txtUi = findViewById(R.id.txtUi);
        txtState = findViewById(R.id.txtBackupState);
        btnStart = findViewById(R.id.btnBackupStart);
        btnExport = findViewById(R.id.btnBackupExport);

        findViewById(R.id.btnBack).setOnClickListener(v -> finish());
        btnStart.setOnClickListener(v -> {
            if (runner != null && runner.isRunning()) runner.cancel();
            else start();
        });
        btnExport.setOnClickListener(v -> exportTo.launch("fogg_backup_" + safe(flag) + ".zip"));
        attached = this;
        render();
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        if (attached == this) attached = null;
    }

    private File dir() {
        return WatchBackup.dir(getFilesDir(), flag);
    }

    private static String safe(String s) {
        return s.replaceAll("[^A-Za-z0-9_.-]", "_");
    }

    private void start() {
        WatchCustomCaps.Caps caps = bleManager.getCustomCaps();
        if (!bleManager.isSessionReady()) {
            toast(getString(R.string.device_not_connected));
            return;
        }
        if (caps == null || !caps.hasMemRead() || !WatchBackup.supported(flag)) {
            toast(getString(R.string.backup_unsupported));
            return;
        }
        lastError = null;
        startedAt = SystemClock.elapsedRealtime();
        startedDone = -1;
        runner = new WatchBackupRunner(bleManager::memRead, dir(), flag, new WatchBackupRunner.Listener() {
            @Override
            public void onProgress(WatchBackup.Part part, long done, long total, boolean checking) {
                progress[0] = part.ordinal();
                progress[1] = done;
                progress[2] = total;
                progress[3] = checking ? 1 : 0;
                if (startedDone < 0) startedDone = done;
                if (attached != null) attached.render();
            }

            @Override
            public void onDone(String error) {
                lastError = error;
                bleManager.log(error == null ? "Backup: complete and verified" : "Backup stopped: " + error);
                if (attached != null) attached.render();
            }
        }, System.currentTimeMillis());
        runner.start();
        render();
    }

    private void render() {
        boolean active = runner != null && runner.isRunning();
        if (active) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);

        WatchBackup.Status st = WatchBackup.status(dir());
        btnStart.setText(active ? R.string.backup_stop
                : st != null ? R.string.backup_again
                : hasPartial() ? R.string.backup_resume : R.string.backup_start);
        btnExport.setVisibility(st != null && !active ? View.VISIBLE : View.GONE);

        for (WatchBackup.Part p : WatchBackup.Part.values()) {
            ProgressBar bar = p == WatchBackup.Part.FONT ? barFont : barUi;
            TextView txt = p == WatchBackup.Part.FONT ? txtFont : txtUi;
            File done = new File(dir(), p.file);
            if (active && progress[0] == p.ordinal() && progress[2] > 0) {
                bar.setProgress((int) (progress[1] * 1000 / progress[2]));
                txt.setText(getString(progress[3] == 1 ? R.string.backup_checking : R.string.backup_reading,
                        progress[1] / 1024, progress[2] / 1024) + eta());
            } else if (done.isFile()) {
                bar.setProgress(1000);
                txt.setText(getString(R.string.backup_part_ok, done.length() / 1024));
            } else {
                File part = WatchBackup.partial(dir(), p);
                bar.setProgress(0);
                txt.setText(part.isFile() ? getString(R.string.backup_part_partial, part.length() / 1024) : "");
            }
        }

        if (active) {
            txtState.setText(R.string.backup_running);
        } else if (lastError != null && !"cancelled".equals(lastError)) {
            txtState.setText(getString(R.string.backup_failed, lastError));
        } else if (st != null) {
            txtState.setText(getString(R.string.backup_done,
                    DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(new Date(st.time)),
                    st.total() / 1024));
        } else {
            txtState.setText(R.string.backup_none);
        }
    }

    private boolean hasPartial() {
        for (WatchBackup.Part p : WatchBackup.Part.values()) {
            if (WatchBackup.partial(dir(), p).isFile() || new File(dir(), p.file).isFile()) return true;
        }
        return false;
    }

    /** " · N KB/s · M min" once there is a rate to go by. */
    private String eta() {
        long secs = (SystemClock.elapsedRealtime() - startedAt) / 1000;
        long read = progress[1] - Math.max(startedDone, 0);
        if (secs < 5 || read <= 0) return "";
        long rate = read / secs;
        long left = progress[2] - progress[1]; // this pack
        return getString(R.string.backup_rate, rate / 1024.0, Math.max(1, left / Math.max(rate, 1) / 60));
    }

    private void export(Uri uri) {
        if (uri == null) return;
        String why = WatchBackup.check(dir());
        if (why != null) {
            toast(getString(R.string.backup_failed, why));
            return;
        }
        try (OutputStream os = getContentResolver().openOutputStream(uri);
             ZipOutputStream zip = new ZipOutputStream(os)) {
            byte[] buf = new byte[64 * 1024];
            String[] names = { WatchBackup.MANIFEST, WatchBackup.Part.FONT.file, WatchBackup.Part.UI_PACK.file };
            for (String n : names) {
                zip.putNextEntry(new ZipEntry(n));
                try (InputStream in = new FileInputStream(new File(dir(), n))) {
                    int r;
                    while ((r = in.read(buf)) > 0) zip.write(buf, 0, r);
                }
                zip.closeEntry();
            }
            toast(getString(R.string.backup_exported));
        } catch (Exception e) {
            toast(getString(R.string.backup_failed, e.getMessage()));
        }
    }

    private void toast(String s) {
        Toast.makeText(this, s, Toast.LENGTH_LONG).show();
    }
}
