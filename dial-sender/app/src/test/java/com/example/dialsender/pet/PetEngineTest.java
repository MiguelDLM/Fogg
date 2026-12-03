package com.example.dialsender.pet;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import com.example.dialsender.pet.PetEngine.Event;
import com.example.dialsender.pet.PetEngine.EventType;
import com.example.dialsender.pet.PetEngine.Form;
import com.example.dialsender.pet.PetEngine.Stage;
import com.example.dialsender.pet.PetEngine.State;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.TreeMap;

public class PetEngineTest {

    private static final long HATCH = 1000;

    /** Days HATCH+1 .. HATCH+n, each with the given steps (negative: no record) and goal 10000. */
    private static TreeMap<Long, PetLedger.Day> ledger(int... steps) {
        TreeMap<Long, PetLedger.Day> m = new TreeMap<>();
        for (int i = 0; i < steps.length; i++) {
            long d = HATCH + 1 + i;
            if (steps[i] >= 0)
                m.put(d, new PetLedger.Day(d, steps[i], 10000));
        }
        return m;
    }

    private static int[] repeat(int steps, int n) {
        int[] a = new int[n];
        java.util.Arrays.fill(a, steps);
        return a;
    }

    private static List<EventType> types(List<Event> ev) {
        List<EventType> t = new ArrayList<>();
        for (Event e : ev)
            t.add(e.type);
        return t;
    }

    @Test
    public void anEggOnTheDayItHatches() {
        State s = PetEngine.replay(HATCH, ledger(), HATCH, null);
        assertEquals(Stage.EGG, s.stage);
        assertEquals(0, s.ageDays);
        assertEquals(PetEngine.START_WEIGHT, s.weight);
    }

    @Test
    public void theHatchDayAndTodayAreNotScored() {
        TreeMap<Long, PetLedger.Day> m = ledger(20000);
        m.put(HATCH, new PetLedger.Day(HATCH, 30000, 10000));        // hatched in the evening: not fair to count
        State s = PetEngine.replay(HATCH, m, HATCH + 1, null);           // HATCH+1 is today: in progress
        assertEquals(0, s.goalDays);
        assertEquals(0, s.xp);
        assertEquals(Stage.BABY, s.stage);                               // one day old
    }

    @Test
    public void meetingTheGoalMakesItStrongerAndLeaner() {
        List<Event> ev = new ArrayList<>();
        State s = PetEngine.replay(HATCH, ledger(12000, 10000, 15000), HATCH + 4, ev);
        assertEquals(3, s.goalDays);
        assertEquals(3, s.streak);
        assertEquals(120 + 100 + 150, s.xp);
        assertEquals(PetEngine.START_STRENGTH + 3 + 3 + 4, s.strength);  // 1.5x the goal adds one more
        assertEquals(PetEngine.START_WEIGHT - 6, s.weight);
        assertTrue(types(ev).contains(EventType.STREAK));
        assertEquals(3, ev.get(types(ev).indexOf(EventType.STREAK)).value);
    }

    @Test
    public void missingTheGoalMakesItGainWeightAndBreaksTheStreak() {
        List<Event> ev = new ArrayList<>();
        State s = PetEngine.replay(HATCH, ledger(10000, 6000, 2000), HATCH + 4, ev);
        assertEquals(0, s.streak);
        assertEquals(1, s.bestStreak);
        assertEquals(1, s.partialDays);
        assertEquals(1, s.missedDays);
        assertEquals(PetEngine.START_WEIGHT - 2 + 1 + 3, s.weight);
        assertEquals(100 + 36 + 6, s.xp);
        List<EventType> t = types(ev);
        t.remove(EventType.EVOLVED);                     // hatched into a baby on the first morning
        assertEquals(java.util.Arrays.asList(EventType.GOAL_MET, EventType.GOAL_PARTIAL, EventType.GOAL_MISSED), t);
    }

    @Test
    public void aDayWithoutDataIsNotAMissedGoal() {
        State s = PetEngine.replay(HATCH, ledger(10000, -1, -1, 10000), HATCH + 5, null);
        assertEquals(2, s.noDataDays);
        assertEquals(0, s.missedDays);
        assertEquals(PetEngine.START_WEIGHT - 4, s.weight);
        // The streak survives the gap (the watch may simply have been charging).
        assertEquals(2, s.streak);
    }

    @Test
    public void aLongAbsenceOnlyCostsTheFirstDaysOfMood() {
        // Seen on real data: a month without the watch must not drain the mood to 0.
        State s = PetEngine.replay(HATCH, ledger(repeat(-1, 30)), HATCH + 31, null);
        assertEquals(PetEngine.START_MOOD - 5 * PetEngine.NO_DATA_MOOD_DAYS, s.mood);
        assertEquals(PetEngine.START_WEIGHT, s.weight);
        // A day with data in between starts a new run.
        s = PetEngine.replay(HATCH, ledger(-1, -1, -1, 10000, -1, -1, -1), HATCH + 8, null);
        assertEquals(PetEngine.START_MOOD - 5 * 2 + 10 - 5 * 2, s.mood);
    }

    @Test
    public void lazyWeeksMakeItChubbyAndWalkingBringsItBack() {
        List<Event> ev = new ArrayList<>();
        State s = PetEngine.replay(HATCH, ledger(repeat(1000, 7)), HATCH + 8, ev);
        assertTrue(s.isChubby());
        assertEquals(1, java.util.Collections.frequency(types(ev), EventType.GOT_CHUBBY));

        int[] days = new int[7 + 10];
        System.arraycopy(repeat(1000, 7), 0, days, 0, 7);
        System.arraycopy(repeat(10000, 10), 0, days, 7, 10);
        ev.clear();
        s = PetEngine.replay(HATCH, ledger(days), HATCH + 1 + days.length, ev);
        assertFalse(s.isChubby());
        assertTrue(s.weight <= PetEngine.FIT_WEIGHT);
        assertEquals(1, java.util.Collections.frequency(types(ev), EventType.BACK_IN_SHAPE));
    }

    @Test
    public void evolutionNeedsBothExperienceAndAge() {
        // Huge days: xp is there long before the age.
        State s = PetEngine.replay(HATCH, ledger(repeat(20000, 4)), HATCH + 5, null);
        assertEquals(Stage.BABY, s.stage);
        s = PetEngine.replay(HATCH, ledger(repeat(20000, 5)), HATCH + 6, null);
        assertEquals(Stage.CHILD, s.stage);
        assertEquals(Form.NORMAL, s.form);
        // Old but idle: age is there, xp is not.
        s = PetEngine.replay(HATCH, ledger(repeat(0, 40)), HATCH + 41, null);
        assertEquals(Stage.BABY, s.stage);
    }

    @Test
    public void theAdultFormReflectsHowItWasRaised() {
        State fit = PetEngine.replay(HATCH, ledger(repeat(16000, 40)), HATCH + 41, null);
        assertEquals(Stage.ADULT, fit.stage);
        assertEquals(Form.ATHLETIC, fit.form);

        // 80 days: 20 rounds of 159 xp reach the 2500 TEEN needs; the weight is long at its cap.
        int[] lazy = new int[80];
        for (int i = 0; i < lazy.length; i++)
            lazy[i] = i % 4 == 0 ? 20000 : 1000;    // one big day in four: xp grows, so does the weight
        State chubby = PetEngine.replay(HATCH, ledger(lazy), HATCH + 81, null);
        assertTrue(chubby.stage.ordinal() >= Stage.TEEN.ordinal());
        assertEquals(Form.CHUBBY, chubby.form);
    }

    @Test
    public void evolutionsAreReportedOnceInOrder() {
        List<Event> ev = new ArrayList<>();
        PetEngine.replay(HATCH, ledger(repeat(16000, 40)), HATCH + 41, ev);
        List<Integer> stages = new ArrayList<>();
        for (Event e : ev)
            if (e.type == EventType.EVOLVED)
                stages.add(e.value);
        assertEquals(java.util.Arrays.asList(1, 2, 3, 4), stages);
    }

    @Test
    public void lateDataCorrectsThePast() {
        // The phone was away for two days: they count as no data...
        State before = PetEngine.replay(HATCH, ledger(10000, -1, -1), HATCH + 4, null);
        // ...until the sync brings them in.
        State after = PetEngine.replay(HATCH, ledger(10000, 11000, 12000), HATCH + 4, null);
        assertEquals(2, before.noDataDays);
        assertEquals(0, after.noDataDays);
        assertEquals(3, after.streak);
        assertTrue(after.xp > before.xp);
    }

    @Test
    public void replayIsDeterministic() {
        TreeMap<Long, PetLedger.Day> m = ledger(3000, 12000, -1, 8000, 25000, 0, 10000);
        List<Event> a = new ArrayList<>(), b = new ArrayList<>();
        State s1 = PetEngine.replay(HATCH, m, HATCH + 8, a);
        State s2 = PetEngine.replay(HATCH, m, HATCH + 8, b);
        assertEquals(a.toString(), b.toString());
        assertEquals(s1.xp, s2.xp);
        assertEquals(s1.weight, s2.weight);
        assertEquals(s1.mood, s2.mood);
    }

    @Test
    public void statsStayInRange() {
        State s = PetEngine.replay(HATCH, ledger(repeat(0, 200)), HATCH + 201, null);
        assertEquals(100, s.weight);
        assertEquals(0, s.mood);
        assertEquals(0, s.strength);
        s = PetEngine.replay(HATCH, ledger(repeat(Integer.MAX_VALUE, 200)), HATCH + 201, null);
        assertEquals(PetEngine.MIN_WEIGHT, s.weight);
        assertEquals(100, s.mood);
        assertEquals(100, s.strength);
        assertTrue(s.xp > 0);
    }

    @Test
    public void todayPercentIsForDisplay() {
        assertEquals(0, PetEngine.todayPercent(null));
        assertEquals(45, PetEngine.todayPercent(new PetLedger.Day(1, 4500, 10000)));
        assertEquals(999, PetEngine.todayPercent(new PetLedger.Day(1, Integer.MAX_VALUE, 1)));
    }
}
