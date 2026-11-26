package com.example.dialsender.ble;

import java.util.Calendar;
import java.util.Locale;

/**
 * What the watch bases its sleep stages on (RAW_SLEEP 0x02FE): for every minute
 * from 20:00 to 11:00, how many seconds the arm moved, or 255 while not worn.
 *
 * The figures here only describe that movement. They are not sleep stages and
 * do not replace the watch's.
 */
public final class NightMovement {

    public static final int MINUTES = 900;
    public static final int NOT_WORN = 255;
    private static final int START_HOUR = 20;

    /** Minutes with any movement, longest run without, times it stirred. */
    public int stillMinutes, movingMinutes, longestStill, stirs, notWorn;

    private NightMovement() {
    }

    /** Day the night belongs to (the morning after), as yyyyMMdd. */
    static String nightOf(Calendar now) {
        Calendar c = (Calendar) now.clone();
        if (c.get(Calendar.HOUR_OF_DAY) >= START_HOUR)
            c.add(Calendar.DAY_OF_MONTH, 1);
        return String.format(Locale.US, "%04d%02d%02d", c.get(Calendar.YEAR),
                c.get(Calendar.MONTH) + 1, c.get(Calendar.DAY_OF_MONTH));
    }

    /** How many of the minutes have already happened. */
    static int recordedMinutes(Calendar now) {
        int m = now.get(Calendar.HOUR_OF_DAY) * 60 + now.get(Calendar.MINUTE) - START_HOUR * 60;
        if (m < 0)
            m += 24 * 60;
        return Math.min(MINUTES, m);
    }

    public static String prefKey(String night) {
        return "health_night_" + night;
    }

    /** Minute index of a moment, for a night that started at {@code start20} (epoch s). */
    public static int indexOf(long epochSec, long start20) {
        return (int) ((epochSec - start20) / 60);
    }

    public static NightMovement describe(byte[] minutes, int from, int to) {
        NightMovement r = new NightMovement();
        int run = 0;
        boolean stirring = false;
        for (int i = Math.max(0, from); i < Math.min(to, minutes.length); i++) {
            int v = minutes[i] & 0xFF;
            if (v == NOT_WORN) {
                r.notWorn++;
                run = 0;
                stirring = false;
            } else if (v == 0) {
                r.stillMinutes++;
                r.longestStill = Math.max(r.longestStill, ++run);
                stirring = false;
            } else {
                r.movingMinutes++;
                run = 0;
                if (!stirring)
                    r.stirs++;
                stirring = true;
            }
        }
        return r;
    }
}
