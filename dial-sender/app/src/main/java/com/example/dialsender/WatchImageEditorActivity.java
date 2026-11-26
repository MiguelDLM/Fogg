package com.example.dialsender;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Matrix;
import android.media.ExifInterface;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.widget.Button;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;

import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.annotation.Nullable;
import androidx.appcompat.app.AlertDialog;
import androidx.appcompat.app.AppCompatActivity;

import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.WatchCustomCaps;
import com.example.dialsender.theme.ThemeManager;
import com.example.dialsender.views.WatchImageCropView;

import java.io.InputStream;
import java.util.Locale;

/**
 * Basic image editor (crop, pan, zoom, rotate, background toggle) with a clear
 * watch-area overlay before encoding to IMG1 (RGB565-RLE) and sending over 07F1.
 */
public class WatchImageEditorActivity extends AppCompatActivity implements BleManager.BleStateListener {

    private WatchImageCropView cropView;
    private TextView txtZoomInfo;
    private Button btnAreaMode;
    private Button btnBgToggle;
    private Button btnSendImage;

    private BleManager bleManager;
    private final Handler handler = new Handler(Looper.getMainLooper());

    private static final int FULL_SCREEN_PX = 466;
    private static final int SQUARE_SAFE_PX = 300;
    private int targetW = FULL_SCREEN_PX;
    private int targetH = FULL_SCREEN_PX;
    private int maxBytes = WatchCustomCaps.DEFAULT_MAX_BYTES;

    private Bitmap loadedBitmap;
    private boolean isSending = false;
    private AlertDialog progressDialog;
    private ProgressBar progressBar;

    private final ActivityResultLauncher<String> pickImageLauncher = registerForActivityResult(
            new ActivityResultContracts.GetContent(), uri -> {
                if (uri != null) {
                    loadImageFromUri(uri);
                } else if (!cropView.hasBitmap()) {
                    finish();
                }
            });

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(LocaleHelper.wrap(base));
    }

    @Override
    protected void onCreate(@Nullable Bundle savedInstanceState) {
        ThemeManager.applyTheme(this);
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_watch_image_editor);

        bleManager = BleManager.getInstance(this);
        WatchCustomCaps.Caps caps = bleManager.getCustomCaps();
        if (caps != null && caps.maxBytes > 0) {
            maxBytes = caps.maxBytes;
        }

        cropView = findViewById(R.id.cropView);
        txtZoomInfo = findViewById(R.id.txtZoomInfo);
        btnAreaMode = findViewById(R.id.btnAreaMode);
        btnBgToggle = findViewById(R.id.btnBgToggle);
        btnSendImage = findViewById(R.id.btnSendImage);

        cropView.setFullScreenMode(true, FULL_SCREEN_PX, FULL_SCREEN_PX);
        cropView.setOnTransformListener(zoomRatio ->
                txtZoomInfo.setText(String.format(Locale.US, "%d%%", Math.round(zoomRatio * 100f))));

        findViewById(R.id.btnBack).setOnClickListener(v -> finish());
        btnAreaMode.setOnClickListener(v -> {
            boolean nextFull = !cropView.isFullScreenMode();
            int size = nextFull ? FULL_SCREEN_PX : SQUARE_SAFE_PX;
            targetW = size;
            targetH = size;
            cropView.setFullScreenMode(nextFull, size, size);
            btnAreaMode.setText(nextFull ? R.string.custom_image_mode_full : R.string.custom_image_mode_square);
        });
        findViewById(R.id.btnZoomOut).setOnClickListener(v -> cropView.zoomBy(0.85f));
        findViewById(R.id.btnZoomIn).setOnClickListener(v -> cropView.zoomBy(1.18f));
        findViewById(R.id.btnRotate).setOnClickListener(v -> cropView.rotate90());
        findViewById(R.id.btnFit).setOnClickListener(v -> cropView.fitInside());
        findViewById(R.id.btnFill).setOnClickListener(v -> cropView.fillFrame());

        btnBgToggle.setOnClickListener(v -> {
            boolean nextWhite = !cropView.isWhiteBackground();
            cropView.setWhiteBackground(nextWhite);
            btnBgToggle.setText(nextWhite ? R.string.custom_image_bg_white : R.string.custom_image_bg_black);
        });

        findViewById(R.id.btnPickImage).setOnClickListener(v -> pickImageLauncher.launch("image/*"));
        btnSendImage.setOnClickListener(v -> sendCroppedImage());

        bleManager.addListener(this);

        // Open image picker immediately on first entry
        pickImageLauncher.launch("image/*");
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        bleManager.removeListener(this);
        if (progressDialog != null && progressDialog.isShowing()) {
            progressDialog.dismiss();
        }
        if (loadedBitmap != null && !loadedBitmap.isRecycled()) {
            loadedBitmap.recycle();
            loadedBitmap = null;
        }
    }

    private void loadImageFromUri(Uri uri) {
        new Thread(() -> {
            try {
                Bitmap decoded = decodeWithExif(uri);
                if (decoded == null) {
                    throw new Exception(getString(R.string.custom_image_invalid));
                }
                handler.post(() -> {
                    if (isFinishing() || isDestroyed()) {
                        decoded.recycle();
                        return;
                    }
                    Bitmap prev = loadedBitmap;
                    loadedBitmap = decoded;
                    cropView.setBitmap(decoded);
                    btnSendImage.setEnabled(true);
                    if (prev != null && !prev.isRecycled()) {
                        prev.recycle();
                    }
                });
            } catch (Exception e) {
                handler.post(() -> {
                    if (!isFinishing()) {
                        Toast.makeText(this, getString(R.string.custom_image_invalid), Toast.LENGTH_LONG).show();
                    }
                });
            }
        }).start();
    }

    private Bitmap decodeWithExif(Uri uri) throws Exception {
        // First read bounds to avoid OOM on huge camera photos
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            if (in == null) return null;
            BitmapFactory.decodeStream(in, null, bounds);
        }
        int maxDim = Math.max(bounds.outWidth, bounds.outHeight);
        int sample = 1;
        while (maxDim / sample > 2048) {
            sample *= 2;
        }

        BitmapFactory.Options opts = new BitmapFactory.Options();
        opts.inSampleSize = sample;
        Bitmap bmp;
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            if (in == null) return null;
            bmp = BitmapFactory.decodeStream(in, null, opts);
        }
        if (bmp == null) return null;

        int rotation = 0;
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            if (in != null) {
                ExifInterface exif = new ExifInterface(in);
                int orientation = exif.getAttributeInt(
                        ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL);
                if (orientation == ExifInterface.ORIENTATION_ROTATE_90) rotation = 90;
                else if (orientation == ExifInterface.ORIENTATION_ROTATE_180) rotation = 180;
                else if (orientation == ExifInterface.ORIENTATION_ROTATE_270) rotation = 270;
            }
        } catch (Exception ignored) {
        }

        if (rotation != 0) {
            Matrix m = new Matrix();
            m.postRotate(rotation);
            Bitmap rotated = Bitmap.createBitmap(bmp, 0, 0, bmp.getWidth(), bmp.getHeight(), m, true);
            if (rotated != bmp) bmp.recycle();
            return rotated;
        }
        return bmp;
    }

    private void sendCroppedImage() {
        if (!cropView.hasBitmap()) return;
        if (!bleManager.isSessionReady()) {
            Toast.makeText(this, getString(R.string.device_not_connected), Toast.LENGTH_SHORT).show();
            return;
        }

        // Capture exact WYSIWYG bitmap on UI thread (fast, 300x300)
        Bitmap cropped = cropView.renderCroppedBitmap(targetW, targetH);

        progressBar = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        progressBar.setIndeterminate(true);
        progressBar.setKeepScreenOn(true);
        int pad = (int) (16 * getResources().getDisplayMetrics().density);
        progressBar.setPadding(pad, pad, pad, pad);

        progressDialog = new AlertDialog.Builder(this)
                .setTitle(R.string.custom_image_title)
                .setMessage(R.string.device_file_preparing)
                .setCancelable(false)
                .setView(progressBar)
                .create();
        progressDialog.show();

        new Thread(() -> {
            try {
                int[] pixels = new int[targetW * targetH];
                cropped.getPixels(pixels, 0, targetW, 0, 0, targetW, targetH);
                cropped.recycle();
                byte[] img1 = WatchCustomCaps.encodeImg1Rgb565Rle(targetW, targetH, pixels, maxBytes);
                handler.post(() -> {
                    if (isFinishing() || isDestroyed()) return;
                    progressDialog.setMessage(getString(R.string.device_file_sending));
                    progressBar.setIndeterminate(false);
                    progressBar.setMax(100);
                    isSending = true;
                    bleManager.startFileTransfer(img1, WatchCustomCaps.KEY_CUSTOM_IMAGE);
                });
            } catch (Exception e) {
                cropped.recycle();
                handler.post(() -> {
                    if (progressDialog != null) progressDialog.dismiss();
                    if (!isFinishing()) {
                        Toast.makeText(this,
                                getString(R.string.device_file_error, getString(R.string.custom_image_title), e.getMessage()),
                                Toast.LENGTH_LONG).show();
                    }
                });
            }
        }).start();
    }

    @Override
    public void onConnectionStateChange(boolean connected, boolean sessionReady) {
        // Nothing special needed here; sendCroppedImage checks sessionReady.
    }

    @Override
    public void onHealthDataReceived(String keyName, byte[] payload) {}

    @Override
    public void onHealthSyncComplete() {}

    @Override
    public void onLogUpdated() {}

    @Override
    public void onTransferProgress(int percent, long bytesTransferred, long totalBytes) {
        if (isSending && progressDialog != null && progressBar != null) {
            progressBar.setProgress(percent);
            progressDialog.setMessage(getString(R.string.device_file_progress,
                    percent, bytesTransferred / 1024, totalBytes / 1024));
        }
    }

    @Override
    public void onTransferComplete() {
        if (isSending) {
            isSending = false;
            if (progressDialog != null) progressDialog.dismiss();
            Toast.makeText(this,
                    getString(R.string.device_file_ok, getString(R.string.custom_image_title)),
                    Toast.LENGTH_SHORT).show();
            finish();
        }
    }

    @Override
    public void onTransferFailed(String reason) {
        if (isSending) {
            isSending = false;
            if (progressDialog != null) progressDialog.dismiss();
            Toast.makeText(this,
                    getString(R.string.device_file_error, getString(R.string.custom_image_title), reason),
                    Toast.LENGTH_LONG).show();
        }
    }
}
