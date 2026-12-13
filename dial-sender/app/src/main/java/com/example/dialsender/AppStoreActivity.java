package com.example.dialsender;

import android.content.Context;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;

import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.annotation.Nullable;
import androidx.appcompat.app.AlertDialog;
import androidx.appcompat.app.AppCompatActivity;

import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.FoggApps;
import com.example.dialsender.ble.FoggStore;
import com.example.dialsender.theme.ThemeManager;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.List;

/**
 * The Fogg app store: the watch's memory (store space, the largest app that fits, PSRAM), its installed
 * apps (remove, update) and the available ones (install): the signed store index published from the
 * repository ({@link FoggStore}), the apps bundled with the phone app when the store has nothing newer,
 * or a file. Talks to the
 * {@code app-host} mod over 07F4 (firmware/apps/README.md). Every install is checked against the watch's
 * memory before anything is sent; the watch checks again.
 */
public class AppStoreActivity extends AppCompatActivity implements BleManager.BleStateListener {

    /** Bundled packages: assets/apps/*.fapp (built by firmware/apps/sdk/build.py --android). */
    private static final String CATALOG_DIR = "apps";

    private BleManager bleManager;
    private final Handler handler = new Handler(Looper.getMainLooper());

    private ProgressBar barStore;
    private TextView txtStore, txtLargest, txtRam, txtRunning, txtNoneInstalled;
    private LinearLayout listInstalled, listCatalog;
    private Button btnInstallFile;

    /** Available apps: the store's newest version of each, else the bundled one. */
    private final List<FoggApps.Package> catalog = new ArrayList<>();
    /** The store's entry for a catalog package (by app id), for its description. */
    private final java.util.Map<Integer, FoggStore.App> storeInfo = new java.util.HashMap<>();
    private String catalogSource = "";
    private TextView txtCatalogSource;
    /** A .fapp shared to Fogg (OpenFileActivity): installed once the watch's memory and list are read. */
    private String sharedFile;
    /** Installed after an update's remove, once the list has been read again. */
    private FoggApps.Package pendingInstall;
    private FoggApps.Memory memory;
    private final List<FoggApps.Entry> installed = new ArrayList<>();
    private boolean busy = false;
    private FoggApps.Package installing;
    private AlertDialog progressDialog;
    private ProgressBar progressBar;

    private final ActivityResultLauncher<String> pickFile = registerForActivityResult(
            new ActivityResultContracts.GetContent(), this::installFromUri);

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(LocaleHelper.wrap(base));
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        ThemeManager.applyTheme(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_app_store);
        bleManager = BleManager.getInstance(this);

        barStore = findViewById(R.id.barStore);
        txtStore = findViewById(R.id.txtStore);
        txtLargest = findViewById(R.id.txtLargest);
        txtRam = findViewById(R.id.txtRam);
        txtRunning = findViewById(R.id.txtRunning);
        txtNoneInstalled = findViewById(R.id.txtNoneInstalled);
        listInstalled = findViewById(R.id.listInstalled);
        listCatalog = findViewById(R.id.listCatalog);
        btnInstallFile = findViewById(R.id.btnInstallFile);
        txtCatalogSource = findViewById(R.id.txtCatalogSource);

        findViewById(R.id.btnBack).setOnClickListener(v -> finish());
        findViewById(R.id.btnRefresh).setOnClickListener(v -> {
            loadCatalog();
            refresh();
        });
        btnInstallFile.setOnClickListener(v -> pickFile.launch("*/*"));

        sharedFile = getIntent().getStringExtra(OpenFileActivity.EXTRA_PATH);
        if (sharedFile != null) {
            toast(getString(R.string.open_app_waiting, getIntent().getStringExtra(OpenFileActivity.EXTRA_NAME)));
        }

        loadCatalog();
        bleManager.addListener(this);
        render();
        refresh();
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        bleManager.removeListener(this);
        if (progressDialog != null && progressDialog.isShowing()) progressDialog.dismiss();
    }

    /** The bundled catalog now, then the store's (network) in the background. */
    private void loadCatalog() {
        List<FoggApps.Package> bundled = new ArrayList<>();
        try {
            String[] names = getAssets().list(CATALOG_DIR);
            for (String n : names == null ? new String[0] : names) {
                if (!n.endsWith(".fapp")) continue;
                try (InputStream in = getAssets().open(CATALOG_DIR + "/" + n)) {
                    bundled.add(FoggApps.Package.parse(readAll(in)));
                } catch (Exception e) {
                    bleManager.log("App store: bundled " + n + " is not valid: " + e.getMessage());
                }
            }
        } catch (Exception ignored) {
        }
        setCatalog(bundled, new java.util.HashMap<>(), getString(R.string.apps_source_checking));
        java.io.File cache = new java.io.File(getCacheDir(), "store");
        new Thread(() -> {
            StringBuilder why = new StringBuilder();
            FoggStore.Index index = FoggStore.load(cache, why);
            List<FoggApps.Package> merged = new ArrayList<>(bundled);
            java.util.Map<Integer, FoggStore.App> info = new java.util.HashMap<>();
            int failed = 0;
            if (index != null) {
                for (FoggStore.App a : index.apps) {
                    try {
                        FoggApps.Package p = FoggStore.fetch(a, cache);
                        // The store's version replaces a bundled one unless the bundled one is newer.
                        boolean older = false;
                        for (int i = merged.size() - 1; i >= 0; i--) {
                            if (merged.get(i).appId != p.appId) continue;
                            if (merged.get(i).version > p.version) older = true;
                            else merged.remove(i);
                        }
                        if (!older) {
                            merged.add(p);
                            info.put(p.appId, a);
                        }
                    } catch (Exception e) {
                        failed++;
                        bleManager.log("App store: " + a.file + ": " + e.getMessage());
                    }
                }
            }
            if (why.length() > 0) bleManager.log("App store: index: " + why);
            String src = index == null ? getString(R.string.apps_source_offline)
                    : why.length() > 0 ? getString(R.string.apps_source_cached, index.serial)
                    : getString(R.string.apps_source_store, index.serial);
            if (failed > 0) src += "\n" + getString(R.string.apps_source_failed, failed);
            String source = src;
            handler.post(() -> {
                if (!isFinishing()) setCatalog(merged, info, source);
            });
        }).start();
    }

    private void setCatalog(List<FoggApps.Package> pkgs, java.util.Map<Integer, FoggStore.App> info, String source) {
        catalog.clear();
        catalog.addAll(pkgs);
        storeInfo.clear();
        storeInfo.putAll(info);
        catalogSource = source;
        render();
    }

    private static byte[] readAll(InputStream in) throws java.io.IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[8192];
        int n;
        while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
        return out.toByteArray();
    }

    // ------------------------------------------------------------------ the watch's state

    /** Memory, then every installed app, then the screen. */
    private void refresh() {
        if (busy) return;
        if (!bleManager.isSessionReady()) {
            memory = null;
            installed.clear();
            render();
            return;
        }
        busy = true;
        bleManager.queryAppStore(FoggApps.memQuery(), payload -> {
            memory = FoggApps.Memory.parse(payload);
            installed.clear();
            if (memory == null) {
                busy = false;
                pendingInstall = null;
                render();
                if (payload == null) toast(getString(R.string.apps_no_answer));
                return;
            }
            loadList();
        });
    }

    private void loadList() {
        bleManager.queryAppStore(FoggApps.listQuery(installed.size()), payload -> {
            FoggApps.ListPage page = FoggApps.parseList(payload);
            if (page != null) installed.addAll(page.entries);
            if (page != null && !page.entries.isEmpty() && installed.size() < page.total) {
                loadList();
                return;
            }
            busy = false;
            render();
            FoggApps.Package next = pendingInstall;
            pendingInstall = null;
            if (next != null) install(next);
            else if (sharedFile != null && memory != null) {
                Uri shared = Uri.fromFile(new java.io.File(sharedFile));
                sharedFile = null;
                installFromUri(shared);
            } else syncMenu();
        });
    }

    /**
     * The main menu (mod menu) keeps a store app by the address of its header: after an update (remove,
     * then install elsewhere) or a removal, point its row at where the app is now, or drop it.
     */
    private void syncMenu() {
        com.example.dialsender.ble.WatchMenu.State m = bleManager.getWatchMenu();
        if (m == null || !m.saved) return;
        List<com.example.dialsender.ble.WatchMenu.Item> fixed =
                com.example.dialsender.ble.WatchMenu.relocate(m.items, installed);
        if (fixed == null || !com.example.dialsender.ble.WatchMenu.valid(fixed)) return;
        bleManager.queryMenu(com.example.dialsender.ble.WatchMenu.setQuery(fixed), st -> {});
    }

    private static int kb(long b) {
        return (int) ((b + 1023) / 1024);
    }

    private void render() {
        boolean connected = bleManager.isSessionReady();
        if (memory == null) {
            barStore.setProgress(0);
            txtStore.setText(connected ? R.string.apps_not_available : R.string.apps_not_connected);
            txtLargest.setText("");
            txtRam.setText("");
            txtRunning.setVisibility(View.GONE);
        } else {
            barStore.setProgress(memory.size() > 0 ? (int) (memory.used * 1000 / memory.size()) : 0);
            txtStore.setText(getString(R.string.apps_store_usage, kb(memory.used), kb(memory.size()), memory.free() / 1024));
            txtLargest.setText(getString(R.string.apps_largest, memory.largest / 1024));
            txtRam.setText(memory.psramFree > 0
                    ? getString(R.string.apps_ram, memory.psramFree / 1024, memory.ramMax / 1024)
                    : getString(R.string.apps_ram_off, memory.ramMax / 1024));
            txtRunning.setVisibility(memory.running ? View.VISIBLE : View.GONE);
        }

        listInstalled.removeAllViews();
        for (FoggApps.Entry e : installed) {
            View row = row(listInstalled, e.name, getString(R.string.apps_info, e.version, kb(e.total), e.ramSize));
            Button b = row.findViewById(R.id.btnAppAction);
            b.setText(R.string.apps_remove);
            b.setEnabled(memory != null && !memory.running && !busy);
            b.setOnClickListener(v -> confirmRemove(e));
            Class<?> companion = FoggCompanions.forApp(e.appId);
            if (companion != null) {
                Button m = row.findViewById(R.id.btnAppSecond);
                m.setVisibility(View.VISIBLE);
                m.setText(R.string.apps_manage);
                m.setOnClickListener(v -> startActivity(new android.content.Intent(this, companion)));
            }
        }
        listInstalled.setVisibility(installed.isEmpty() ? View.GONE : View.VISIBLE);
        txtNoneInstalled.setVisibility(memory != null && installed.isEmpty() ? View.VISIBLE : View.GONE);

        listCatalog.removeAllViews();
        boolean es = getResources().getConfiguration().locale.getLanguage().equals("es");
        for (FoggApps.Package p : catalog) {
            String info = getString(R.string.apps_info, p.version, kb(p.footprint()), p.ramSize);
            FoggStore.App meta = storeInfo.get(p.appId);
            if (meta != null && !meta.about(es).isEmpty()) info = meta.about(es) + "\n" + info;
            FoggApps.Entry have = null;
            for (FoggApps.Entry e : installed) {
                if (e.appId == p.appId) have = e;
            }
            boolean update = have != null && have.version < p.version;
            FoggApps.Refusal why = memory == null ? null : memory.refuse(p);
            // An update frees the old copy first, so only a refusal other than space counts then.
            if (update && why == FoggApps.Refusal.SPACE) why = FoggApps.Refusal.NONE;
            if ((have == null || update) && why != null && why != FoggApps.Refusal.NONE) info += "\n" + refusalText(why, p);
            if (update) info += "\n" + getString(R.string.apps_update_from, have.version);
            View row = row(listCatalog, p.name(), info);
            Button b = row.findViewById(R.id.btnAppAction);
            b.setText(update ? R.string.apps_update : have != null ? R.string.apps_is_installed : R.string.apps_install);
            b.setEnabled((have == null || update) && why == FoggApps.Refusal.NONE && !busy);
            FoggApps.Entry old = have;
            b.setOnClickListener(v -> {
                if (update) confirmUpdate(old, p);
                else install(p);
            });
        }
        txtCatalogSource.setText(catalogSource);
        listCatalog.setVisibility(catalog.isEmpty() ? View.GONE : View.VISIBLE);
        btnInstallFile.setEnabled(memory != null && !memory.running && !busy);
    }

    private View row(ViewGroup parent, String name, String info) {
        View v = LayoutInflater.from(this).inflate(R.layout.item_fogg_app, parent, false);
        ((TextView) v.findViewById(R.id.txtAppName)).setText(name);
        ((TextView) v.findViewById(R.id.txtAppInfo)).setText(info);
        parent.addView(v);
        return v;
    }

    private String refusalText(FoggApps.Refusal why, FoggApps.Package p) {
        switch (why) {
            case RUNNING: return getString(R.string.apps_refuse_running);
            case ABI: return getString(R.string.apps_refuse_abi);
            case RAM: return getString(R.string.apps_refuse_ram, kb(p.ramSize), memory.ramMax / 1024);
            case SPACE: return getString(R.string.apps_refuse_space, kb(p.footprint()), memory.largest / 1024);
            default: return "";
        }
    }

    private String statusText(int st) {
        switch (st) {
            case FoggApps.ST_NO_SPACE: return getString(R.string.apps_status_no_space);
            case FoggApps.ST_TOO_MUCH_RAM: return getString(R.string.apps_status_ram);
            case FoggApps.ST_NOT_FOUND: return getString(R.string.apps_status_not_found);
            case FoggApps.ST_RUNNING: return getString(R.string.apps_status_running);
            default: return getString(R.string.apps_status_other, st);
        }
    }

    // ------------------------------------------------------------------ install

    private void installFromUri(Uri uri) {
        if (uri == null) return;
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            if (in == null) throw new java.io.IOException("?");
            install(FoggApps.Package.parse(readAll(in)));
        } catch (Exception e) {
            toast(getString(R.string.apps_bad_file, e.getMessage()));
        }
    }

    private void install(FoggApps.Package p) {
        if (busy) return;
        if (memory == null || !bleManager.isSessionReady()) {
            toast(getString(R.string.apps_not_connected));
            return;
        }
        FoggApps.Refusal why = memory.refuse(p);
        if (why != FoggApps.Refusal.NONE) {
            toast(getString(R.string.apps_install_failed, p.name(), refusalText(why, p)));
            return;
        }
        busy = true;
        render();
        // Where it goes: the watch decides (first gap that holds it), then it is relocated there.
        bleManager.queryAppStore(FoggApps.allocQuery(p), payload -> {
            int[] a = FoggApps.parseAlloc(payload);
            if (a == null || a[0] != FoggApps.ST_OK) {
                busy = false;
                toast(a == null ? getString(R.string.apps_no_answer)
                        : getString(R.string.apps_alloc_failed, statusText(a[0])));
                refresh();
                return;
            }
            byte[] blob = p.installBlob(a[1]);
            bleManager.log(String.format(java.util.Locale.US, "App store: installing %s (%d B) at 0x%06X", p.name(), blob.length, a[1]));
            showProgress(p);
            installing = p;
            bleManager.startFileTransfer(blob, FoggApps.KEY);
        });
    }

    private void showProgress(FoggApps.Package p) {
        progressBar = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        progressBar.setMax(100);
        progressBar.setKeepScreenOn(true);
        int pad = (int) (16 * getResources().getDisplayMetrics().density);
        progressBar.setPadding(pad, pad, pad, pad);
        progressDialog = new AlertDialog.Builder(this)
                .setTitle(getString(R.string.apps_installing, p.name()))
                .setCancelable(false)
                .setView(progressBar)
                .create();
        progressDialog.show();
    }

    private void endInstall(String message) {
        installing = null;
        busy = false;
        if (progressDialog != null) progressDialog.dismiss();
        toast(message);
        refresh();
    }

    // ------------------------------------------------------------------ update

    /** An update is remove, then install: the app's saved data goes with the old version. */
    private void confirmUpdate(FoggApps.Entry old, FoggApps.Package p) {
        new AlertDialog.Builder(this)
                .setTitle(getString(R.string.apps_update_title, p.name(), old.version, p.version))
                .setMessage(R.string.apps_update_msg)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(R.string.apps_update, (d, w) -> {
                    pendingInstall = p;
                    remove(old);
                })
                .show();
    }

    // ------------------------------------------------------------------ remove

    private void confirmRemove(FoggApps.Entry e) {
        new AlertDialog.Builder(this)
                .setTitle(getString(R.string.apps_remove_title, e.name))
                .setMessage(R.string.apps_remove_msg)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(R.string.apps_remove, (d, w) -> remove(e))
                .show();
    }

    private void remove(FoggApps.Entry e) {
        if (busy) return;
        busy = true;
        render();
        bleManager.queryAppStore(FoggApps.removeQuery(e.addr), payload -> {
            busy = false;
            boolean ok = payload != null && payload.length > 0 && payload[0] == FoggApps.ST_OK;
            if (!ok) pendingInstall = null; // the old version stays: nothing to update over
            if (payload == null || payload.length == 0) {
                toast(getString(R.string.apps_no_answer));
            } else if (ok) {
                if (pendingInstall == null) toast(getString(R.string.apps_removed, e.name));
            } else {
                toast(getString(R.string.apps_remove_failed, statusText(payload[0] & 0xFF)));
            }
            refresh();
        });
    }

    private void toast(String s) {
        if (!isFinishing()) Toast.makeText(this, s, Toast.LENGTH_LONG).show();
    }

    // ------------------------------------------------------------------ BleStateListener

    @Override
    public void onConnectionStateChange(boolean connected, boolean sessionReady) {
        handler.post(() -> {
            if (installing != null && !sessionReady) {
                endInstall(getString(R.string.apps_install_failed, installing.name(), getString(R.string.apps_not_connected)));
            } else if (!busy && sessionReady && memory == null) {
                refresh();
            } else if (!sessionReady) {
                render();
            }
        });
    }

    @Override
    public void onHealthDataReceived(String keyName, byte[] payload) {}

    @Override
    public void onHealthSyncComplete() {}

    @Override
    public void onLogUpdated() {}

    @Override
    public void onTransferProgress(int percent, long bytesTransferred, long totalBytes) {
        if (installing != null && progressBar != null) {
            handler.post(() -> progressBar.setProgress(percent));
        }
    }

    @Override
    public void onTransferComplete() {
        if (installing != null) {
            FoggApps.Package p = installing;
            handler.post(() -> endInstall(getString(R.string.apps_installed_ok, p.name())));
        }
    }

    @Override
    public void onTransferFailed(String reason) {
        if (installing != null) {
            FoggApps.Package p = installing;
            handler.post(() -> endInstall(getString(R.string.apps_install_failed, p.name(), reason)));
        }
    }
}
