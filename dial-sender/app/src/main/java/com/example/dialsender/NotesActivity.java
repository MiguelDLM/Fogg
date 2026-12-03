package com.example.dialsender;

import android.content.Context;
import android.os.Bundle;
import android.text.InputFilter;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import androidx.annotation.Nullable;
import androidx.appcompat.app.AlertDialog;
import androidx.appcompat.app.AppCompatActivity;

import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.FoggAppData;
import com.example.dialsender.ble.FoggNotes;
import com.example.dialsender.theme.ThemeManager;

import java.util.List;

/**
 * The phone side of the Notas watch app (firmware/apps/notas): the notes are written, edited and deleted
 * here, kept on the phone, and sent to the watch as Notas' data ({@link FoggAppData}). Every change is sent
 * right away when the watch is connected; otherwise the screen says they are pending.
 */
public class NotesActivity extends AppCompatActivity {

    /** Notas reserves 16 KB (app.txt `data`); 4 of them hold the length. */
    private static final int ROOM = 16384 - 4;

    private BleManager bleManager;
    private FoggAppData sender;
    private List<FoggNotes.Note> notes;
    private LinearLayout listNotes;
    private TextView txtSync, txtEmpty;
    private Button btnSync;
    private boolean syncing;

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(LocaleHelper.wrap(base));
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        ThemeManager.applyTheme(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_notes);
        bleManager = BleManager.getInstance(this);
        sender = new FoggAppData(bleManager);
        notes = FoggNotes.load(this);

        listNotes = findViewById(R.id.listNotes);
        txtSync = findViewById(R.id.txtSync);
        txtEmpty = findViewById(R.id.txtEmpty);
        btnSync = findViewById(R.id.btnSync);
        findViewById(R.id.btnBack).setOnClickListener(v -> finish());
        findViewById(R.id.btnAdd).setOnClickListener(v -> edit(-1));
        btnSync.setOnClickListener(v -> sync());
        render();
    }

    private void render() {
        listNotes.removeAllViews();
        for (int i = 0; i < notes.size(); i++) {
            FoggNotes.Note n = notes.get(i);
            View row = LayoutInflater.from(this).inflate(R.layout.item_fogg_app, listNotes, false);
            ((TextView) row.findViewById(R.id.txtAppName)).setText(n.title.isEmpty() ? getString(R.string.notes_untitled) : n.title);
            ((TextView) row.findViewById(R.id.txtAppInfo)).setText(n.body);
            Button b = row.findViewById(R.id.btnAppAction);
            b.setText(R.string.notes_delete);
            int at = i;
            b.setOnClickListener(v -> confirmDelete(at));
            row.setOnClickListener(v -> edit(at));
            listNotes.addView(row);
        }
        listNotes.setVisibility(notes.isEmpty() ? View.GONE : View.VISIBLE);
        txtEmpty.setVisibility(notes.isEmpty() ? View.VISIBLE : View.GONE);
        boolean synced = FoggNotes.synced(this);
        if (!syncing) {
            txtSync.setText(synced ? getString(R.string.notes_synced, notes.size())
                    : getString(R.string.notes_pending));
        }
        btnSync.setEnabled(!syncing);
    }

    private void edit(int index) {
        FoggNotes.Note old = index >= 0 ? notes.get(index) : null;
        int pad = (int) (16 * getResources().getDisplayMetrics().density);
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(pad, pad / 2, pad, 0);
        EditText title = new EditText(this);
        title.setHint(R.string.notes_hint_title);
        title.setSingleLine(true);
        title.setFilters(new InputFilter[] { new InputFilter.LengthFilter(FoggNotes.TITLE_MAX) });
        EditText body = new EditText(this);
        body.setHint(R.string.notes_hint_body);
        body.setMinLines(3);
        body.setFilters(new InputFilter[] { new InputFilter.LengthFilter(FoggNotes.BODY_MAX) });
        if (old != null) {
            title.setText(old.title);
            body.setText(old.body);
        }
        box.addView(title);
        box.addView(body);
        new AlertDialog.Builder(this)
                .setTitle(old == null ? R.string.notes_new : R.string.notes_edit)
                .setView(box)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(R.string.notes_save, (d, w) -> {
                    FoggNotes.Note n = new FoggNotes.Note(title.getText().toString().trim(), body.getText().toString().trim());
                    if (n.title.isEmpty() && n.body.isEmpty()) return;
                    if (index >= 0) notes.set(index, n);
                    else notes.add(n);
                    changed();
                })
                .show();
    }

    private void confirmDelete(int index) {
        new AlertDialog.Builder(this)
                .setTitle(R.string.notes_delete_title)
                .setMessage(notes.get(index).title)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(R.string.notes_delete, (d, w) -> {
                    notes.remove(index);
                    changed();
                })
                .show();
    }

    /** Kept on the phone at once; sent to the watch if it is connected. */
    private void changed() {
        FoggNotes.save(this, notes);
        render();
        if (bleManager.isSessionReady()) sync();
    }

    private void sync() {
        if (syncing) return;
        byte[] data = FoggNotes.encode(notes, ROOM);
        if (data == null) {
            toast(getString(R.string.notes_too_many));
            return;
        }
        syncing = true;
        txtSync.setText(R.string.notes_syncing);
        render();
        sender.send(FoggNotes.APP_ID, data, (error, detail) -> {
            syncing = false;
            if (error == null) {
                FoggNotes.setSynced(this);
            } else {
                toast(errorText(error, detail));
            }
            render();
            if (error != null) txtSync.setText(getString(R.string.notes_pending) + "\n" + errorText(error, detail));
        });
    }

    private String errorText(FoggAppData.Error e, String detail) {
        switch (e) {
            case NOT_CONNECTED: return getString(R.string.notes_err_connect);
            case NO_STORE: return getString(R.string.apps_not_available);
            case NOT_INSTALLED: return getString(R.string.notes_err_not_installed);
            case OLD_APP: return getString(R.string.notes_err_old);
            case TOO_BIG: return getString(R.string.notes_too_many);
            case RUNNING: return getString(R.string.notes_err_running);
            default: return getString(R.string.notes_err_other, detail == null ? e.name() : detail);
        }
    }

    private void toast(String s) {
        if (!isFinishing()) Toast.makeText(this, s, Toast.LENGTH_LONG).show();
    }
}
