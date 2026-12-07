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
import com.example.dialsender.ble.WatchCards;
import com.example.dialsender.theme.ThemeManager;

import java.util.ArrayList;
import java.util.List;

/**
 * Which cards the watch shows beside its face, and in what order ({@link WatchCards}, mod cards).
 * Shown cards can be moved up and down; a switch moves a card between shown and hidden. Nothing reaches
 * the watch until "Save"; the watch answers with the list it now keeps.
 */
public class WatchCardsActivity extends AppCompatActivity implements BleManager.BleStateListener {

    private BleManager bleManager;
    private final List<Integer> shown = new ArrayList<>();
    private final List<Integer> hidden = new ArrayList<>();
    private LinearLayout listShown, listHidden;
    private TextView txtNoneShown;
    private Button btnSave;
    private boolean busy = false;

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(LocaleHelper.wrap(base));
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        ThemeManager.applyTheme(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_watch_cards);
        bleManager = BleManager.getInstance(this);
        listShown = findViewById(R.id.listShown);
        listHidden = findViewById(R.id.listHidden);
        txtNoneShown = findViewById(R.id.txtNoneShown);
        btnSave = findViewById(R.id.btnSave);
        findViewById(R.id.btnBack).setOnClickListener(v -> finish());
        btnSave.setOnClickListener(v -> save());
        bleManager.addListener(this);
        WatchCards.State s = bleManager.getWatchCards();
        if (s != null) load(s);
        render();
        busy = true;
        bleManager.queryCards(WatchCards.readQuery(), st -> {
            busy = false;
            if (isFinishing()) return;
            if (st != null) load(st);
            else Toast.makeText(this, R.string.cards_no_answer, Toast.LENGTH_SHORT).show();
            render();
        });
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        bleManager.removeListener(this);
    }

    private void load(WatchCards.State s) {
        shown.clear();
        hidden.clear();
        for (int i = 0; i < s.order.length; i++) (i < s.shown ? shown : hidden).add(s.order[i]);
    }

    private void save() {
        if (busy || shown.size() + hidden.size() != WatchCards.N) return;
        busy = true;
        render();
        bleManager.queryCards(WatchCards.setQuery(shown.size(), WatchCards.compose(shown, hidden)), st -> {
            busy = false;
            if (isFinishing()) return;
            if (st == null) {
                Toast.makeText(this, R.string.cards_no_answer, Toast.LENGTH_SHORT).show();
            } else if (st.status != WatchCards.OK) {
                load(st);
                Toast.makeText(this, R.string.cards_refused, Toast.LENGTH_SHORT).show();
            } else {
                load(st);
                Toast.makeText(this, R.string.cards_saved, Toast.LENGTH_SHORT).show();
            }
            render();
        });
    }

    private void render() {
        boolean ready = bleManager.isSessionReady() && shown.size() + hidden.size() == WatchCards.N;
        btnSave.setEnabled(ready && !busy);
        listShown.removeAllViews();
        listHidden.removeAllViews();
        for (int i = 0; i < shown.size(); i++) listShown.addView(row(shown.get(i), true, i));
        for (int i = 0; i < hidden.size(); i++) listHidden.addView(row(hidden.get(i), false, i));
        txtNoneShown.setVisibility(shown.isEmpty() ? View.VISIBLE : View.GONE);
    }

    private View row(int id, boolean isShown, int index) {
        float dp = getResources().getDisplayMetrics().density;
        LinearLayout r = new LinearLayout(this);
        r.setOrientation(LinearLayout.HORIZONTAL);
        r.setGravity(Gravity.CENTER_VERTICAL);
        r.setMinimumHeight((int) (52 * dp));

        TextView name = new TextView(this);
        name.setText(isShown ? getString(R.string.cards_position, index + 1, getString(WatchCards.nameRes(id)))
                : getString(WatchCards.nameRes(id)));
        name.setTextAppearance(R.style.Fogg_Row_Title);
        r.addView(name, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));

        if (isShown) {
            r.addView(arrow(R.drawable.ic_chevron_down, 180, index > 0, R.string.cards_move_up,
                    () -> swap(index, index - 1)));
            r.addView(arrow(R.drawable.ic_chevron_down, 0, index < shown.size() - 1, R.string.cards_move_down,
                    () -> swap(index, index + 1)));
        }
        SwitchCompat sw = new SwitchCompat(this);
        sw.setChecked(isShown);
        sw.setContentDescription(getString(WatchCards.nameRes(id)));
        sw.setOnCheckedChangeListener((b, on) -> {
            if (on) {
                hidden.remove((Integer) id);
                shown.add(id);
            } else {
                shown.remove((Integer) id);
                hidden.add(0, id);
            }
            r.post(this::render);
        });
        r.addView(sw);
        return r;
    }

    private ImageView arrow(int icon, float rotation, boolean enabled, int desc, Runnable action) {
        float dp = getResources().getDisplayMetrics().density;
        ImageView b = new ImageView(this);
        b.setImageResource(icon);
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
        Integer t = shown.get(a);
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
