package com.example.dialsender.pet;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.util.Calendar;
import java.util.Map;
import java.util.TimeZone;
import java.util.TreeMap;

public class PetLedgerTest {

    private static final TimeZone MX = TimeZone.getTimeZone("America/Mexico_City");

    private static long sec(TimeZone tz, int y, int mo, int d, int h, int mi) {
        Calendar c = Calendar.getInstance(tz);
        c.clear();
        c.set(y, mo - 1, d, h, mi, 0);
        return c.getTimeInMillis() / 1000L;
    }

    private static long day(TimeZone tz, int y, int mo, int d) {
        return PetLedger.localDay(sec(tz, y, mo, d, 12, 0), tz);
    }

    @Test
    public void localDayFollowsTheLocalCalendar() {
        long d3 = day(MX, 2026, 12, 3);
        assertEquals(d3, PetLedger.localDay(sec(MX, 2026, 12, 3, 0, 0), MX));
        assertEquals(d3, PetLedger.localDay(sec(MX, 2026, 12, 3, 23, 59), MX));
        assertEquals(d3 + 1, PetLedger.localDay(sec(MX, 2026, 12, 4, 0, 0), MX));
        // 23:30 in Mexico is already the next day in UTC.
        assertEquals(d3 + 1, PetLedger.localDay(sec(MX, 2026, 12, 3, 23, 30), TimeZone.getTimeZone("UTC")));
    }

    @Test
    public void stepsPerDayTakesEachDaysRunningMaximum() {
        String series = sec(MX, 2026, 12, 3, 9, 0) + ":1200,"
                + sec(MX, 2026, 12, 3, 21, 45) + ":8400,"
                + sec(MX, 2026, 12, 3, 23, 45) + ":8600,"
                + sec(MX, 2026, 12, 4, 0, 15) + ":40,"     // the watch's counter restarted at midnight
                + "garbage,:5,12:x,"
                + sec(MX, 2026, 12, 4, 10, 0) + ":3000";
        Map<Long, Integer> m = PetLedger.stepsPerDay(series, MX);
        assertEquals(2, m.size());
        assertEquals(Integer.valueOf(8600), m.get(day(MX, 2026, 12, 3)));
        assertEquals(Integer.valueOf(3000), m.get(day(MX, 2026, 12, 4)));
        assertTrue(PetLedger.stepsPerDay("", MX).isEmpty());
        assertTrue(PetLedger.stepsPerDay(null, MX).isEmpty());
    }

    @Test
    public void mergeKeepsTheMaximumAndThePastGoal() {
        TreeMap<Long, PetLedger.Day> ledger = new TreeMap<>();
        long today = 100;
        Map<Long, Integer> first = new TreeMap<>();
        first.put(98L, 9000);
        first.put(99L, 4000);
        first.put(100L, 1500);
        assertTrue(PetLedger.merge(ledger, first, today, 8000));
        assertEquals(new PetLedger.Day(99, 4000, 8000), ledger.get(99L));

        // A partial re-read never lowers a day; a new goal does not rewrite the past, only today.
        Map<Long, Integer> second = new TreeMap<>();
        second.put(99L, 3000);
        second.put(100L, 2500);
        assertTrue(PetLedger.merge(ledger, second, today, 12000));
        assertEquals(new PetLedger.Day(99, 4000, 8000), ledger.get(99L));
        assertEquals(new PetLedger.Day(100, 2500, 12000), ledger.get(100L));

        // Nothing new: no change, so no write.
        assertFalse(PetLedger.merge(ledger, second, today, 12000));
    }

    @Test
    public void mergeUpdatesTodaysGoalEvenWithoutNewSteps() {
        TreeMap<Long, PetLedger.Day> ledger = new TreeMap<>();
        ledger.put(100L, new PetLedger.Day(100, 500, 10000));
        assertTrue(PetLedger.merge(ledger, new TreeMap<Long, Integer>(), 100, 6000));
        assertEquals(6000, ledger.get(100L).goal);
    }

    @Test
    public void mergeIgnoresDaysInTheFuture() {
        TreeMap<Long, PetLedger.Day> ledger = new TreeMap<>();
        Map<Long, Integer> m = new TreeMap<>();
        m.put(101L, 5000);
        assertFalse(PetLedger.merge(ledger, m, 100, 10000));
        assertNull(ledger.get(101L));
    }

    @Test
    public void aMissingGoalFallsBackToTheDefault() {
        assertEquals(PetLedger.DEFAULT_GOAL, new PetLedger.Day(1, 10, 0).goal);
        assertEquals(PetLedger.DEFAULT_GOAL, new PetLedger.Day(1, 10, -5).goal);
    }
}
