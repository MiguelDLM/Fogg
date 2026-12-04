package com.example.dialsender;

import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.text.format.DateUtils;
import android.text.format.Formatter;
import android.view.View;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.ProgressBar;
import android.widget.TextView;

import androidx.annotation.Nullable;
import androidx.appcompat.app.AlertDialog;
import androidx.appcompat.app.AppCompatActivity;

import com.example.dialsender.theme.ThemeManager;
import com.example.dialsender.update.AppRelease;
import com.example.dialsender.update.AppUpdater;

import java.io.File;

/**
 * The app's own updates (AppUpdater): installed and latest version, the release notes, download with
 * progress and checks, then Android's installer. Opened from Settings and from the update notification.
 */
public class UpdateActivity extends AppCompatActivity {

    private TextView txtInstalled, txtLatest, txtState, txtNotes;
    private ProgressBar prog;
    private Button btnCheck, btnInstall;
    private View cardNotes;
    private AppRelease latest;
    private File downloaded;
    private boolean busy;

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(LocaleHelper.wrap(base));
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        ThemeManager.applyTheme(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_update);
        txtInstalled = findViewById(R.id.txtInstalled);
        txtLatest = findViewById(R.id.txtLatest);
        txtState = findViewById(R.id.txtState);
        txtNotes = findViewById(R.id.txtNotes);
        prog = findViewById(R.id.progDownload);
        btnCheck = findViewById(R.id.btnCheck);
        btnInstall = findViewById(R.id.btnInstall);
        cardNotes = findViewById(R.id.cardNotes);

        findViewById(R.id.btnBack).setOnClickListener(v -> finish());
        btnCheck.setOnClickListener(v -> check());
        btnInstall.setOnClickListener(v -> install());
        CheckBox auto = findViewById(R.id.chkAuto);
        auto.setChecked(AppUpdater.autoEnabled(this));
        auto.setOnCheckedChangeListener((b, on) -> AppUpdater.setAutoEnabled(this, on));

        txtInstalled.setText(getString(R.string.update_installed, AppUpdater.installedVersion(this)));
        long last = AppUpdater.lastCheck(this);
        txtLatest.setText(last == 0 ? getString(R.string.update_never_checked)
                : getString(R.string.update_last_check, DateUtils.getRelativeTimeSpanString(last)));
        check();
    }

    @Override
    protected void onResume() {
        super.onResume();
        // Back from the "install unknown apps" switch: go on if it is on now.
        if (downloaded != null && downloaded.isFile() && AppUpdater.canInstall(this))
            txtState.setText(R.string.update_ready);
    }

    private void check() {
        if (busy)
            return;
        busy = true;
        btnCheck.setEnabled(false);
        txtState.setText(R.string.update_checking);
        AppUpdater.check(this, (r, err) -> {
            busy = false;
            btnCheck.setEnabled(true);
            latest = r;
            if (r == null) {
                txtState.setText(getString(R.string.update_err_check, err));
                return;
            }
            txtLatest.setText(getString(R.string.update_latest, r.version));
            boolean newer = r.isNewerThan(AppUpdater.installedVersion(this));
            cardNotes.setVisibility(r.notes.isEmpty() ? View.GONE : View.VISIBLE);
            txtNotes.setText(r.notes);
            if (!newer) {
                txtState.setText(R.string.update_up_to_date);
                btnInstall.setVisibility(View.GONE);
            } else if (r.apkUrl == null) {
                txtState.setText(R.string.update_err_no_apk);
                btnInstall.setVisibility(View.GONE);
            } else {
                txtState.setText(getString(R.string.update_available, r.version,
                        Formatter.formatShortFileSize(this, r.apkSize)));
                btnInstall.setVisibility(View.VISIBLE);
                btnInstall.setText(R.string.update_install);
            }
        });
    }

    private void install() {
        if (latest == null || busy)
            return;
        if (downloaded != null && downloaded.isFile()) {
            launchInstaller();
            return;
        }
        busy = true;
        btnInstall.setEnabled(false);
        btnCheck.setEnabled(false);
        prog.setVisibility(View.VISIBLE);
        prog.setProgress(0);
        txtState.setText(R.string.update_downloading);
        AppUpdater.download(this, latest, new AppUpdater.Progress() {
            @Override
            public void onProgress(long done, long total) {
                if (total > 0)
                    prog.setProgress((int) (done * 1000 / total));
                txtState.setText(getString(R.string.update_downloading_fmt,
                        Formatter.formatShortFileSize(UpdateActivity.this, done),
                        Formatter.formatShortFileSize(UpdateActivity.this, total)));
            }

            @Override
            public void onDone(File apk, String error) {
                busy = false;
                btnInstall.setEnabled(true);
                btnCheck.setEnabled(true);
                prog.setVisibility(View.GONE);
                if (apk == null) {
                    if (error != null && error.startsWith("SIGNER:"))
                        signerMismatch();
                    else
                        txtState.setText(getString(R.string.update_err_download, error));
                    return;
                }
                downloaded = apk;
                txtState.setText(R.string.update_ready);
                launchInstaller();
            }
        });
    }

    private void launchInstaller() {
        if (!AppUpdater.canInstall(this)) {
            new AlertDialog.Builder(this)
                    .setTitle(R.string.update_title)
                    .setMessage(R.string.update_need_permission)
                    .setNegativeButton(android.R.string.cancel, null)
                    .setPositiveButton(R.string.update_open_settings,
                            (d, w) -> startActivity(AppUpdater.installPermissionSettings(this)))
                    .show();
            return;
        }
        startActivity(AppUpdater.installIntent(this, downloaded));
    }

    /** The release is signed with another key than this copy of the app: Android would refuse it. */
    private void signerMismatch() {
        txtState.setText(R.string.update_err_signer);
        new AlertDialog.Builder(this)
                .setTitle(R.string.update_title)
                .setMessage(R.string.update_signer_explain)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(R.string.update_open_releases, (d, w) ->
                        startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(AppUpdater.RELEASES_PAGE))))
                .show();
    }
}
