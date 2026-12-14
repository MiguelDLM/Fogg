package com.example.dialsender;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import androidx.annotation.Nullable;
import androidx.appcompat.app.AlertDialog;
import androidx.appcompat.app.AppCompatActivity;

import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.DialStore;
import com.example.dialsender.ble.WatchBackup;
import com.example.dialsender.ble.WatchDials;
import com.example.dialsender.theme.ThemeManager;

import java.io.File;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * The watch's own dials in place of the factory ones ({@link WatchDials}, mod dial-slots, 07F7).
 *
 * <p>Off: what turning it on does, and the button, only once a verified watch backup (UI pack and font)
 * is on the phone, since the factory dials' images are overwritten. On: the dials on the watch, the one
 * shown first, each with show / up / down / delete; "Add" sends one of the phone's dials. A second
 * step frees the font's Chinese / Japanese glyphs for more dials (restart of the watch in between).
 */
public class WatchDialsActivity extends AppCompatActivity implements BleManager.BleStateListener {

    private BleManager bleManager;
    private WatchDials.Info info;
    private final List<WatchDials.Entry> entries = new ArrayList<>();
    private int active;
    private boolean busy;
    /** fingerprint -> a dial of the phone's library (its preview and name). */
    private final Map<Long, File> library = new HashMap<>();
    /** The upload in progress: its place, the file. */
    private long upAddr = -1;
    private File upFile;
    /** The font's header sector is on its way (FONT, then the file). */
    private boolean fontSending;
    private static final String PREFS = "watch_dials";
    private static final String FONT_SENT = "font_sent";

    private LinearLayout boxOff, boxOn, listDials;
    private TextView txtStatus, txtOffHelp, txtFree, txtCjk;
    private Button btnEnable, btnAdd, btnCjk;

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(LocaleHelper.wrap(base));
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        ThemeManager.applyTheme(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_watch_dials);
        bleManager = BleManager.getInstance(this);
        boxOff = findViewById(R.id.boxOff);
        boxOn = findViewById(R.id.boxOn);
        listDials = findViewById(R.id.listWatchDials);
        txtStatus = findViewById(R.id.txtDialsStatus);
        txtOffHelp = findViewById(R.id.txtDialsOffHelp);
        txtFree = findViewById(R.id.txtDialsFree);
        txtCjk = findViewById(R.id.txtDialsCjk);
        btnEnable = findViewById(R.id.btnDialsEnable);
        btnAdd = findViewById(R.id.btnDialsAdd);
        btnCjk = findViewById(R.id.btnDialsCjk);
        findViewById(R.id.btnBack).setOnClickListener(v -> finish());
        btnEnable.setOnClickListener(v -> confirmEnable());
        btnAdd.setOnClickListener(v -> pickFromLibrary());
        btnCjk.setOnClickListener(v -> cjkStep());
        bleManager.addListener(this);
        indexLibrary();
        info = bleManager.getWatchDials();
        render();
        refresh();
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        bleManager.removeListener(this);
    }

    private File libraryDir() {
        return new File(getFilesDir(), "user_dials");
    }

    /** The phone's dials by fingerprint, to name and show the watch's ones (off the main thread). */
    private void indexLibrary() {
        File[] fs = libraryDir().listFiles((d, n) -> n.endsWith(".bin"));
        if (fs == null) return;
        new Thread(() -> {
            Map<Long, File> m = new HashMap<>();
            for (File f : fs) {
                try {
                    m.put(WatchDials.fingerprint(f), f);
                } catch (Exception ignored) {
                }
            }
            runOnUiThread(() -> {
                library.putAll(m);
                render();
            });
        }).start();
    }

    // ------------------------------------------------------------------ the watch

    /** INFO, then the list page by page. */
    private void refresh() {
        busy = true;
        render();
        bleManager.queryDials(WatchDials.info(), p -> {
            WatchDials.Info i = WatchDials.parseInfo(p);
            if (isFinishing()) return;
            if (i == null) {
                busy = false;
                toast(R.string.dials_no_answer);
                render();
                return;
            }
            info = i;
            entries.clear();
            if (!i.on()) {
                busy = false;
                render();
                return;
            }
            readPage(0);
        });
    }

    private void readPage(int start) {
        bleManager.queryDials(WatchDials.list(start), p -> {
            WatchDials.Page page = WatchDials.parseList(p);
            if (isFinishing()) return;
            if (page == null) {
                busy = false;
                toast(R.string.dials_no_answer);
                render();
                return;
            }
            entries.addAll(page.entries);
            active = page.active;
            if (entries.size() < page.count && !page.entries.isEmpty()) {
                readPage(start + page.entries.size());
            } else {
                busy = false;
                render();
            }
        });
    }

    /** A command whose answer starts with a status; then the whole state again. */
    private void command(byte[] q, int doneMsg) {
        busy = true;
        render();
        bleManager.queryDials(q, p -> {
            if (isFinishing()) return;
            if (p == null || p.length == 0) {
                toast(R.string.dials_no_answer);
            } else if ((p[0] & 0xFF) != WatchDials.OK) {
                toast(statusText(p[0] & 0xFF));
            } else if (doneMsg != 0) {
                toast(doneMsg);
            }
            refresh();
        });
    }

    private int statusText(int st) {
        switch (st) {
            case WatchDials.NO_SPACE: return R.string.dials_st_no_space;
            case WatchDials.FULL: return R.string.dials_st_full;
            case WatchDials.NOT_READY: return R.string.dials_st_not_ready;
            case WatchDials.NOT_FOUND: return R.string.dials_st_not_found;
            default: return R.string.dials_st_refused;
        }
    }

    // ------------------------------------------------------------------ turning it on

    private boolean backedUp() {
        String flag = flag();
        return !flag.isEmpty() && WatchBackup.status(WatchBackup.dir(getFilesDir(), flag)) != null;
    }

    private String flag() {
        return getSharedPreferences("dial_sender_prefs", MODE_PRIVATE).getString("device_info_firmware_flag", "");
    }

    /** Without a backup on the phone: a reminder, and the user decides (their own copy is their call). */
    private void confirmEnable() {
        if (!backedUp()) {
            new AlertDialog.Builder(this)
                    .setTitle(R.string.dials_title)
                    .setMessage(R.string.dials_need_backup)
                    .setPositiveButton(R.string.backup_title, (d, w) ->
                            startActivity(new android.content.Intent(this, WatchBackupActivity.class)))
                    .setNeutralButton(R.string.dials_skip_backup, (d, w) -> askEnable())
                    .setNegativeButton(R.string.cancel, null)
                    .show();
            return;
        }
        askEnable();
    }

    private void askEnable() {
        new AlertDialog.Builder(this)
                .setTitle(R.string.dials_enable)
                .setMessage(R.string.dials_enable_confirm)
                .setPositiveButton(R.string.dials_enable, (d, w) -> command(WatchDials.enable(WatchDials.R1), R.string.dials_enabled))
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    private boolean fontSent() {
        return getSharedPreferences(PREFS, MODE_PRIVATE).getBoolean(FONT_SENT, false);
    }

    /**
     * More room: the font's header without its CJK section goes to the watch (made from the backup's
     * font, so it can always be sent again); after a restart of the watch, the room is turned on.
     */
    private void cjkStep() {
        if (info == null) return;
        if (info.cjkGone) {
            command(WatchDials.enable(WatchDials.R2), R.string.dials_cjk_on);
            return;
        }
        new AlertDialog.Builder(this)
                .setTitle(R.string.dials_cjk)
                .setMessage(fontSent() ? R.string.dials_cjk_restart_again : R.string.dials_cjk_confirm)
                .setPositiveButton(fontSent() ? R.string.dials_cjk_send_again : R.string.dials_cjk_free, (d, w) -> sendFont())
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    private static final String FONT_ORIGINAL = "font_header_original.bin";

    /**
     * The font's header sector without its CJK section, to the watch. The original comes from the
     * phone's watch backup if there is one, else from the watch itself (mem-read); what is read from
     * the watch is kept on the phone, so the header can be sent again even if the watch's was lost.
     */
    private void sendFont() {
        byte[] fromBackup = WatchDials.fontWithoutCjk(readHead(new File(WatchBackup.dir(getFilesDir(), flag()), WatchBackup.Part.FONT.file)));
        if (fromBackup != null) {
            sendFontHeader(fromBackup);
            return;
        }
        busy = true;
        render();
        readWatchSector(WatchBackup.Part.FONT.addr, new byte[WatchDials.SECTOR], 0, sector -> {
            File kept = new File(getFilesDir(), FONT_ORIGINAL);
            byte[] patched = WatchDials.fontWithoutCjk(sector);
            if (patched != null) {
                try (java.io.FileOutputStream out = new java.io.FileOutputStream(kept)) {
                    out.write(sector);
                } catch (Exception ignored) {
                }
            } else {
                // already without CJK, or lost: the original kept from before
                patched = WatchDials.fontWithoutCjk(readHead(kept));
            }
            if (patched == null) {
                busy = false;
                toast(R.string.dials_font_unreadable);
                render();
                return;
            }
            sendFontHeader(patched);
        });
    }

    private static byte[] readHead(File f) {
        try (java.io.FileInputStream in = new java.io.FileInputStream(f)) {
            byte[] b = new byte[WatchDials.SECTOR];
            int n = 0;
            while (n < b.length) {
                int k = in.read(b, n, b.length - n);
                if (k < 0) break;
                n += k;
            }
            return n == b.length ? b : null;
        } catch (Exception e) {
            return null;
        }
    }

    private interface SectorRead {
        void done(byte[] sector);
    }

    /** {@code into.length} bytes of the watch's external flash from {@code addr}, in mem-read chunks. */
    private void readWatchSector(int addr, byte[] into, int at, SectorRead cb) {
        if (at >= into.length) {
            cb.done(into);
            return;
        }
        int len = Math.min(WatchBackup.CHUNK, into.length - at);
        bleManager.memRead(WatchBackup.query(WatchBackup.REGION_EXT, addr + at, len), p -> {
            if (isFinishing()) return;
            byte[] d;
            try {
                d = WatchBackup.parseReply(p, WatchBackup.REGION_EXT, addr + at, len);
            } catch (Exception e) {
                cb.done(null);
                return;
            }
            System.arraycopy(d, 0, into, at, len);
            readWatchSector(addr, into, at + len, cb);
        });
    }

    private void sendFontHeader(byte[] data) {
        busy = true;
        render();
        bleManager.queryDials(WatchDials.font(), p -> {
            if (isFinishing()) return;
            if (p == null || p.length == 0 || (p[0] & 0xFF) != WatchDials.OK) {
                busy = false;
                toast(p == null ? R.string.dials_no_answer : R.string.dials_st_refused);
                render();
                return;
            }
            fontSending = true;
            bleManager.startFileTransfer(data, WatchDials.KEY);
        });
    }

    // ------------------------------------------------------------------ adding a dial

    private void pickFromLibrary() {
        File[] fs = libraryDir().listFiles((d, n) -> n.endsWith(".bin"));
        if (fs == null || fs.length == 0) {
            toast(R.string.dials_watch_library_empty);
            return;
        }
        Arrays.sort(fs, (a, b) -> a.getName().compareToIgnoreCase(b.getName()));
        String[] names = new String[fs.length];
        for (int i = 0; i < fs.length; i++) names[i] = fs[i].getName().replaceAll("\\.bin$", "");
        new AlertDialog.Builder(this)
                .setTitle(R.string.dials_add)
                .setItems(names, (d, which) -> upload(fs[which]))
                .show();
    }

    /** ALLOC, the dial as a 07F7 file, COMMIT (in onTransferComplete). */
    private void upload(File f) {
        byte[] bin;
        try {
            bin = WatchBackup.readFile(f);
        } catch (Exception e) {
            bin = null;
        }
        if (bin == null || DialStore.headerProblem(bin) != null || bin.length > WatchDials.MAX_SIZE) {
            toast(R.string.dials_not_a_dial);
            return;
        }
        byte[] data = bin;
        busy = true;
        render();
        bleManager.queryDials(WatchDials.alloc(data.length), p -> {
            if (isFinishing()) return;
            long addr = WatchDials.parseAlloc(p);
            if (addr < 0) {
                busy = false;
                toast(p == null ? R.string.dials_no_answer : statusText((int) -addr));
                render();
                return;
            }
            upAddr = addr;
            upFile = f;
            txtStatus.setText(getString(R.string.dials_sending, 0));
            bleManager.startFileTransfer(data, WatchDials.KEY);
        });
    }

    @Override
    public void onTransferProgress(int percent, long bytesTransferred, long totalBytes) {
        if (upAddr < 0) return;
        runOnUiThread(() -> txtStatus.setText(getString(R.string.dials_sending, percent)));
    }

    @Override
    public void onTransferComplete() {
        runOnUiThread(() -> {
            if (fontSending) {
                fontSending = false;
                getSharedPreferences(PREFS, MODE_PRIVATE).edit().putBoolean(FONT_SENT, true).apply();
                toast(R.string.dials_cjk_restart);
                refresh();
                return;
            }
            if (upAddr < 0 || upFile == null) return;
            long addr = upAddr, size = upFile.length();
            String name = upFile.getName().replaceAll("\\.bin$", "");
            upAddr = -1;
            upFile = null;
            command(WatchDials.commit(addr, size, name), R.string.dials_added);
        });
    }

    @Override
    public void onTransferFailed(String reason) {
        runOnUiThread(() -> {
            if (fontSending) {
                fontSending = false;
                busy = false;
                toast(R.string.dials_send_failed);
                refresh();
                return;
            }
            if (upAddr < 0) return;
            upAddr = -1;
            upFile = null;
            busy = false;
            toast(R.string.dials_send_failed);
            refresh();
        });
    }

    // ------------------------------------------------------------------ the list

    private void render() {
        boolean ready = bleManager.isSessionReady();
        boolean on = info != null && info.on();
        boxOff.setVisibility(info != null && !on ? View.VISIBLE : View.GONE);
        boxOn.setVisibility(on ? View.VISIBLE : View.GONE);
        btnEnable.setEnabled(ready && !busy);
        btnAdd.setEnabled(ready && !busy && on && entries.size() < info.max);
        btnCjk.setEnabled(ready && !busy);
        if (upAddr < 0) {
            txtStatus.setText(!ready ? getString(R.string.dials_not_connected)
                    : info == null ? getString(busy ? R.string.dials_checking : R.string.dials_no_answer)
                    : busy ? getString(R.string.dials_checking) : "");
        }
        txtStatus.setVisibility(txtStatus.getText().length() > 0 ? View.VISIBLE : View.GONE);
        txtOffHelp.setText(backedUp() ? R.string.dials_off_help : R.string.dials_off_help_backup);
        if (on) {
            long free = WatchDials.largestFree(entries, info.flags, info.cjkGone);
            txtFree.setText(getString(R.string.dials_free, entries.size(), free / 1024));
            boolean r2 = (info.flags & WatchDials.R2) != 0;
            txtCjk.setText(r2 ? R.string.dials_cjk_done : info.cjkGone ? R.string.dials_cjk_ready
                    : fontSent() ? R.string.dials_cjk_restart : R.string.dials_cjk_help);
            btnCjk.setVisibility(r2 ? View.GONE : View.VISIBLE);
            btnCjk.setText(info.cjkGone ? R.string.dials_cjk_use : fontSent() ? R.string.dials_cjk_send_again : R.string.dials_cjk_free);
        }
        listDials.removeAllViews();
        for (int i = 0; i < entries.size(); i++) listDials.addView(row(entries.get(i), i));
    }

    private View row(WatchDials.Entry e, int i) {
        float dp = getResources().getDisplayMetrics().density;
        LinearLayout r = new LinearLayout(this);
        r.setOrientation(LinearLayout.HORIZONTAL);
        r.setGravity(Gravity.CENTER_VERTICAL);
        r.setMinimumHeight((int) (64 * dp));

        ImageView img = new ImageView(this);
        File lib = library.get(e.fingerprint);
        Bitmap b = lib == null ? null : preview(lib);
        if (b != null) img.setImageBitmap(b);
        else img.setImageResource(R.drawable.ic_watchface);
        img.setLayoutParams(new LinearLayout.LayoutParams((int) (48 * dp), (int) (48 * dp)));
        r.addView(img);

        LinearLayout col = new LinearLayout(this);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setPadding((int) (12 * dp), 0, (int) (4 * dp), 0);
        TextView name = new TextView(this);
        String n = lib != null ? lib.getName().replaceAll("\\.bin$", "") : e.name.isEmpty() ? getString(R.string.dials_unnamed) : e.name;
        name.setText(n);
        name.setTextAppearance(R.style.Fogg_Row_Title);
        TextView sub = new TextView(this);
        sub.setText(i == active ? getString(R.string.dials_shown, e.size / 1024) : getString(R.string.dials_size, e.size / 1024));
        sub.setTextAppearance(R.style.Fogg_Row_Subtitle);
        col.addView(name);
        col.addView(sub);
        r.addView(col, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));

        boolean can = bleManager.isSessionReady() && !busy;
        r.addView(icon(R.drawable.ic_chevron_down, 180, can && i > 0, R.string.cards_move_up, () -> move(i, i - 1)));
        r.addView(icon(R.drawable.ic_chevron_down, 0, can && i < entries.size() - 1, R.string.cards_move_down, () -> move(i, i + 1)));
        r.addView(icon(R.drawable.ic_delete, 0, can && entries.size() > 1, R.string.dials_delete, () -> confirmRemove(i, n)));
        r.setOnClickListener(v -> {
            if (can && i != active) command(WatchDials.select(i), R.string.dials_selected);
        });
        return r;
    }

    private Bitmap preview(File dial) {
        File png = new File(dial.getParentFile(), "preview_" + dial.getName().replace(".bin", ".png"));
        return png.isFile() ? BitmapFactory.decodeFile(png.getPath()) : null;
    }

    private void move(int from, int to) {
        int n = entries.size();
        int[] order = new int[n];
        for (int k = 0; k < n; k++) order[k] = k;
        order[from] = to;
        order[to] = from;
        command(WatchDials.order(order), 0);
    }

    private void confirmRemove(int i, String name) {
        new AlertDialog.Builder(this)
                .setTitle(name)
                .setMessage(R.string.dials_delete_confirm)
                .setPositiveButton(R.string.dials_delete, (d, w) -> command(WatchDials.remove(i), R.string.dials_deleted))
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    private ImageView icon(int res, float rotation, boolean enabled, int desc, Runnable action) {
        float dp = getResources().getDisplayMetrics().density;
        ImageView b = new ImageView(this);
        b.setImageResource(res);
        b.setRotation(rotation);
        b.setPadding((int) (8 * dp), (int) (8 * dp), (int) (8 * dp), (int) (8 * dp));
        b.setContentDescription(getString(desc));
        b.setEnabled(enabled);
        b.setAlpha(enabled ? 1f : 0.25f);
        android.util.TypedValue tv = new android.util.TypedValue();
        getTheme().resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, tv, true);
        b.setBackgroundResource(tv.resourceId);
        if (enabled) b.setOnClickListener(v -> action.run());
        b.setLayoutParams(new LinearLayout.LayoutParams((int) (40 * dp), (int) (40 * dp)));
        return b;
    }

    private void toast(int res) {
        Toast.makeText(this, res, Toast.LENGTH_SHORT).show();
    }

    @Override
    public void onConnectionStateChange(boolean connected, boolean sessionReady) {
        runOnUiThread(this::render);
    }

    @Override
    public void onHealthDataReceived(String keyName, byte[] payload) {}

    @Override
    public void onHealthSyncComplete() {}

    @Override
    public void onLogUpdated() {}
}
