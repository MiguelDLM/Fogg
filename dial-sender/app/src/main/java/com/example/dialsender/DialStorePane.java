package com.example.dialsender;

import android.app.Activity;
import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.ImageDecoder;
import android.graphics.drawable.AnimatedImageDrawable;
import android.graphics.drawable.Drawable;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;

import androidx.appcompat.app.AlertDialog;
import androidx.fragment.app.Fragment;

import com.google.android.material.button.MaterialButton;

import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.DialStore;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.ByteBuffer;
import java.util.HashMap;
import java.util.Map;

/**
 * The Store tab of the Dials screen: the dials published from the repository (dial-store/, {@link DialStore}),
 * each with its preview. "Download" keeps the dial in the phone's library (files/user_dials, the File tab);
 * "Send" also sends it to the watch, where it replaces the custom dial (key 0701, one slot).
 */
public class DialStorePane {

    /** Where the Dials screen lists the user's dials. */
    public static final String USER_DIALS = "user_dials";
    /** Per dial id: the version and the file name downloaded. */
    private static final String PREFS = "dial_store";

    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Fragment owner;
    private final Runnable onSaved;
    private final BleManager bleManager;
    private final LinearLayout listDials;
    private final TextView txtSource;
    private DialStore.Index index;
    private final Map<String, Bitmap> previews = new HashMap<>();
    private final Map<String, byte[]> animated = new HashMap<>();
    private boolean busy;
    private boolean loaded;

    /** @param onSaved run on the main thread after a dial is written to the library. */
    public DialStorePane(Fragment owner, View root, Runnable onSaved) {
        this.owner = owner;
        this.onSaved = onSaved;
        bleManager = BleManager.getInstance(owner.requireContext());
        listDials = root.findViewById(R.id.listDials);
        txtSource = root.findViewById(R.id.txtDialSource);
    }

    /** Loads once; {@link #load()} again refreshes. */
    public void loadOnce() {
        if (!loaded) load();
    }

    private boolean gone() {
        return !owner.isAdded() || owner.getActivity() == null || owner.getActivity().isFinishing();
    }

    private Activity act() {
        return owner.requireActivity();
    }

    private String getString(int id, Object... args) {
        return owner.getString(id, args);
    }

    private File cache() {
        return new File(act().getCacheDir(), "dial_store");
    }

    private SharedPreferences prefs() {
        return act().getSharedPreferences(PREFS, Context.MODE_PRIVATE);
    }

    /**
     * The last verified list at once (no network), then the published one; then the still previews
     * of every dial, then the animated ones (the larger downloads) last.
     */
    public void load() {
        loaded = true;
        txtSource.setText(R.string.dial_store_checking);
        txtSource.setVisibility(View.VISIBLE);
        File cacheDir = cache();
        new Thread(() -> {
            DialStore.Index old = DialStore.cached(cacheDir);
            if (old != null) {
                handler.post(() -> {
                    if (gone() || index != null) return;
                    index = old;
                    render();
                });
                loadPreviews(old, cacheDir, false);
            }
            StringBuilder why = new StringBuilder();
            DialStore.Index idx = DialStore.load(cacheDir, why);
            if (why.length() > 0) bleManager.log("Dial store: index: " + why);
            boolean fresh = idx != null && why.length() == 0;
            handler.post(() -> {
                if (gone()) return;
                index = idx;
                // Only a problem is worth a line: a fresh list speaks for itself.
                txtSource.setVisibility(fresh ? View.GONE : View.VISIBLE);
                if (!fresh) txtSource.setText(idx == null ? getString(R.string.dial_store_offline, why)
                        : getString(R.string.dial_store_cached, idx.serial, why));
                render();
            });
            if (idx == null) return;
            loadPreviews(idx, cacheDir, false);
            if (Build.VERSION.SDK_INT >= 28) loadPreviews(idx, cacheDir, true);
        }).start();
    }

    /** Still (PNG) or animated (WebP) previews of the index's dials, each shown as it arrives. */
    private void loadPreviews(DialStore.Index idx, File cacheDir, boolean anim) {
        for (DialStore.Dial d : idx.dials) {
            if (gone()) return;
            if (!anim && previews.containsKey(d.id)) continue;
            if (anim && (d.previewAnim == null || animated.containsKey(d.id))) continue;
            try {
                if (anim) {
                    byte[] a = DialStore.fetchPreviewAnim(d, cacheDir);
                    if (a == null) continue;
                    handler.post(() -> {
                        if (gone()) return;
                        animated.put(d.id, a);
                        render();
                    });
                } else {
                    byte[] png = DialStore.fetchPreview(d, cacheDir);
                    Bitmap b = BitmapFactory.decodeByteArray(png, 0, png.length);
                    handler.post(() -> {
                        if (gone()) return;
                        previews.put(d.id, b);
                        render();
                    });
                }
            } catch (Exception e) {
                bleManager.log("Dial store: " + (anim ? d.previewAnim : d.preview) + ": " + e.getMessage());
            }
        }
    }

    /** The preview into {@code v}: animated (WebP, Android 9+) when the dial has an animation. */
    private void showPreview(ImageView v, DialStore.Dial d) {
        byte[] a = animated.get(d.id);
        if (a != null && Build.VERSION.SDK_INT >= 28) {
            try {
                Drawable dr = ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(a)));
                v.setImageDrawable(dr);
                if (dr instanceof AnimatedImageDrawable) ((AnimatedImageDrawable) dr).start();
                return;
            } catch (Exception e) {
                bleManager.log("Dial store: " + d.previewAnim + ": " + e.getMessage());
            }
        }
        Bitmap b = previews.get(d.id);
        if (b != null) v.setImageBitmap(b);
    }

    /** Download / Update / Downloaded, and whether it can be pressed. */
    private void setGet(MaterialButton get, DialStore.Dial d, boolean withText) {
        int have = prefs().getInt(d.id + ".version", 0);
        int label = have == 0 ? R.string.dial_store_download
                : have < d.version ? R.string.dial_store_update : R.string.dial_store_downloaded;
        if (withText) get.setText(label);
        get.setContentDescription(getString(label));
        get.setIconResource(have >= d.version ? R.drawable.ic_check : R.drawable.ic_download);
        get.setEnabled(!busy && have < d.version);
    }

    /** Two dials per row: the preview and two buttons; tapping the preview opens it large. */
    private void render() {
        listDials.removeAllViews();
        if (index == null) return;
        LayoutInflater inf = LayoutInflater.from(act());
        LinearLayout row = null;
        for (int i = 0; i < index.dials.size(); i++) {
            DialStore.Dial d = index.dials.get(i);
            if (i % 2 == 0) {
                row = new LinearLayout(act());
                row.setOrientation(LinearLayout.HORIZONTAL);
                listDials.addView(row);
            }
            View tile = inf.inflate(R.layout.item_store_dial, row, false);
            ImageView img = tile.findViewById(R.id.imgDialPreview);
            showPreview(img, d);
            img.setContentDescription(d.name);
            img.setOnClickListener(v -> showLarge(d));
            MaterialButton get = tile.findViewById(R.id.btnDialGet);
            setGet(get, d, false);
            get.setOnClickListener(v -> download(d, false));
            MaterialButton send = tile.findViewById(R.id.btnDialSend);
            send.setEnabled(!busy);
            send.setOnClickListener(v -> download(d, true));
            row.addView(tile);
        }
        if (row != null && row.getChildCount() == 1) {
            // An odd last dial keeps half the width, like the others.
            View spacer = new View(act());
            row.addView(spacer, new LinearLayout.LayoutParams(0, 1, 1f));
        }
    }

    /** The dial large, with its name, size and both buttons. */
    private void showLarge(DialStore.Dial d) {
        View v = LayoutInflater.from(act()).inflate(R.layout.dialog_store_dial, null, false);
        showPreview(v.findViewById(R.id.imgDialLarge), d);
        ((TextView) v.findViewById(R.id.txtDialName)).setText(d.name);
        String info = getString(R.string.dial_store_info, d.author, d.version, (d.size + 1023) / 1024, d.screen);
        int have = prefs().getInt(d.id + ".version", 0);
        if (have > 0 && have < d.version) info += "\n" + getString(R.string.dial_store_update_from, have);
        ((TextView) v.findViewById(R.id.txtDialInfo)).setText(info);
        AlertDialog dialog = new AlertDialog.Builder(act()).setView(v).create();
        MaterialButton get = v.findViewById(R.id.btnDialGet);
        setGet(get, d, true);
        get.setIcon(null);
        get.setOnClickListener(x -> {
            dialog.dismiss();
            download(d, false);
        });
        MaterialButton send = v.findViewById(R.id.btnDialSend);
        send.setEnabled(!busy);
        send.setOnClickListener(x -> {
            dialog.dismiss();
            download(d, true);
        });
        dialog.show();
    }

    /**
     * Whether the watch draws this dial as designed. A dial with inclined numbers or a second time zone
     * needs the Fogg firmware whose dial-ext draws them (the index's foggMin); a stock or older one
     * shows the numbers in one row and leaves the second zone out. A hand-built Fogg
     * firmware does not say which mods it has: given the benefit of the doubt.
     */
    private boolean watchDraws(DialStore.Dial d) {
        if (d.foggMin == null) return true;
        com.example.dialsender.ble.WatchCustomCaps.Caps caps = bleManager.getCustomCaps();
        if (caps == null) return false;
        if (caps.isDevBuild()) return true;
        String have = caps.foggVersion();
        return have != null && com.example.dialsender.ble.FoggPatches.compareVersions(have, d.foggMin) >= 0;
    }

    /** Fetch and check the dial, keep it in the phone's dial list, then send it if asked. */
    private void download(DialStore.Dial d, boolean thenSend) {
        if (thenSend && !bleManager.isSessionReady()) {
            toast(getString(R.string.dial_store_not_connected));
            return;
        }
        if (thenSend && !watchDraws(d)) {
            new AlertDialog.Builder(act())
                    .setTitle(d.name)
                    .setMessage(getString(R.string.dial_store_needs_fogg, d.foggMin))
                    .setPositiveButton(R.string.dial_store_send_anyway, (x, w) -> fetchAndKeep(d, true))
                    .setNegativeButton(R.string.cancel, null)
                    .show();
            return;
        }
        fetchAndKeep(d, thenSend);
    }

    private void fetchAndKeep(DialStore.Dial d, boolean thenSend) {
        busy = true;
        render();
        File cacheDir = cache();
        File filesDir = act().getFilesDir();
        File appCache = act().getCacheDir();
        new Thread(() -> {
            try {
                byte[] bin = DialStore.fetchDial(d, cacheDir);
                save(d, bin, filesDir, appCache);
                handler.post(() -> {
                    busy = false;
                    if (gone()) return;
                    render();
                    onSaved.run();
                    if (thenSend) send(d, bin);
                    else toast(getString(R.string.dial_store_saved, d.name));
                });
            } catch (Exception e) {
                bleManager.log("Dial store: " + d.file + ": " + e.getMessage());
                handler.post(() -> {
                    busy = false;
                    if (gone()) return;
                    render();
                    toast(getString(R.string.dial_store_failed, e.getMessage()));
                });
            }
        }).start();
    }

    private void save(DialStore.Dial d, byte[] bin, File filesDir, File appCache) throws Exception {
        File dir = new File(filesDir, USER_DIALS);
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
        new File(appCache, "thumb_" + name).delete();
        new File(appCache, "preview_" + name.replace(".bin", ".png")).delete();
        p.edit().putInt(d.id + ".version", d.version).putString(d.id + ".file", name).apply();
    }

    private void send(DialStore.Dial d, byte[] bin) {
        ProgressBar bar = new ProgressBar(act(), null, android.R.attr.progressBarStyleHorizontal);
        bar.setMax(100);
        int dp16 = (int) (16 * owner.getResources().getDisplayMetrics().density);
        bar.setPadding(dp16, dp16, dp16, 0);
        TextView msg = new TextView(act());
        msg.setText(R.string.waiting);
        msg.setPadding(dp16, dp16 / 2, dp16, dp16);
        LinearLayout layout = new LinearLayout(act());
        layout.setOrientation(LinearLayout.VERTICAL);
        layout.addView(bar);
        layout.addView(msg);

        final boolean[] done = {false};
        final BleManager.BleStateListener[] l = new BleManager.BleStateListener[1];
        AlertDialog dialog = new AlertDialog.Builder(act())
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
                    if (!gone()) toast(text);
                });
            }
        };
        dialog.show();
        bleManager.addListener(l[0]);
        bleManager.startFileTransfer(bin);
    }

    private void toast(String s) {
        Toast.makeText(act(), s, Toast.LENGTH_LONG).show();
    }
}
