package com.example.dialsender.views;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.view.View;

import com.example.dialsender.ble.NightMovement;
import com.example.dialsender.theme.ThemeManager;

import java.util.Locale;

/** One bar per minute of the night: seconds of movement, 0 to 60. */
public class NightMovementView extends View {

    private final ThemeManager.AppTheme theme;
    private final Paint bar = new Paint();
    private final Paint off = new Paint();
    private final Paint label = new Paint(Paint.ANTI_ALIAS_FLAG);
    private byte[] minutes = new byte[0];
    private int from, to;

    public NightMovementView(Context context) {
        super(context);
        theme = ThemeManager.getTheme(context);
        bar.setColor(theme.accentSleep);
        off.setColor(theme.textMuted);
        off.setAlpha(60);
        label.setColor(theme.textMuted);
        label.setTextSize(10 * getResources().getDisplayMetrics().scaledDensity);
        label.setTextAlign(Paint.Align.CENTER);
    }

    public void setData(byte[] minutes, int from, int to) {
        this.minutes = minutes;
        this.from = Math.max(0, from);
        this.to = Math.max(this.from + 1, Math.min(to, minutes.length));
        invalidate();
    }

    @Override
    protected void onDraw(Canvas canvas) {
        if (minutes.length == 0)
            return;
        float labels = label.getTextSize() * 1.6f;
        float h = getHeight() - labels;
        float step = getWidth() / (float) (to - from);
        for (int m = from; m < to; m++) {
            int v = minutes[m] & 0xFF;
            float x = (m - from) * step;
            if (v == NightMovement.NOT_WORN) {
                canvas.drawRect(x, 0, x + step, h, off);
            } else if (v > 0) {
                float top = h * (1 - Math.max(0.04f, Math.min(60, v) / 60f));
                canvas.drawRect(x, top, x + Math.max(1f, step), h, bar);
            }
        }
        for (int m = from; m < to; m++) {
            if (m % 120 != 0)
                continue;
            float x = Math.max(label.getTextSize(), Math.min(getWidth() - label.getTextSize(), (m - from) * step));
            canvas.drawText(String.format(Locale.US, "%02d", (20 + m / 60) % 24), x, getHeight() - labels * 0.2f, label);
        }
    }
}
