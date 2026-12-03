package com.example.dialsender.ble;

import android.content.Context;
import android.content.SharedPreferences;

/**
 * Config model and 12-byte binary codec for the Radar Dragon watch app ({@code firmware/apps/radar}).
 *
 * <p>Layout (little-endian, matches {@code radar_cfg_t} in {@code radar/main.c}):
 * <pre>
 *   0..3   u32 magic        0x52444331 ("RDC1")
 *   4..5   u16 blink_ms     250..1500
 *   6      u8  volume       0..16 (0 = mute)
 *   7      u8  zoom_levels  1..3
 *   8..10  u8  balls[3]     1..3 per zoom level
 *   11     u8  reserved     0
 * </pre>
 */
public final class FoggRadar {

    public static final int APP_ID = 0x00000F02;
    public static final int MAGIC = 0x52444331;
    public static final int SIZE = 12;

    private static final String PREFS = "fogg_radar";
    private static final String K_BLINK = "blink_ms";
    private static final String K_VOL = "volume";
    private static final String K_ZOOMS = "zoom_levels";
    private static final String K_B0 = "b0";
    private static final String K_B1 = "b1";
    private static final String K_B2 = "b2";

    private FoggRadar() {}

    public static final class Config {
        public int blinkMs = 566;
        public int volume = 16;
        public int zoomLevels = 3;
        public int[] balls = new int[] { 3, 2, 1 };

        public Config clamp() {
            if (blinkMs < 250) blinkMs = 250;
            if (blinkMs > 1500) blinkMs = 1500;
            if (volume < 0) volume = 0;
            if (volume > 16) volume = 16;
            if (zoomLevels < 1) zoomLevels = 1;
            if (zoomLevels > 3) zoomLevels = 3;
            for (int i = 0; i < 3; i++) {
                if (balls[i] < 1) balls[i] = 1;
                if (balls[i] > 3) balls[i] = 3;
            }
            return this;
        }
    }

    public static byte[] encode(Config c) {
        c.clamp();
        byte[] out = new byte[SIZE];
        out[0] = (byte) (MAGIC & 0xFF);
        out[1] = (byte) ((MAGIC >> 8) & 0xFF);
        out[2] = (byte) ((MAGIC >> 16) & 0xFF);
        out[3] = (byte) ((MAGIC >> 24) & 0xFF);
        out[4] = (byte) (c.blinkMs & 0xFF);
        out[5] = (byte) ((c.blinkMs >> 8) & 0xFF);
        out[6] = (byte) c.volume;
        out[7] = (byte) c.zoomLevels;
        out[8] = (byte) c.balls[0];
        out[9] = (byte) c.balls[1];
        out[10] = (byte) c.balls[2];
        out[11] = 0;
        return out;
    }

    public static Config decode(byte[] raw) {
        Config c = new Config();
        if (raw == null || raw.length < SIZE) return c;
        int m = (raw[0] & 0xFF) | ((raw[1] & 0xFF) << 8)
                | ((raw[2] & 0xFF) << 16) | ((raw[3] & 0xFF) << 24);
        if (m != MAGIC) return c;
        c.blinkMs = (raw[4] & 0xFF) | ((raw[5] & 0xFF) << 8);
        c.volume = raw[6] & 0xFF;
        c.zoomLevels = raw[7] & 0xFF;
        c.balls[0] = raw[8] & 0xFF;
        c.balls[1] = raw[9] & 0xFF;
        c.balls[2] = raw[10] & 0xFF;
        return c.clamp();
    }

    public static Config load(Context ctx) {
        SharedPreferences p = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        Config c = new Config();
        c.blinkMs = p.getInt(K_BLINK, 566);
        c.volume = p.getInt(K_VOL, 16);
        c.zoomLevels = p.getInt(K_ZOOMS, 3);
        c.balls[0] = p.getInt(K_B0, 3);
        c.balls[1] = p.getInt(K_B1, 2);
        c.balls[2] = p.getInt(K_B2, 1);
        return c.clamp();
    }

    public static void save(Context ctx, Config c) {
        c.clamp();
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
                .putInt(K_BLINK, c.blinkMs)
                .putInt(K_VOL, c.volume)
                .putInt(K_ZOOMS, c.zoomLevels)
                .putInt(K_B0, c.balls[0])
                .putInt(K_B1, c.balls[1])
                .putInt(K_B2, c.balls[2])
                .apply();
    }
}
