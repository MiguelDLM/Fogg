package com.example.dialsender;

import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.Button;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;

import androidx.annotation.Nullable;
import androidx.appcompat.app.AlertDialog;
import androidx.appcompat.app.AppCompatActivity;

import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.DialStore;
import com.example.dialsender.theme.ThemeManager;

import java.io.File;
import java.io.FileOutputStream;
import java.util.HashMap;
import java.util.Map;

/**
 * The Fogg dial store: the dials published from the repository (dial-store/, {@link DialStore}), each with
 * its preview. "Download" keeps the dial in the phone's own list (files/user_dials, the Dials screen);
 * "Send" also sends it to the watch, where it replaces the custom dial (key 0701, one slot).
 */
public class DialStoreActivity extends AppCompatActivity {

    /** Where the Dials screen lists the user's dials. */
    static final String USER_DIALS = "user_dials";
    /** Per dial id: the version and the file name downloaded. */
    private static final String PREFS = "dial_store";

    private final Handler handler = new Handler(Looper.getMainLooper());
    private BleManager bleManager;
    private LinearLayout listDials;
    private TextView txtSource;
    private DialStore.Index index;
    private final Map<String, Bitmap> previews = new HashMap<>();
    private boolean busy;

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(LocaleHelper.wrap(base));
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        ThemeManager.applyTheme(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_dial_store);
        bleManager = BleManager.getInstance(this);
        listDials = findViewById(R.id.listDials);
        txtSource = findViewById(R.id.txtDialSource);
        findViewById(R.id.btnBack).setOnClickListener(v -> finish());
        findViewById(R.id.btnRefresh).setOnClickListener(v -> load());
        load();
    }

    private File cache() {
        return new File(getCacheDir(), "dial_store");
    }

    private SharedPreferences prefs() {
        return getSharedPreferences(PREFS, MODE_PRIVATE);
    }

    /** The index (network, else the last verified one), then each preview. */
    private void load() {
        txtSource.setText(R.string.dial_store_checking);
        new Thread(() -> {
            StringBuilder why = new StringBuilder();
            DialStore.Index idx = DialStore.load(cache(), why);
            if (why.length() > 0) bleManager.log("Dial store: index: " + why);
            String src = idx == null ? getString(R.string.dial_store_offline)
                    : why.length() > 0 ? getString(R.string.dial_store_cached, idx.serial)
                    : getString(R.string.dial_store_source, idx.serial);
            handler.post(() -> {
                if (isFinishing()) return;
                index = idx;
                txtSource.setText(src);
                render();
            });
            if (idx == null) return;
            for (DialStore.Dial d : idx.dials) {
                try {
                    byte[] png = DialStore.fetchPreview(d, cache());
                    Bitmap b = BitmapFactory.decodeByteArray(png, 0, png.length);
                    handler.post(() -> {
                        if (isFinishing()) return;
                        previews.put(d.id, b);
                        render();
                    });
                } catch (Exception e) {
                    bleManager.log("Dial store: " + d.preview + ": " + e.getMessage());
                }
            }
        }).start();
    }

    private void render() {
        listDials.removeAllViews();
        if (index == null) return;
        boolean es = getResources().getConfiguration().locale.getLanguage().equals("es");
        for (DialStore.Dial d : index.dials) {
            View row = LayoutInflater.from(this).inflate(R.layout.item_store_dial, listDials, false);
            ((TextView) row.findViewById(R.id.txtDialName)).setText(d.name);
            String info = getString(R.string.dial_store_info, d.author, d.version, (d.size + 1023) / 1024, d.screen);
            int have = prefs().getInt(d.id + ".version", 0);
            if (have > 0 && have < d.version) info += "\n" + getString(R.string.dial_store_update_from, have);
            ((TextView) row.findViewById(R.id.txtDialInfo)).setText(info);
            TextView about = row.findViewById(R.id.txtDialAbout);
            about.setText(d.about(es));
            about.setVisibility(d.about(es).isEmpty() ? View.GONE : View.VISIBLE);
            Bitmap b = previews.get(d.id);
            if (b != null) ((ImageView) row.findViewById(R.id.imgDialPreview)).setImageBitmap(b);

            Button get = row.findViewById(R.id.btnDialGet);
            get.setText(have == 0 ? R.string.dial_store_download
                    : have < d.version ? R.string.dial_store_update : R.string.dial_store_downloaded);
            get.setEnabled(!busy && have < d.version);
            get.setOnClickListener(v -> download(d, false));
            Button send = row.findViewById(R.id.btnDialSend);
            send.setEnabled(!busy);
            send.setOnClickListener(v -> download(d, true));
            listDials.addView(row);
        }
    }

    /** Fetch and check the dial, keep it in the phone's dial list, then send it if asked. */
    private void download(DialStore.Dial d, boolean thenSend) {
        if (thenSend && !bleManager.isSessionReady()) {
            toast(getString(R.string.dial_store_not_connected));
            return;
        }
        busy = true;
        render();
        new Thread(() -> {
            try {
                byte[] bin = DialStore.fetchDial(d, cache());
                save(d, bin);
                handler.post(() -> {
                    busy = false;
                    render();
                    if (thenSend) send(d, bin);
                    else toast(getString(R.string.dial_store_saved, d.name));
                });
            } catch (Exception e) {
                bleManager.log("Dial store: " + d.file + ": " + e.getMessage());
                handler.post(() -> {
                    busy = false;
                    render();
                    toast(getString(R.string.dial_store_failed, e.getMessage()));
                });
            }
        }).start();
    }

    private void save(DialStore.Dial d, byte[] bin) throws Exception {
        File dir = new File(getFilesDir(), USER_DIALS);
        dir.mkdirs();
        SharedPreferences p = prefs();
        String old = p.getString(d.id + ".file", null);
        String name = d.localName();
        File f = new File(dir, name);
        File tmp = new File(dir, name + ".tmp");
        try (FileOutputStream out = new FileOutputStream(tmp)) {
            out.write(bin);
        }
        if (!tmp.renameTo(f)) throw new java.io.IOException("cannot write " + name);
        if (old != null && !old.equals(name)) new File(dir, old).delete();
        // The Dials screen caches a thumbnail per file name: drop it so a new version shows.
        new File(getCacheDir(), "thumb_" + name).delete();
        new File(getCacheDir(), "preview_" + name.replace(".bin", ".png")).delete();
        p.edit().putInt(d.id + ".version", d.version).putString(d.id + ".file", name).apply();
    }

    private void send(DialStore.Dial d, byte[] bin) {
        ProgressBar bar = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        bar.setMax(100);
        int dp16 = (int) (16 * getResources().getDisplayMetrics().density);
        bar.setPadding(dp16, dp16, dp16, 0);
        TextView msg = new TextView(this);
        msg.setText(R.string.waiting);
        msg.setPadding(dp16, dp16 / 2, dp16, dp16);
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        layout.addView(bar);
        layout.addView(msg);

        final boolean[] done = {false};
        final BleManager.BleStateListener[] l = new BleManager.BleStateListener[1];
        AlertDialog dialog = new AlertDialog.Builder(this)
                .setTitle(getString(R.string.dial_store_sending, d.name))
                .setView(layout)
                .setNegativeButton(R.string.cancel, (x, w) -> {
                    done[0] = true;
                    bleManager.cancelTransfer();
                    bleManager.removeListener(l[0]);
                })
                .setCancelable(false)
                .create();
        l[0] = new BleManager.BleStateListener() {
            @Override public void onConnectionStateChange(boolean connected, boolean sessionReady) {}
            @Override public void onHealthDataReceived(String keyName, byte[] payload) {}
            @Override public void onHealthSyncComplete() {}
            @Override public void onLogUpdated() {}

            @Override
            public void onTransferProgress(int percent, long sent, long total) {
                handler.post(() -> {
                    if (done[0]) return;
                    bar.setProgress(percent);
                    msg.setText(sent + " / " + total + " bytes");
                });
            }

            @Override
            public void onTransferComplete() {
                finish(getString(R.string.dial_sent_ok));
            }

            @Override
            public void onTransferFailed(String reason) {
                finish(getString(R.string.transfer_failed, reason));
            }

            private void finish(String text) {
                handler.post(() -> {
                    if (done[0]) return;
                    done[0] = true;
                    bleManager.removeListener(l[0]);
                    if (dialog.isShowing()) dialog.dismiss();
                    toast(text);
                });
            }
        };
        dialog.show();
        bleManager.addListener(l[0]);
        bleManager.startFileTransfer(bin);
    }

    private void toast(String s) {
        Toast.makeText(this, s, Toast.LENGTH_LONG).show();
    }
}
