package com.example.dialsender.views;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.DashPathEffect;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.util.AttributeSet;
import android.view.GestureDetector;
import android.view.MotionEvent;
import android.view.ScaleGestureDetector;
import android.view.View;

import androidx.annotation.Nullable;

import com.example.dialsender.theme.ThemeManager;

/**
 * Interactive crop/pan/zoom/rotate preview for the watch custom image (07F1).
 *
 * <p>Clearly marks:
 * <ul>
 *   <li>The outer round watch screen (466x466 proportional bezel)</li>
 *   <li>The exact centered square area sent to the watch (default 300x300)</li>
 * </ul>
 */
public class WatchImageCropView extends View {

    public interface OnTransformListener {
        void onTransformChanged(float zoomRatio);
    }

    private static final float WATCH_SCREEN_PX = 466f;

    private Bitmap bitmap;
    private int targetW = 466;
    private int targetH = 466;
    private boolean fullScreenMode = true;
    private boolean whiteBackground = false;

    private final Matrix imageMatrix = new Matrix();
    private final float[] matrixValues = new float[9];
    private float baseFitScale = 1f;

    private final RectF cropRect = new RectF();
    private float watchRadius = 0f;
    private boolean isInteracting = false;

    private final Paint bmpPaint = new Paint(Paint.FILTER_BITMAP_FLAG | Paint.ANTI_ALIAS_FLAG);
    private final Paint bgFillPaint = new Paint();
    private final Paint scrimPaint = new Paint();
    private final Paint watchBezelPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint cropBorderPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint cornerPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint gridPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint labelBgPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint labelTextPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path scrimPath = new Path();

    private ScaleGestureDetector scaleDetector;
    private GestureDetector gestureDetector;
    private float lastTouchX;
    private float lastTouchY;
    private int activePointerId = MotionEvent.INVALID_POINTER_ID;
    private OnTransformListener transformListener;

    private float dp;

    public WatchImageCropView(Context context) {
        super(context);
        init(context);
    }

    public WatchImageCropView(Context context, @Nullable AttributeSet attrs) {
        super(context, attrs);
        init(context);
    }

    public WatchImageCropView(Context context, @Nullable AttributeSet attrs, int defStyleAttr) {
        super(context, attrs, defStyleAttr);
        init(context);
    }

    private void init(Context context) {
        dp = context.getResources().getDisplayMetrics().density;
        int accent = ThemeManager.getTheme(context).accentPrimary;

        bgFillPaint.setStyle(Paint.Style.FILL);
        bgFillPaint.setColor(Color.BLACK);

        scrimPaint.setStyle(Paint.Style.FILL);
        scrimPaint.setColor(0xB8000000);

        watchBezelPaint.setStyle(Paint.Style.STROKE);
        watchBezelPaint.setStrokeWidth(1.5f * dp);
        watchBezelPaint.setColor(0x66FFFFFF);
        watchBezelPaint.setPathEffect(new DashPathEffect(new float[] { 6f * dp, 5f * dp }, 0f));

        cropBorderPaint.setStyle(Paint.Style.STROKE);
        cropBorderPaint.setStrokeWidth(2f * dp);
        cropBorderPaint.setColor(accent);

        cornerPaint.setStyle(Paint.Style.STROKE);
        cornerPaint.setStrokeWidth(3.5f * dp);
        cornerPaint.setStrokeCap(Paint.Cap.SQUARE);
        cornerPaint.setColor(Color.WHITE);

        gridPaint.setStyle(Paint.Style.STROKE);
        gridPaint.setStrokeWidth(1f * dp);
        gridPaint.setColor(0x55FFFFFF);

        labelBgPaint.setStyle(Paint.Style.FILL);
        labelBgPaint.setColor(0xCC111111);

        labelTextPaint.setColor(Color.WHITE);
        labelTextPaint.setTextSize(11f * dp);
        labelTextPaint.setTextAlign(Paint.Align.CENTER);

        scaleDetector = new ScaleGestureDetector(context, new ScaleGestureDetector.SimpleOnScaleGestureListener() {
            @Override
            public boolean onScale(ScaleGestureDetector detector) {
                if (bitmap == null) return false;
                applyScale(detector.getScaleFactor(), detector.getFocusX(), detector.getFocusY());
                return true;
            }
        });

        gestureDetector = new GestureDetector(context, new GestureDetector.SimpleOnGestureListener() {
            @Override
            public boolean onDoubleTap(MotionEvent e) {
                if (bitmap == null) return false;
                float current = getCurrentScale();
                if (current > baseFitScale * 1.35f) {
                    fitInside();
                } else {
                    applyScale(2.0f, e.getX(), e.getY());
                }
                return true;
            }
        });
    }

    public void setOnTransformListener(@Nullable OnTransformListener listener) {
        this.transformListener = listener;
    }

    public void setFullScreenMode(boolean fullScreen, int w, int h) {
        this.fullScreenMode = fullScreen;
        this.targetW = Math.max(16, w);
        this.targetH = Math.max(16, h);
        computeGeometry(getWidth(), getHeight());
        if (bitmap != null) {
            fitInside();
        }
        invalidate();
    }

    public boolean isFullScreenMode() {
        return fullScreenMode;
    }

    public int getTargetWidth() {
        return targetW;
    }

    public int getTargetHeight() {
        return targetH;
    }

    public void setBitmap(@Nullable Bitmap bmp) {
        this.bitmap = bmp;
        if (getWidth() > 0 && getHeight() > 0) {
            fitInside();
        }
        invalidate();
    }

    public boolean hasBitmap() {
        return bitmap != null;
    }

    public void setWhiteBackground(boolean white) {
        this.whiteBackground = white;
        bgFillPaint.setColor(white ? Color.WHITE : Color.BLACK);
        invalidate();
    }

    public boolean isWhiteBackground() {
        return whiteBackground;
    }

    public void fitInside() {
        if (bitmap == null || cropRect.isEmpty()) return;
        float bw = bitmap.getWidth();
        float bh = bitmap.getHeight();
        float scale = Math.min(cropRect.width() / bw, cropRect.height() / bh);
        baseFitScale = Math.max(0.01f, scale);
        imageMatrix.reset();
        imageMatrix.postTranslate(-bw / 2f, -bh / 2f);
        imageMatrix.postScale(scale, scale);
        imageMatrix.postTranslate(cropRect.centerX(), cropRect.centerY());
        notifyTransform();
        invalidate();
    }

    public void fillFrame() {
        if (bitmap == null || cropRect.isEmpty()) return;
        float bw = bitmap.getWidth();
        float bh = bitmap.getHeight();
        float fit = Math.min(cropRect.width() / bw, cropRect.height() / bh);
        baseFitScale = Math.max(0.01f, fit);
        float fill = Math.max(cropRect.width() / bw, cropRect.height() / bh);
        imageMatrix.reset();
        imageMatrix.postTranslate(-bw / 2f, -bh / 2f);
        imageMatrix.postScale(fill, fill);
        imageMatrix.postTranslate(cropRect.centerX(), cropRect.centerY());
        notifyTransform();
        invalidate();
    }

    public void zoomBy(float factor) {
        if (bitmap == null || cropRect.isEmpty()) return;
        applyScale(factor, cropRect.centerX(), cropRect.centerY());
    }

    public void rotate90() {
        if (bitmap == null || cropRect.isEmpty()) return;
        imageMatrix.postRotate(90f, cropRect.centerX(), cropRect.centerY());
        invalidate();
    }

    private void applyScale(float factor, float pivotX, float pivotY) {
        float current = getCurrentScale();
        float minScale = baseFitScale * 0.25f;
        float maxScale = baseFitScale * 12f;
        float target = current * factor;
        if (target < minScale) {
            factor = minScale / current;
        } else if (target > maxScale) {
            factor = maxScale / current;
        }
        imageMatrix.postScale(factor, factor, pivotX, pivotY);
        notifyTransform();
        invalidate();
    }

    private float getCurrentScale() {
        imageMatrix.getValues(matrixValues);
        float sx = matrixValues[Matrix.MSCALE_X];
        float ky = matrixValues[Matrix.MSKEW_Y];
        return (float) Math.hypot(sx, ky);
    }

    private void notifyTransform() {
        if (transformListener != null && baseFitScale > 0f) {
            transformListener.onTransformChanged(getCurrentScale() / baseFitScale);
        }
    }

    /**
     * Renders the exact contents inside {@link #cropRect} to a {@code outW x outH} ARGB_8888 bitmap.
     */
    public Bitmap renderCroppedBitmap(int outW, int outH) {
        Bitmap out = Bitmap.createBitmap(outW, outH, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(out);
        canvas.drawColor(whiteBackground ? Color.WHITE : Color.BLACK);
        if (bitmap != null && !cropRect.isEmpty()) {
            Matrix exportMatrix = new Matrix(imageMatrix);
            exportMatrix.postTranslate(-cropRect.left, -cropRect.top);
            exportMatrix.postScale(outW / cropRect.width(), outH / cropRect.height());
            canvas.drawBitmap(bitmap, exportMatrix, bmpPaint);
        }
        return out;
    }

    @Override
    protected void onSizeChanged(int w, int h, int oldw, int oldh) {
        super.onSizeChanged(w, h, oldw, oldh);
        computeGeometry(w, h);
        if (bitmap != null) {
            fitInside();
        }
    }

    private void computeGeometry(int w, int h) {
        if (w <= 0 || h <= 0) return;
        float margin = 22f * dp;
        float availW = Math.max(1f, w - 2f * margin);
        float availH = Math.max(1f, h - 2f * margin);
        float watchDiameter = Math.min(availW, availH);
        watchRadius = watchDiameter / 2f;

        float cx = w / 2f;
        float cy = h / 2f;
        if (fullScreenMode) {
            cropRect.set(cx - watchRadius, cy - watchRadius, cx + watchRadius, cy + watchRadius);
        } else {
            float ratioW = targetW / WATCH_SCREEN_PX;
            float ratioH = targetH / WATCH_SCREEN_PX;
            float cropW = watchDiameter * Math.min(0.92f, ratioW);
            float cropH = watchDiameter * Math.min(0.92f, ratioH);
            cropRect.set(cx - cropW / 2f, cy - cropH / 2f, cx + cropW / 2f, cy + cropH / 2f);
        }
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (bitmap == null) return false;
        scaleDetector.onTouchEvent(event);
        gestureDetector.onTouchEvent(event);

        int action = event.getActionMasked();
        switch (action) {
            case MotionEvent.ACTION_DOWN:
                isInteracting = true;
                activePointerId = event.getPointerId(0);
                lastTouchX = event.getX();
                lastTouchY = event.getY();
                invalidate();
                break;

            case MotionEvent.ACTION_MOVE:
                if (!scaleDetector.isInProgress() && activePointerId != MotionEvent.INVALID_POINTER_ID) {
                    int idx = event.findPointerIndex(activePointerId);
                    if (idx >= 0) {
                        float x = event.getX(idx);
                        float y = event.getY(idx);
                        imageMatrix.postTranslate(x - lastTouchX, y - lastTouchY);
                        lastTouchX = x;
                        lastTouchY = y;
                        invalidate();
                    }
                }
                break;

            case MotionEvent.ACTION_POINTER_UP: {
                int pointerIndex = event.getActionIndex();
                int pointerId = event.getPointerId(pointerIndex);
                if (pointerId == activePointerId) {
                    int newIndex = pointerIndex == 0 ? 1 : 0;
                    lastTouchX = event.getX(newIndex);
                    lastTouchY = event.getY(newIndex);
                    activePointerId = event.getPointerId(newIndex);
                }
                break;
            }

            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_CANCEL:
                activePointerId = MotionEvent.INVALID_POINTER_ID;
                isInteracting = false;
                invalidate();
                break;
        }
        return true;
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        int w = getWidth();
        int h = getHeight();
        if (w <= 0 || h <= 0) return;

        float cx = w / 2f;
        float cy = h / 2f;

        // 1. Background behind the crop area (black or white)
        canvas.drawColor(0xFF0E0E10);
        if (fullScreenMode) {
            canvas.drawCircle(cx, cy, watchRadius, bgFillPaint);
        } else {
            canvas.drawRect(cropRect, bgFillPaint);
        }

        // 2. User image
        if (bitmap != null) {
            canvas.drawBitmap(bitmap, imageMatrix, bmpPaint);
        }

        // 3. Dark scrim outside the visible watch area
        scrimPath.reset();
        scrimPath.setFillType(Path.FillType.EVEN_ODD);
        scrimPath.addRect(0f, 0f, w, h, Path.Direction.CW);
        if (fullScreenMode) {
            scrimPath.addCircle(cx, cy, watchRadius, Path.Direction.CW);
        } else {
            scrimPath.addRect(cropRect, Path.Direction.CW);
        }
        canvas.drawPath(scrimPath, scrimPaint);

        // 4. Optional 3x3 rule-of-thirds grid while dragging/zooming
        if (isInteracting && bitmap != null) {
            canvas.save();
            if (fullScreenMode) {
                Path clipCircle = new Path();
                clipCircle.addCircle(cx, cy, watchRadius, Path.Direction.CW);
                canvas.clipPath(clipCircle);
            }
            float dx = cropRect.width() / 3f;
            float dy = cropRect.height() / 3f;
            for (int i = 1; i <= 2; i++) {
                canvas.drawLine(cropRect.left + dx * i, cropRect.top,
                        cropRect.left + dx * i, cropRect.bottom, gridPaint);
                canvas.drawLine(cropRect.left, cropRect.top + dy * i,
                        cropRect.right, cropRect.top + dy * i, gridPaint);
            }
            canvas.restore();
        }

        // 5. Area border
        if (fullScreenMode) {
            canvas.drawCircle(cx, cy, watchRadius, cropBorderPaint);
        } else {
            // Outer circular watch screen reference (466x466 bezel)
            canvas.drawCircle(cx, cy, watchRadius, watchBezelPaint);
            // Inner centered square border + corner brackets
            canvas.drawRect(cropRect, cropBorderPaint);
            float cLen = 16f * dp;
            canvas.drawLine(cropRect.left, cropRect.top, cropRect.left + cLen, cropRect.top, cornerPaint);
            canvas.drawLine(cropRect.left, cropRect.top, cropRect.left, cropRect.top + cLen, cornerPaint);
            canvas.drawLine(cropRect.right, cropRect.top, cropRect.right - cLen, cropRect.top, cornerPaint);
            canvas.drawLine(cropRect.right, cropRect.top, cropRect.right, cropRect.top + cLen, cornerPaint);
            canvas.drawLine(cropRect.left, cropRect.bottom, cropRect.left + cLen, cropRect.bottom, cornerPaint);
            canvas.drawLine(cropRect.left, cropRect.bottom, cropRect.left, cropRect.bottom - cLen, cornerPaint);
            canvas.drawLine(cropRect.right, cropRect.bottom, cropRect.right - cLen, cropRect.bottom, cornerPaint);
            canvas.drawLine(cropRect.right, cropRect.bottom, cropRect.right, cropRect.bottom - cLen, cornerPaint);
        }

        // 6. Compact dimension pill right above the active area
        String pill = targetW + " × " + targetH + " px";
        float tw = labelTextPaint.measureText(pill);
        float padH = 8f * dp;
        float padV = 4f * dp;
        float pillCy = Math.max(16f * dp, cropRect.top - 12f * dp);
        RectF pillRect = new RectF(
                cx - tw / 2f - padH,
                pillCy - 8f * dp - padV,
                cx + tw / 2f + padH,
                pillCy + 4f * dp + padV
        );
        canvas.drawRoundRect(pillRect, 10f * dp, 10f * dp, labelBgPaint);
        canvas.drawText(pill, cx, pillCy + 2f * dp, labelTextPaint);
    }
}
