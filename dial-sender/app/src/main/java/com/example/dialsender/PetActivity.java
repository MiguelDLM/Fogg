package com.example.dialsender;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.drawable.BitmapDrawable;
import android.os.Bundle;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.RadioGroup;
import android.widget.TextView;
import android.widget.Toast;

import androidx.annotation.Nullable;
import androidx.appcompat.app.AlertDialog;
import androidx.appcompat.app.AppCompatActivity;

import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.FoggAppData;
import com.example.dialsender.pet.PetAccess;
import com.example.dialsender.pet.PetEngine;
import com.example.dialsender.pet.PetLedger;
import com.example.dialsender.pet.PetSpecies;
import com.example.dialsender.pet.PetStore;
import com.example.dialsender.pet.PetSync;
import com.example.dialsender.pet.PetWatch;
import com.example.dialsender.theme.ThemeManager;

import java.io.IOException;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.TimeZone;

/**
 * The pet, phone side: the companion of the watch's Mascota app ({@code firmware/apps/mascota}). Hatch
 * one (species, name, difficulty), follow it (stage, stats, today's steps, the last days) and change the
 * difficulty. Only for Fogg watches with the Mascota app installed ({@link PetAccess}); the background
 * work (ledger, sending to the watch) is in HealthSyncScheduler, PetSync and PetWatch.
 */
public class PetActivity extends AppCompatActivity {

    private static final int HISTORY_DAYS = 14;

    private BleManager ble;
    private View cardGate, cardCreate, cardPet, cardStats, cardMode, cardWatch, cardHistory, btnRelease;
    private TextView txtGate, txtWatch;
    private RadioGroup rgMode;
    private Button btnSend;
    private boolean sending, rendering;

    private final BleManager.BleStateListener syncListener = new BleManager.BleStateListener() {
        @Override public void onConnectionStateChange(boolean connected, boolean sessionReady) { }
        @Override public void onHealthDataReceived(String keyName, byte[] payload) { }
        @Override public void onHealthSyncComplete() {
            runOnUiThread(() -> {
                PetSync.update(PetActivity.this);
                render();
            });
        }
        @Override public void onTransferProgress(int percent, long done, long total) { }
        @Override public void onTransferComplete() { }
        @Override public void onLogUpdated() { }
    };

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(LocaleHelper.wrap(base));
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        ThemeManager.applyTheme(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_pet);
        ble = BleManager.getInstance(this);

        cardGate = findViewById(R.id.cardGate);
        cardCreate = findViewById(R.id.cardCreate);
        cardPet = findViewById(R.id.cardPet);
        cardStats = findViewById(R.id.cardStats);
        cardMode = findViewById(R.id.cardMode);
        cardWatch = findViewById(R.id.cardWatch);
        cardHistory = findViewById(R.id.cardHistory);
        btnRelease = findViewById(R.id.btnRelease);
        txtGate = findViewById(R.id.txtGate);
        txtWatch = findViewById(R.id.txtWatch);
        rgMode = findViewById(R.id.rgMode);
        btnSend = findViewById(R.id.btnSend);

        findViewById(R.id.btnBack).setOnClickListener(v -> finish());
        findViewById(R.id.btnHatch).setOnClickListener(v -> hatch());
        btnSend.setOnClickListener(v -> send(true));
        btnRelease.setOnClickListener(v -> confirmRelease());

        RadioGroup rgCreate = findViewById(R.id.rgCreateMode);
        TextView createDesc = findViewById(R.id.txtCreateModeDesc);
        rgCreate.setOnCheckedChangeListener((g, id) -> createDesc.setText(modeDescription(modeOf(id))));
        rgCreate.check(idOf(PetEngine.DEFAULT_MODE, false));
        rgMode.setOnCheckedChangeListener((g, id) -> {
            if (!rendering)
                changeMode(modeOf(id));
        });

        render();
        checkAccess();
    }

    @Override
    protected void onResume() {
        super.onResume();
        ble.addListener(syncListener);
        if (PetSync.update(this))
            render();
    }

    @Override
    protected void onPause() {
        super.onPause();
        ble.removeListener(syncListener);
    }

    // ------------------------------------------------------------------ access

    private void checkAccess() {
        PetAccess.check(this, r -> runOnUiThread(() -> {
            if (r == PetAccess.Result.NOT_CONNECTED && PetAccess.isAllowed(this))
                return;                                  // the last real answer stands
            if (r == PetAccess.Result.ALLOWED) {
                render();
                send(false);                            // the watch may lack the latest state
            } else {
                showGate(r);
            }
        }));
    }

    private void showGate(PetAccess.Result r) {
        for (View v : new View[] { cardCreate, cardPet, cardStats, cardMode, cardWatch, cardHistory, btnRelease })
            v.setVisibility(View.GONE);
        cardGate.setVisibility(View.VISIBLE);
        txtGate.setText(r == PetAccess.Result.NO_FOGG_FIRMWARE ? R.string.pet_gate_firmware
                : r == PetAccess.Result.APP_NOT_INSTALLED ? R.string.pet_gate_app : R.string.pet_gate_connect);
    }

    // ------------------------------------------------------------------ screen

    private void render() {
        if (cardGate.getVisibility() == View.VISIBLE)
            return;
        PetWatch.Snapshot snap = PetWatch.snapshot(this);
        boolean has = snap != null;
        cardCreate.setVisibility(has ? View.GONE : View.VISIBLE);
        for (View v : new View[] { cardPet, cardStats, cardMode, cardWatch, cardHistory, btnRelease })
            v.setVisibility(has ? View.VISIBLE : View.GONE);
        if (!has) {
            renderCreate();
            return;
        }
        PetEngine.State s = snap.state;
        setPixelArt(findViewById(R.id.imgPet), snap.species.preview(this, snap.sprite));
        String name = snap.pet.name.isEmpty() ? snap.species.name : snap.pet.name;
        ((TextView) findViewById(R.id.txtName)).setText(name);
        ((TextView) findViewById(R.id.txtLabel)).setText(getString(R.string.pet_label_age, snap.label, s.ageDays));

        // Today: steps synced so far against the goal the pet holds the user to (ADAPTIVE: its own).
        PetLedger.Day today = snap.pet.ledger.get(snap.today);
        int goal = PetEngine.goalOn(snap.pet.ledger, snap.pet.modes, snap.today, PetSync.userGoal(this));
        int steps = today != null ? today.steps : 0;
        ((TextView) findViewById(R.id.txtToday)).setText(getString(R.string.pet_today, steps, goal));
        ((ProgressBar) findViewById(R.id.progToday)).setProgress((int) Math.min(100L, steps * 100L / Math.max(1, goal)));
        ((TextView) findViewById(R.id.txtTodayHint)).setText(steps >= goal ? R.string.pet_today_met : R.string.pet_today_hint);

        ((TextView) findViewById(R.id.txtMood)).setText(getString(R.string.pet_mood, s.mood));
        ((ProgressBar) findViewById(R.id.progMood)).setProgress(s.mood);
        ((TextView) findViewById(R.id.txtWeight)).setText(getString(s.isChubby() ? R.string.pet_weight_chubby : R.string.pet_weight, s.weight));
        ((ProgressBar) findViewById(R.id.progWeight)).setProgress(s.weight);
        ((TextView) findViewById(R.id.txtStrength)).setText(getString(R.string.pet_strength, s.strength));
        ((ProgressBar) findViewById(R.id.progStrength)).setProgress(s.strength);
        ((TextView) findViewById(R.id.txtProgress)).setText(getString(R.string.pet_progress, s.xp, s.streak, s.bestStreak));
        ((TextView) findViewById(R.id.txtCounts)).setText(getString(R.string.pet_counts,
                s.goalDays, s.closeDays, s.partialDays, s.missedDays, s.noDataDays));

        PetEngine.Mode mode = snap.pet.modeOn(snap.today);
        rendering = true;
        rgMode.check(idOf(mode, true));
        rendering = false;
        ((TextView) findViewById(R.id.txtModeDesc)).setText(modeDescription(mode));

        renderHistory(snap);
        if (!sending)
            txtWatch.setText(ble.isSessionReady() ? R.string.pet_watch_auto : R.string.pet_watch_offline);
    }

    private void renderCreate() {
        PetSpecies sp = PetSpecies.load(this, PetSpecies.IDS[0]);
        if (sp != null) {
            setPixelArt(findViewById(R.id.imgCreate), sp.preview(this, "egg"));
            ((TextView) findViewById(R.id.txtSpecies)).setText(sp.name);
        }
    }

    /** The last days, newest first, as the engine judged them. */
    private void renderHistory(PetWatch.Snapshot snap) {
        List<PetEngine.Event> ev = new ArrayList<>();
        PetEngine.replay(snap.pet.hatchDay, snap.pet.ledger, snap.pet.modes, snap.today, ev);
        Map<Long, PetEngine.Event> byDay = new HashMap<>();
        for (PetEngine.Event e : ev) {
            switch (e.type) {
                case GOAL_MET: case GOAL_CLOSE: case GOAL_PARTIAL: case GOAL_MISSED: case NO_DATA:
                    byDay.put(e.epochDay, e);
                    break;
                default:
                    break;
            }
        }
        LinearLayout list = findViewById(R.id.historyList);
        list.removeAllViews();
        SimpleDateFormat fmt = new SimpleDateFormat("EEE d MMM", Locale.getDefault());
        fmt.setTimeZone(TimeZone.getTimeZone("UTC"));            // epoch days are local dates
        int shown = 0;
        for (long d = snap.today - 1; d > snap.pet.hatchDay && shown < HISTORY_DAYS; d--, shown++) {
            PetEngine.Event e = byDay.get(d);
            PetLedger.Day day = snap.pet.ledger.get(d);
            String result = getString(resultText(e != null ? e.type : PetEngine.EventType.NO_DATA));
            String line = day == null
                    ? getString(R.string.pet_history_none, fmt.format(new Date(d * 86_400_000L)), result)
                    : getString(R.string.pet_history_day, fmt.format(new Date(d * 86_400_000L)), day.steps,
                            PetEngine.goalOn(snap.pet.ledger, snap.pet.modes, d, day.goal), result);
            TextView t = new TextView(this);
            t.setText(line);
            t.setTextColor(((TextView) findViewById(R.id.txtMood)).getCurrentTextColor());
            t.setPadding(0, 6, 0, 6);
            list.addView(t);
        }
        if (shown == 0) {
            TextView t = new TextView(this);
            t.setText(R.string.pet_history_empty);
            t.setTextColor(((TextView) findViewById(R.id.txtMood)).getCurrentTextColor());
            list.addView(t);
        }
    }

    private static int resultText(PetEngine.EventType t) {
        switch (t) {
            case GOAL_MET: return R.string.pet_day_met;
            case GOAL_CLOSE: return R.string.pet_day_close;
            case GOAL_PARTIAL: return R.string.pet_day_partial;
            case GOAL_MISSED: return R.string.pet_day_missed;
            default: return R.string.pet_day_nodata;
        }
    }

    /** Pixel art scaled up with no smoothing. */
    private void setPixelArt(ImageView v, Bitmap b) {
        if (b == null) {
            v.setImageDrawable(null);
            return;
        }
        BitmapDrawable d = new BitmapDrawable(getResources(), b);
        d.setFilterBitmap(false);
        d.setAntiAlias(false);
        v.setImageDrawable(d);
    }

    // ------------------------------------------------------------------ actions

    private void hatch() {
        long today = PetLedger.localDay(System.currentTimeMillis() / 1000L, TimeZone.getDefault());
        String name = ((EditText) findViewById(R.id.edtName)).getText().toString().trim();
        PetStore.Pet pet = new PetStore.Pet(PetSpecies.IDS[0], name, today);
        pet.setMode(today, modeOf(((RadioGroup) findViewById(R.id.rgCreateMode)).getCheckedRadioButtonId()));
        PetSync.mergeInto(this, pet);
        if (!save(pet))
            return;
        PetWatch.forgetSent(this);
        render();
        send(true);
    }

    private void changeMode(PetEngine.Mode mode) {
        PetStore.Pet pet = PetStore.load(getFilesDir());
        if (pet == null)
            return;
        long today = PetLedger.localDay(System.currentTimeMillis() / 1000L, TimeZone.getDefault());
        pet.setMode(today, mode);
        if (save(pet))
            render();
    }

    private boolean save(PetStore.Pet pet) {
        try {
            PetStore.save(getFilesDir(), pet);
            return true;
        } catch (IOException e) {
            Toast.makeText(this, getString(R.string.pet_err_save, e.getMessage()), Toast.LENGTH_LONG).show();
            return false;
        }
    }

    /** To the watch; {@code force} even if it already has these bytes. */
    private void send(boolean force) {
        if (sending || PetStore.load(getFilesDir()) == null)
            return;
        if (!ble.isSessionReady()) {
            txtWatch.setText(R.string.pet_watch_offline);
            return;
        }
        sending = true;
        btnSend.setEnabled(false);
        txtWatch.setText(R.string.pet_watch_sending);
        PetWatch.push(this, force, (err, detail) -> runOnUiThread(() -> {
            sending = false;
            btnSend.setEnabled(true);
            txtWatch.setText(err == null ? getString(R.string.pet_watch_sent) : errorText(err, detail));
        }));
    }

    private String errorText(FoggAppData.Error err, String detail) {
        switch (err) {
            case NOT_CONNECTED: return getString(R.string.pet_watch_offline);
            case NOT_INSTALLED: return getString(R.string.pet_gate_app);
            case RUNNING: return getString(R.string.pet_err_running);
            default: return getString(R.string.pet_err_other, detail != null ? detail : err.name());
        }
    }

    private void confirmRelease() {
        new AlertDialog.Builder(this)
                .setTitle(R.string.pet_release)
                .setMessage(R.string.pet_release_confirm)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(R.string.pet_release, (d, w) -> {
                    PetStore.delete(getFilesDir());
                    PetWatch.forgetSent(this);
                    // The watch goes back to "open Fogg": 4 bytes that are no pet header.
                    if (ble.isSessionReady())
                        new FoggAppData(ble).send(PetAccess.APP_ID, new byte[4], (e, x) -> { });
                    render();
                })
                .show();
    }

    // ------------------------------------------------------------------ modes

    private String modeDescription(PetEngine.Mode m) {
        switch (m) {
            case STRICT: return getString(R.string.pet_mode_strict_desc);
            case ADAPTIVE: return getString(R.string.pet_mode_adaptive_desc);
            default: return getString(R.string.pet_mode_progressive_desc);
        }
    }

    private static PetEngine.Mode modeOf(int id) {
        if (id == R.id.rbStrict || id == R.id.rbCreateStrict) return PetEngine.Mode.STRICT;
        if (id == R.id.rbAdaptive || id == R.id.rbCreateAdaptive) return PetEngine.Mode.ADAPTIVE;
        return PetEngine.Mode.PROGRESSIVE;
    }

    private static int idOf(PetEngine.Mode m, boolean pet) {
        switch (m) {
            case STRICT: return pet ? R.id.rbStrict : R.id.rbCreateStrict;
            case ADAPTIVE: return pet ? R.id.rbAdaptive : R.id.rbCreateAdaptive;
            default: return pet ? R.id.rbProgressive : R.id.rbCreateProgressive;
        }
    }
}
