package com.example.dialsender;

import android.content.Context;
import android.os.Bundle;
import android.view.View;
import android.widget.Button;
import android.widget.SeekBar;
import android.widget.TextView;
import android.widget.Toast;

import androidx.annotation.Nullable;
import androidx.appcompat.app.AppCompatActivity;

import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.FoggAppData;
import com.example.dialsender.ble.FoggRadar;
import com.example.dialsender.theme.ThemeManager;

/**
 * Phone-side settings companion for Radar Dragon ({@code firmware/apps/radar}): configures blink speed,
 * tone volume, zoom levels, and Dragon Balls per level, then sends the 12-byte config to the watch.
 */
public class RadarActivity extends AppCompatActivity {

    private BleManager bleManager;
    private FoggAppData sender;
    private FoggRadar.Config cfg;

    private TextView txtSync, txtSpeed, txtVolume, txtZoomLevels;
    private TextView txtBall0, txtBall1, txtBall2;
    private View rowBall1, rowBall2;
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
        setContentView(R.layout.activity_radar);
        bleManager = BleManager.getInstance(this);
        sender = new FoggAppData(bleManager);
        cfg = FoggRadar.load(this);

        txtSync = findViewById(R.id.txtSync);
        txtSpeed = findViewById(R.id.txtSpeed);
        txtVolume = findViewById(R.id.txtVolume);
        txtZoomLevels = findViewById(R.id.txtZoomLevels);
        txtBall0 = findViewById(R.id.txtBall0);
        txtBall1 = findViewById(R.id.txtBall1);
        txtBall2 = findViewById(R.id.txtBall2);
        rowBall1 = findViewById(R.id.rowBall1);
        rowBall2 = findViewById(R.id.rowBall2);
        btnSync = findViewById(R.id.btnSync);

        SeekBar seekSpeed = findViewById(R.id.seekSpeed);
        SeekBar seekVolume = findViewById(R.id.seekVolume);
        SeekBar seekZoomLevels = findViewById(R.id.seekZoomLevels);
        SeekBar seekBall0 = findViewById(R.id.seekBall0);
        SeekBar seekBall1 = findViewById(R.id.seekBall1);
        SeekBar seekBall2 = findViewById(R.id.seekBall2);

        seekSpeed.setProgress(cfg.blinkMs - 250);
        seekVolume.setProgress(cfg.volume);
        seekZoomLevels.setProgress(cfg.zoomLevels - 1);
        seekBall0.setProgress(cfg.balls[0] - 1);
        seekBall1.setProgress(cfg.balls[1] - 1);
        seekBall2.setProgress(cfg.balls[2] - 1);

        SeekBar.OnSeekBarChangeListener listener = new SeekBar.OnSeekBarChangeListener() {
            @Override
            public void onProgressChanged(SeekBar sb, int progress, boolean fromUser) {
                if (!fromUser) return;
                int id = sb.getId();
                if (id == R.id.seekSpeed) cfg.blinkMs = 250 + progress;
                else if (id == R.id.seekVolume) cfg.volume = progress;
                else if (id == R.id.seekZoomLevels) cfg.zoomLevels = 1 + progress;
                else if (id == R.id.seekBall0) cfg.balls[0] = 1 + progress;
                else if (id == R.id.seekBall1) cfg.balls[1] = 1 + progress;
                else if (id == R.id.seekBall2) cfg.balls[2] = 1 + progress;
                FoggRadar.save(RadarActivity.this, cfg);
                refreshLabels();
                txtSync.setText(R.string.radar_pending);
            }

            @Override public void onStartTrackingTouch(SeekBar sb) {}
            @Override public void onStopTrackingTouch(SeekBar sb) {}
        };

        seekSpeed.setOnSeekBarChangeListener(listener);
        seekVolume.setOnSeekBarChangeListener(listener);
        seekZoomLevels.setOnSeekBarChangeListener(listener);
        seekBall0.setOnSeekBarChangeListener(listener);
        seekBall1.setOnSeekBarChangeListener(listener);
        seekBall2.setOnSeekBarChangeListener(listener);

        findViewById(R.id.btnBack).setOnClickListener(v -> finish());
        btnSync.setOnClickListener(v -> sendToWatch());

        refreshLabels();
        txtSync.setText(bleManager.isSessionReady() ? R.string.radar_pending : R.string.radar_err_connect);
    }

    private void refreshLabels() {
        txtSpeed.setText(getString(R.string.radar_speed_fmt, cfg.blinkMs));
        txtVolume.setText(cfg.volume == 0
                ? getString(R.string.radar_volume_mute)
                : getString(R.string.radar_volume_fmt, cfg.volume));
        txtZoomLevels.setText(getString(R.string.radar_zooms_fmt, cfg.zoomLevels));
        txtBall0.setText(getString(R.string.radar_balls_fmt, 1, cfg.balls[0]));
        txtBall1.setText(getString(R.string.radar_balls_fmt, 2, cfg.balls[1]));
        txtBall2.setText(getString(R.string.radar_balls_fmt, 3, cfg.balls[2]));
        rowBall1.setVisibility(cfg.zoomLevels >= 2 ? View.VISIBLE : View.GONE);
        rowBall2.setVisibility(cfg.zoomLevels >= 3 ? View.VISIBLE : View.GONE);
    }

    private void sendToWatch() {
        if (syncing) return;
        syncing = true;
        btnSync.setEnabled(false);
        txtSync.setText(R.string.radar_syncing);
        sender.send(FoggRadar.APP_ID, FoggRadar.encode(cfg), (err, detail) -> {
            syncing = false;
            btnSync.setEnabled(true);
            if (err == null) {
                txtSync.setText(R.string.radar_synced);
                Toast.makeText(this, R.string.radar_synced, Toast.LENGTH_SHORT).show();
            } else {
                txtSync.setText(errorText(err, detail));
            }
        });
    }

    private String errorText(FoggAppData.Error err, String detail) {
        switch (err) {
            case NOT_CONNECTED: return getString(R.string.radar_err_connect);
            case NOT_INSTALLED: return getString(R.string.radar_err_not_installed);
            case OLD_APP:
            case NO_STORE: return getString(R.string.radar_err_old);
            case RUNNING: return getString(R.string.radar_err_running);
            default: return getString(R.string.radar_err_other, detail != null ? detail : err.name());
        }
    }
}
