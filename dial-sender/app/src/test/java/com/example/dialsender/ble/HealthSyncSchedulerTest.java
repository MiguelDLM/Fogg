package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.util.Calendar;
import java.util.TimeZone;

public class HealthSyncSchedulerTest {

    private static final TimeZone MADRID = TimeZone.getTimeZone("Europe/Madrid");

    private static long at(TimeZone tz, int y, int mo, int d, int h, int mi) {
        Calendar c = Calendar.getInstance(tz);
        c.clear();
        c.set(y, mo - 1, d, h, mi, 0);
        return c.getTimeInMillis();
    }

    private static long next(long now) {
        return HealthSyncScheduler.nextCheckpoint(now, MADRID, HealthSyncScheduler.CHECKPOINTS_MIN);
    }

    @Test
    public void picksTheNextCheckpointOfTheDay() {
        assertEquals(at(MADRID, 2026, 12, 3, 13, 0), next(at(MADRID, 2026, 12, 3, 9, 30)));
        assertEquals(at(MADRID, 2026, 12, 3, 18, 0), next(at(MADRID, 2026, 12, 3, 13, 0)));
        assertEquals(at(MADRID, 2026, 12, 3, 21, 0), next(at(MADRID, 2026, 12, 3, 20, 59)));
    }

    @Test
    public void afterTheLastOneItIsTheDayCloseAfterMidnight() {
        assertEquals(at(MADRID, 2026, 12, 4, 0, 10), next(at(MADRID, 2026, 12, 3, 21, 0)));
        assertEquals(at(MADRID, 2026, 12, 4, 0, 10), next(at(MADRID, 2026, 12, 4, 0, 5)));
        assertEquals(at(MADRID, 2027, 1, 1, 0, 10), next(at(MADRID, 2026, 12, 31, 23, 0)));
    }

    @Test
    public void followsLocalTimeAcrossDaylightSaving() {
        // Spain goes to summer time on 2027-03-28 at 02:00: the day is 23 h long.
        assertEquals(at(MADRID, 2027, 3, 28, 13, 0), next(at(MADRID, 2027, 3, 28, 0, 30)));
        // Back to winter time on 2026-10-25: the day is 25 h long.
        assertEquals(at(MADRID, 2026, 10, 25, 13, 0), next(at(MADRID, 2026, 10, 25, 0, 30)));
    }

    @Test
    public void reconnectResyncIsThrottled() {
        long t = 1_000_000_000L;
        assertTrue(HealthSyncScheduler.shouldSyncOnConnect(t, 0));
        assertFalse(HealthSyncScheduler.shouldSyncOnConnect(t + 30_000, t));
        assertTrue(HealthSyncScheduler.shouldSyncOnConnect(t + HealthSyncScheduler.MIN_RECONNECT_RESYNC_MS, t));
        // Clock set backwards: do not wait for it to catch up.
        assertTrue(HealthSyncScheduler.shouldSyncOnConnect(t - 1, t));
    }
}
