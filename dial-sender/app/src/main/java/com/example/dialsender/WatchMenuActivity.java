package com.example.dialsender;

import android.content.Context;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import androidx.annotation.Nullable;
import androidx.appcompat.app.AppCompatActivity;
import androidx.appcompat.widget.SwitchCompat;

import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.FoggApps;
import com.example.dialsender.ble.WatchMenu;
import com.example.dialsender.theme.ThemeManager;

import java.util.ArrayList;
import java.util.List;

/**
 * The watch's main menu ({@link WatchMenu}, mod menu): which apps it lists and in what order, firmware
 * apps and apps installed from the store. Rows in the menu move up and down; a switch moves an app in
 * or out. Nothing reaches the watch until "Save"; the watch answers with the list it now keeps.
 */
public class WatchMenuActivity extends AppCompatActivity implements BleManager.BleStateListener {

    private BleManager bleManager;
    private final List<WatchMenu.Item> shown = new ArrayList<>();
    private final List<FoggApps.Entry> installed = new ArrayList<>();
    private LinearLayout listShown, listHidden, listStore;
    private View cardStore;
    private Button btnSave, btnReset;
    private boolean busy = false, loaded = false;

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(LocaleHelper.wrap(base));
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        ThemeManager.applyTheme(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_watch_menu);
        bleManager = BleManager.getInstance(this);
        listShown = findViewById(R.id.listShown);
        listHidden = findViewById(R.id.listHidden);
        listStore = findViewById(R.id.listStore);
        cardStore = findViewById(R.id.cardStore);
        btnSave = findViewById(R.id.btnSave);
        btnReset = findViewById(R.id.btnReset);
        findViewById(R.id.btnBack).setOnClickListener(v -> finish());
        btnSave.setOnClickListener(v -> save());
        btnReset.setOnClickListener(v -> reset());
        bleManager.addListener(this);
        WatchMenu.State s = bleManager.getWatchMenu();
        if (s != null) load(s);
        render();
        busy = true;
        readInstalled(new ArrayList<>(), () -> bleManager.queryMenu(WatchMenu.readQuery(), st -> {
            busy = false;
            if (isFinishing()) return;
            if (st != null) load(st);
            else Toast.makeText(this, R.string.menu_no_answer, Toast.LENGTH_SHORT).show();
            render();
        }));
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        bleManager.removeListener(this);
    }

    /** The installed store apps (07F4 LIST, page by page), then {@code done}. */
    private void readInstalled(List<FoggApps.Entry> seen, Runnable done) {
        bleManager.queryAppStore(FoggApps.listQuery(seen.size()), payload -> {
            FoggApps.ListPage page = FoggApps.parseList(payload);
            if (page != null) seen.addAll(page.entries);
            if (page != null && !page.entries.isEmpty() && seen.size() < page.total) {
                readInstalled(seen, done);
                return;
            }
            installed.clear();
            installed.addAll(seen);
            done.run();
        });
    }

    /** The watch's list; a store app that moved (updated) or is gone is fixed here, saved with "Save". */
    private void load(WatchMenu.State s) {
        loaded = true;
        shown.clear();
        List<WatchMenu.Item> fixed = WatchMenu.relocate(s.items, installed);
        shown.addAll(fixed != null ? fixed : s.items);
    }

    private void save() {
        if (busy || !loaded) return;
        if (shown.isEmpty()) {
            Toast.makeText(this, R.string.menu_at_least_one, Toast.LENGTH_SHORT).show();
            return;
        }
        if (shown.size() > WatchMenu.MAX) {
            Toast.makeText(this, getString(R.string.menu_too_many, WatchMenu.MAX), Toast.LENGTH_SHORT).show();
            return;
        }
        busy = true;
        render();
        bleManager.queryMenu(WatchMenu.setQuery(shown), st -> answered(st, R.string.menu_saved));
    }

    private void reset() {
        if (busy) return;
        busy = true;
        render();
        bleManager.queryMenu(WatchMenu.resetQuery(), st -> answered(st, R.string.menu_reset_done));
    }

    private void answered(WatchMenu.State st, int okMessage) {
        busy = false;
        if (isFinishing()) return;
        if (st == null) {
            Toast.makeText(this, R.string.menu_no_answer, Toast.LENGTH_SHORT).show();
        } else {
            load(st);
            Toast.makeText(this, st.status == WatchMenu.OK ? okMessage : R.string.menu_refused, Toast.LENGTH_SHORT).show();
        }
        render();
    }

    private void render() {
        boolean ready = bleManager.isSessionReady() && loaded;
        btnSave.setEnabled(ready && !busy);
        btnReset.setEnabled(ready && !busy);
        listShown.removeAllViews();
        listHidden.removeAllViews();
        listStore.removeAllViews();
        for (int i = 0; i < shown.size(); i++) listShown.addView(row(shown.get(i), true, i));
        for (FoggApps.Entry e : installed) {
            WatchMenu.Item it = WatchMenu.Item.store(e);
            if (!shown.contains(it)) listStore.addView(row(it, false, 0));
        }
        cardStore.setVisibility(listStore.getChildCount() > 0 ? View.VISIBLE : View.GONE);
        for (int id : WatchMenu.FIRMWARE_IDS) {
            WatchMenu.Item it = WatchMenu.Item.firmware(id);
            if (!shown.contains(it)) listHidden.addView(row(it, false, 0));
        }
    }

    private String nameOf(WatchMenu.Item it) {
        if (!it.isStore()) return getString(WatchMenu.nameRes(it.ref));
        for (FoggApps.Entry e : installed) {
            if (e.appId == it.appId) return getString(R.string.menu_store_tag, e.name);
        }
        return getString(R.string.menu_store_tag, "#" + it.appId);
    }

    private View row(WatchMenu.Item it, boolean isShown, int index) {
        float dp = getResources().getDisplayMetrics().density;
        LinearLayout r = new LinearLayout(this);
        r.setOrientation(LinearLayout.HORIZONTAL);
        r.setGravity(Gravity.CENTER_VERTICAL);
        r.setMinimumHeight((int) (52 * dp));

        TextView name = new TextView(this);
        name.setText(isShown ? getString(R.string.cards_position, index + 1, nameOf(it)) : nameOf(it));
        name.setTextAppearance(R.style.Fogg_Row_Title);
        r.addView(name, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));

        if (isShown) {
            r.addView(arrow(180, index > 0, R.string.cards_move_up, () -> swap(index, index - 1)));
            r.addView(arrow(0, index < shown.size() - 1, R.string.cards_move_down, () -> swap(index, index + 1)));
        }
        SwitchCompat sw = new SwitchCompat(this);
        sw.setChecked(isShown);
        sw.setContentDescription(nameOf(it));
        sw.setOnCheckedChangeListener((b, on) -> {
            if (on) {
                if (shown.size() >= WatchMenu.MAX) {
                    Toast.makeText(this, getString(R.string.menu_too_many, WatchMenu.MAX), Toast.LENGTH_SHORT).show();
                } else if (!shown.contains(it)) {
                    shown.add(it);
                }
            } else {
                shown.remove(it);
            }
            r.post(this::render);
        });
        r.addView(sw);
        return r;
    }

    private ImageView arrow(float rotation, boolean enabled, int desc, Runnable action) {
        float dp = getResources().getDisplayMetrics().density;
        ImageView b = new ImageView(this);
        b.setImageResource(R.drawable.ic_chevron_down);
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

    private void swap(int a, int b) {
        WatchMenu.Item t = shown.get(a);
        shown.set(a, shown.get(b));
        shown.set(b, t);
        render();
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
    public void onTransferProgress(int percent, long bytesTransferred, long totalBytes) {}

    @Override
    public void onTransferComplete() {}

    @Override
    public void onLogUpdated() {}
}
