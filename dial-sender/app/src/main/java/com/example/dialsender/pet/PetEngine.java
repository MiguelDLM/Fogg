package com.example.dialsender.pet;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.SortedMap;
import java.util.TreeMap;

/**
 * The pet's rules: a pure, deterministic fold over finished days.
 *
 * The state is never stored: it is replayed from the hatch day with the ledger every time. Data that
 * arrives late (the phone was away, the 00:10 sync completed a day) therefore corrects the pet instead
 * of being lost, and a rules change applies to the whole history. All arithmetic is integer.
 *
 * Days counted: from the day after hatching up to yesterday. Today is in progress and only previewed.
 * A day with no record is "no data" (the watch was off the wrist, or the phone never got it): it lowers
 * the mood a little but never counts as a missed goal.
 *
 * The user picks a {@link Mode}. Each change is stored with the day it was made and applies from that
 * day on, so switching to an easier mode never rewrites days already lived.
 */
public final class PetEngine {

    public enum Stage { EGG, BABY, CHILD, TEEN, ADULT }

    /** How it grew up: decided at each evolution from TEEN on, from strength and weight. */
    public enum Form { NORMAL, ATHLETIC, BALANCED, CHUBBY }

    public enum EventType { GOAL_MET, GOAL_CLOSE, GOAL_PARTIAL, GOAL_MISSED, NO_DATA, STREAK, EVOLVED, GOT_CHUBBY, BACK_IN_SHAPE }

    /** How a day is judged. {@link #code} is what the pet file stores. */
    public enum Mode {
        /** Only the goal keeps it in shape; any day under it gains weight. */
        STRICT("strict"),
        /** From 80 % of the goal nothing is lost; meeting it pays more. */
        PROGRESSIVE("progressive"),
        /** STRICT, against a goal that follows the user's own recent average (+10 %, up to their goal). */
        ADAPTIVE("adaptive");

        public final String code;

        Mode(String code) {
            this.code = code;
        }

        public static Mode fromCode(String code) {
            for (Mode m : values())
                if (m.code.equals(code))
                    return m;
            return null;
        }
    }

    public static final Mode DEFAULT_MODE = Mode.PROGRESSIVE;

    public static final class Event {
        public final long epochDay;
        public final EventType type;
        /** STREAK: its length; EVOLVED: the new stage's ordinal; else steps of the day (or 0). */
        public final int value;

        Event(long epochDay, EventType type, int value) {
            this.epochDay = epochDay;
            this.type = type;
            this.value = value;
        }

        @Override public String toString() {
            return epochDay + ":" + type + "(" + value + ")";
        }
    }

    public static final class State {
        public Stage stage = Stage.EGG;
        public Form form = Form.NORMAL;
        public int ageDays;
        public int xp;
        /** 0..100. */
        public int strength = START_STRENGTH;
        /** 0..100; 50 is healthy, {@link #CHUBBY_WEIGHT} and up is chubby. */
        public int weight = START_WEIGHT;
        /** 0..100. */
        public int mood = START_MOOD;
        public int streak;
        public int bestStreak;
        public int goalDays, closeDays, partialDays, missedDays, noDataDays;
        public long hatchDay;
        /** Day this stage was reached. */
        public long stageSince;

        /** Set on GOT_CHUBBY, cleared on BACK_IN_SHAPE. */
        boolean chubbyFlag;
        /** Consecutive days without data so far. */
        int noDataRun;

        public boolean isChubby() {
            return weight >= CHUBBY_WEIGHT;
        }
    }

    // ---- Tuning. Changing these re-scores the whole history on the next replay. ----
    static final int START_STRENGTH = 20, START_WEIGHT = 50, START_MOOD = 70;
    static final int CHUBBY_WEIGHT = 70, FIT_WEIGHT = 55;
    static final int MIN_WEIGHT = 40;
    /** xp and age needed to reach BABY..ADULT. */
    static final int[] STAGE_XP = { 0, 0, 700, 2500, 6000 };
    static final int[] STAGE_AGE = { 0, 1, 5, 14, 30 };
    static final int[] STREAK_MILESTONES = { 3, 7, 14, 30, 60, 100, 365 };
    /** Only this many days in a row without data cost mood: a watch left in a drawer is not neglect. */
    static final int NO_DATA_MOOD_DAYS = 2;
    /** ADAPTIVE: days looked back, days with data needed, and the floor of its goal. */
    static final int ADAPT_WINDOW = 14, ADAPT_MIN_DAYS = 3, ADAPT_MIN_GOAL = 2000;

    private PetEngine() { }

    /**
     * The pet on {@code today}: every finished day from {@code hatchDay + 1} to {@code today - 1} applied in
     * order. {@code events}, if not null, receives what happened, oldest first.
     */
    public static State replay(long hatchDay, SortedMap<Long, PetLedger.Day> ledger, long today, List<Event> events) {
        TreeMap<Long, Mode> strict = new TreeMap<>();
        strict.put(hatchDay, Mode.STRICT);
        return replay(hatchDay, ledger, strict, today, events);
    }

    /** As above, with the mode in force each day: {@code modes} maps the day of each change to the mode. */
    public static State replay(long hatchDay, SortedMap<Long, PetLedger.Day> ledger, TreeMap<Long, Mode> modes,
                               long today, List<Event> events) {
        State s = new State();
        s.hatchDay = hatchDay;
        s.stageSince = hatchDay;
        List<Event> sink = events != null ? events : new ArrayList<Event>();
        for (long day = hatchDay + 1; day < today; day++)
            applyDay(s, day, judged(ledger, modes, day), modeOn(modes, day), sink);
        s.ageDays = (int) Math.max(0, today - hatchDay);
        evolve(s, today, sink);
        return s;
    }

    /** The mode in force on {@code day}: the last change made on or before it. */
    public static Mode modeOn(TreeMap<Long, Mode> modes, long day) {
        Map.Entry<Long, Mode> e = modes == null ? null : modes.floorEntry(day);
        return e != null ? e.getValue() : DEFAULT_MODE;
    }

    /**
     * The goal the pet holds the user to on {@code day}: the user's goal, or in ADAPTIVE mode their average
     * over the previous {@link #ADAPT_WINDOW} days with data, plus 10 %, rounded up to 100, between
     * {@link #ADAPT_MIN_GOAL} and the user's goal. With fewer than {@link #ADAPT_MIN_DAYS} such days it is
     * the user's goal. {@code userGoal} is used when the ledger has no entry for the day yet (today).
     */
    public static int goalOn(SortedMap<Long, PetLedger.Day> ledger, TreeMap<Long, Mode> modes, long day, int userGoal) {
        PetLedger.Day d = ledger.get(day);
        int goal = d != null ? d.goal : new PetLedger.Day(day, 0, userGoal).goal;
        if (modeOn(modes, day) != Mode.ADAPTIVE)
            return goal;
        long sum = 0;
        int n = 0;
        for (PetLedger.Day past : ledger.subMap(day - ADAPT_WINDOW, day).values()) {
            sum += past.steps;
            n++;
        }
        if (n < ADAPT_MIN_DAYS)
            return goal;
        long target = (sum * 110 / 100 / n + 99) / 100 * 100;
        return (int) Math.max(Math.min(goal, ADAPT_MIN_GOAL), Math.min(goal, target));
    }

    /** The day as the engine judges it: its steps against {@link #goalOn}. */
    private static PetLedger.Day judged(SortedMap<Long, PetLedger.Day> ledger, TreeMap<Long, Mode> modes, long day) {
        PetLedger.Day d = ledger.get(day);
        if (d == null)
            return null;
        int goal = goalOn(ledger, modes, day, d.goal);
        return goal == d.goal ? d : new PetLedger.Day(day, d.steps, goal);
    }

    static void applyDay(State s, long day, PetLedger.Day d, Mode mode, List<Event> out) {
        if (d == null) {
            s.noDataDays++;
            if (++s.noDataRun <= NO_DATA_MOOD_DAYS)
                s.mood = clamp(s.mood - 5);
            out.add(new Event(day, EventType.NO_DATA, 0));
        } else {
            s.noDataRun = 0;
            scoreDay(s, day, d, mode == Mode.PROGRESSIVE, out);
        }
        if (!s.chubbyFlag && s.isChubby()) {
            s.chubbyFlag = true;
            out.add(new Event(day, EventType.GOT_CHUBBY, s.weight));
        } else if (s.chubbyFlag && s.weight <= FIT_WEIGHT) {
            // Hysteresis: one step under CHUBBY_WEIGHT is not "back in shape" yet.
            s.chubbyFlag = false;
            out.add(new Event(day, EventType.BACK_IN_SHAPE, s.weight));
        }
        // The evening of `day` is over: the pet is one day older from the next morning on.
        s.ageDays = (int) (day + 1 - s.hatchDay);
        evolve(s, day + 1, out);
    }

    /**
     * A day with data: met, partial (at least half) or missed. PROGRESSIVE adds "close" (80 % and up: no
     * loss, the streak holds without growing), pays 3 instead of 2 weight for a met day and 2 instead of 3
     * for a missed one.
     */
    private static void scoreDay(State s, long day, PetLedger.Day d, boolean progressive, List<Event> out) {
        if (d.steps >= d.goal) {
            int extra = (int) Math.min(50L, (d.steps - d.goal) * 100L / d.goal);
            s.xp += 100 + extra;
            s.strength = clamp(s.strength + (d.steps * 2L >= d.goal * 3L ? 4 : 3));
            s.weight = Math.max(MIN_WEIGHT, s.weight - (progressive ? 3 : 2));
            s.mood = clamp(s.mood + 10);
            s.streak++;
            s.bestStreak = Math.max(s.bestStreak, s.streak);
            s.goalDays++;
            out.add(new Event(day, EventType.GOAL_MET, d.steps));
            for (int m : STREAK_MILESTONES)
                if (s.streak == m)
                    out.add(new Event(day, EventType.STREAK, m));
        } else if (progressive && d.steps * 5L >= d.goal * 4L) {
            s.xp += (int) (d.steps * 80L / d.goal);
            s.closeDays++;
            out.add(new Event(day, EventType.GOAL_CLOSE, d.steps));
        } else if (d.steps * 2L >= d.goal) {
            s.xp += (int) (d.steps * 60L / d.goal);
            s.weight = clamp(s.weight + 1);
            s.mood = clamp(s.mood - 5);
            s.streak = 0;
            s.partialDays++;
            out.add(new Event(day, EventType.GOAL_PARTIAL, d.steps));
        } else {
            s.xp += (int) (d.steps * 30L / d.goal);
            s.weight = clamp(s.weight + (progressive ? 2 : 3));
            s.strength = clamp(s.strength - 1);
            s.mood = clamp(s.mood - 10);
            s.streak = 0;
            s.missedDays++;
            out.add(new Event(day, EventType.GOAL_MISSED, d.steps));
        }
    }

    /** Moves up as many stages as xp and age allow on {@code day}. */
    private static void evolve(State s, long day, List<Event> out) {
        while (s.stage != Stage.ADULT) {
            int next = s.stage.ordinal() + 1;
            if (s.xp < STAGE_XP[next] || s.ageDays < STAGE_AGE[next])
                return;
            s.stage = Stage.values()[next];
            s.stageSince = day;
            if (s.stage.ordinal() >= Stage.TEEN.ordinal())
                s.form = formFor(s);
            out.add(new Event(day, EventType.EVOLVED, next));
        }
    }

    static Form formFor(State s) {
        if (s.weight >= CHUBBY_WEIGHT)
            return Form.CHUBBY;
        if (s.strength >= 60 && s.weight <= 50)
            return Form.ATHLETIC;
        return Form.BALANCED;
    }

    /** Today's progress toward the goal, 0..999 percent, for display only (today is not scored yet). */
    public static int todayPercent(PetLedger.Day today) {
        if (today == null)
            return 0;
        return (int) Math.min(999L, today.steps * 100L / today.goal);
    }

    private static int clamp(int v) {
        return Math.max(0, Math.min(100, v));
    }
}
