package com.example.dialsender.pet;

import java.util.Map;
import java.util.TimeZone;
import java.util.TreeMap;

/**
 * The pet's own record of each day: steps reached and the goal that applied that day.
 *
 * It outlives the app's health series, which is capped in SharedPreferences, and it fixes the goal per
 * day so that changing the goal later does not rewrite the past.
 */
public final class PetLedger {

    public static final int DEFAULT_GOAL = 10000;

    /** One local day. {@code goal} is always > 0. */
    public static final class Day {
        public final long epochDay;
        public final int steps;
        public final int goal;

        public Day(long epochDay, int steps, int goal) {
            this.epochDay = epochDay;
            this.steps = steps;
            this.goal = goal > 0 ? goal : DEFAULT_GOAL;
        }

        @Override public boolean equals(Object o) {
            if (!(o instanceof Day)) return false;
            Day d = (Day) o;
            return d.epochDay == epochDay && d.steps == steps && d.goal == goal;
        }

        @Override public int hashCode() {
            return Long.hashCode(epochDay) * 31 + steps * 7 + goal;
        }

        @Override public String toString() {
            return "Day(" + epochDay + ", " + steps + "/" + goal + ")";
        }
    }

    private PetLedger() { }

    /** Days since 1970-01-01 of the local date at {@code epochSec} in {@code tz}. */
    public static long localDay(long epochSec, TimeZone tz) {
        long ms = epochSec * 1000L;
        return Math.floorDiv(ms + tz.getOffset(ms), 86_400_000L);
    }

    /**
     * Steps per local day from the app's {@code health_steps} series ({@code "epochSec:steps,..."}).
     *
     * The watch's activity records carry the day's running total, so a day's steps are the largest value
     * recorded in it. Malformed records are skipped.
     */
    public static TreeMap<Long, Integer> stepsPerDay(String series, TimeZone tz) {
        TreeMap<Long, Integer> out = new TreeMap<>();
        if (series == null || series.isEmpty())
            return out;
        for (String rec : series.split(",")) {
            int colon = rec.indexOf(':');
            if (colon <= 0)
                continue;
            long t;
            int steps;
            try {
                t = Long.parseLong(rec.substring(0, colon).trim());
                steps = Integer.parseInt(rec.substring(colon + 1).trim());
            } catch (NumberFormatException e) {
                continue;
            }
            if (steps < 0)
                continue;
            long day = localDay(t, tz);
            Integer prev = out.get(day);
            if (prev == null || steps > prev)
                out.put(day, steps);
        }
        return out;
    }

    /**
     * Folds new per-day steps into the ledger. Returns whether anything changed.
     * <ul>
     *   <li>Steps only grow (the day's maximum), so a partial re-read never lowers a day.</li>
     *   <li>A day gets the goal in force when it is first seen. Today's goal follows the current goal
     *       until the day is over.</li>
     *   <li>Days after {@code today} (a phone clock that is behind) are ignored.</li>
     * </ul>
     */
    public static boolean merge(TreeMap<Long, Day> ledger, Map<Long, Integer> stepsPerDay, long today, int currentGoal) {
        boolean changed = false;
        for (Map.Entry<Long, Integer> e : stepsPerDay.entrySet()) {
            long day = e.getKey();
            if (day > today)
                continue;
            Day old = ledger.get(day);
            int steps = old == null ? e.getValue() : Math.max(old.steps, e.getValue());
            int goal = (old == null || day == today) ? currentGoal : old.goal;
            Day next = new Day(day, steps, goal);
            if (!next.equals(old)) {
                ledger.put(day, next);
                changed = true;
            }
        }
        Day todayEntry = ledger.get(today);
        if (todayEntry != null && todayEntry.goal != new Day(today, 0, currentGoal).goal) {
            ledger.put(today, new Day(today, todayEntry.steps, currentGoal));
            changed = true;
        }
        return changed;
    }
}
