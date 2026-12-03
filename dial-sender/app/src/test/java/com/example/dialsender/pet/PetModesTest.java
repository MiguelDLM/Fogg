package com.example.dialsender.pet;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import com.example.dialsender.pet.PetEngine.Event;
import com.example.dialsender.pet.PetEngine.EventType;
import com.example.dialsender.pet.PetEngine.Mode;
import com.example.dialsender.pet.PetEngine.State;

import org.junit.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.TreeMap;

public class PetModesTest {

    private static final long HATCH = 1000;

    private static TreeMap<Long, PetLedger.Day> ledger(int goal, int... steps) {
        TreeMap<Long, PetLedger.Day> m = new TreeMap<>();
        for (int i = 0; i < steps.length; i++) {
            long d = HATCH + 1 + i;
            if (steps[i] >= 0)
                m.put(d, new PetLedger.Day(d, steps[i], goal));
        }
        return m;
    }

    private static TreeMap<Long, Mode> only(Mode m) {
        TreeMap<Long, Mode> t = new TreeMap<>();
        t.put(HATCH, m);
        return t;
    }

    private static State run(Mode m, TreeMap<Long, PetLedger.Day> l, List<Event> ev) {
        return PetEngine.replay(HATCH, l, only(m), HATCH + 1 + l.size(), ev);
    }

    @Test
    public void progressiveForgivesCloseDays() {
        // 85 % of the goal, five days running.
        TreeMap<Long, PetLedger.Day> l = ledger(10000, 8500, 8500, 8500, 8500, 8500);
        State strict = run(Mode.STRICT, l, null);
        State prog = run(Mode.PROGRESSIVE, l, null);
        assertEquals(PetEngine.START_WEIGHT + 5, strict.weight);
        assertEquals(PetEngine.START_WEIGHT, prog.weight);
        assertEquals(PetEngine.START_MOOD, prog.mood);
        assertEquals(5, prog.closeDays);
        assertEquals(5 * 68, prog.xp);
    }

    @Test
    public void progressiveKeepsTheStreakOnCloseDaysWithoutGrowingIt() {
        List<Event> ev = new ArrayList<>();
        State s = run(Mode.PROGRESSIVE, ledger(10000, 10000, 10000, 9000, 10000), ev);
        assertEquals(3, s.streak);
        assertTrue(ev.toString().contains("GOAL_CLOSE"));
    }

    @Test
    public void progressivePaysMoreForMetAndLessForMissedDays() {
        assertEquals(PetEngine.START_WEIGHT - 3, run(Mode.PROGRESSIVE, ledger(10000, 10000), null).weight);
        assertEquals(PetEngine.START_WEIGHT + 2, run(Mode.PROGRESSIVE, ledger(10000, 1000), null).weight);
        assertEquals(PetEngine.START_WEIGHT + 1, run(Mode.PROGRESSIVE, ledger(10000, 6000), null).weight);
    }

    @Test
    public void adaptiveGoalFollowsTheRecentAverage() {
        TreeMap<Long, PetLedger.Day> l = ledger(10000, 6000, 6000, 6000);
        TreeMap<Long, Mode> m = only(Mode.ADAPTIVE);
        // Fewer than 3 days with data before: the user's own goal.
        assertEquals(10000, PetEngine.goalOn(l, m, HATCH + 3, 10000));
        // 6000 average + 10 % = 6600.
        assertEquals(6600, PetEngine.goalOn(l, m, HATCH + 4, 10000));
        // Rounded up to 100.
        l.put(HATCH + 4, new PetLedger.Day(HATCH + 4, 6050, 10000));
        assertEquals(6700, PetEngine.goalOn(l, m, HATCH + 5, 10000));
    }

    @Test
    public void adaptiveGoalNeverExceedsTheUsersGoalNorGoesUnderTheFloor() {
        TreeMap<Long, Mode> m = only(Mode.ADAPTIVE);
        assertEquals(8000, PetEngine.goalOn(ledger(8000, 20000, 20000, 20000), m, HATCH + 4, 8000));
        assertEquals(PetEngine.ADAPT_MIN_GOAL, PetEngine.goalOn(ledger(10000, 100, 100, 100), m, HATCH + 4, 10000));
        // A user goal under the floor is respected.
        assertEquals(1500, PetEngine.goalOn(ledger(1500, 100, 100, 100), m, HATCH + 4, 1500));
    }

    @Test
    public void adaptiveOnlyLooksAtTheWindow() {
        int[] steps = new int[20];
        for (int i = 0; i < 20; i++)
            steps[i] = i < 6 ? 20000 : 5000;    // a good start, then 14 days at 5000
        TreeMap<Long, PetLedger.Day> l = ledger(10000, steps);
        assertEquals(5500, PetEngine.goalOn(l, only(Mode.ADAPTIVE), HATCH + 21, 10000));
    }

    @Test
    public void adaptiveTurnsAStrugglingUserIntoAWinner() {
        // Steady 6000 against a 10000 goal: STRICT always misses; ADAPTIVE asks 6600 and climbs with them.
        int[] steps = new int[30];
        for (int i = 0; i < 30; i++)
            steps[i] = 6000 + i * 100;
        TreeMap<Long, PetLedger.Day> l = ledger(10000, steps);
        State strict = run(Mode.STRICT, l, null);
        State adaptive = run(Mode.ADAPTIVE, l, null);
        assertEquals(0, strict.goalDays);
        assertEquals(0, adaptive.missedDays);
        assertEquals(30, adaptive.goalDays + adaptive.partialDays);
        assertTrue(adaptive.goalDays >= 10);
        assertTrue(adaptive.weight < strict.weight);
    }

    @Test
    public void changingTheModeNeverRewritesThePast() {
        TreeMap<Long, PetLedger.Day> l = ledger(10000, 8500, 8500, 8500, 8500);
        TreeMap<Long, Mode> history = only(Mode.STRICT);
        history.put(HATCH + 3, Mode.PROGRESSIVE);      // switched on the morning of day 3
        List<Event> ev = new ArrayList<>();
        State s = PetEngine.replay(HATCH, l, history, HATCH + 5, ev);
        assertEquals(2, s.partialDays);   // days 1-2 stay judged STRICT
        assertEquals(2, s.closeDays);     // days 3-4 PROGRESSIVE
        assertEquals(PetEngine.START_WEIGHT + 2, s.weight);
    }

    @Test
    public void modeLookup() {
        TreeMap<Long, Mode> h = new TreeMap<>();
        assertEquals(PetEngine.DEFAULT_MODE, PetEngine.modeOn(h, 5));
        h.put(10L, Mode.ADAPTIVE);
        assertEquals(PetEngine.DEFAULT_MODE, PetEngine.modeOn(h, 9));
        assertEquals(Mode.ADAPTIVE, PetEngine.modeOn(h, 10));
        assertEquals(Mode.ADAPTIVE, PetEngine.modeOn(h, 400));
        for (Mode m : Mode.values())
            assertEquals(m, Mode.fromCode(m.code));
        assertEquals(null, Mode.fromCode("easy"));
    }

    @Test
    public void setModeRecordsOnlyRealChanges() {
        PetStore.Pet p = new PetStore.Pet("draco", "Bo", HATCH);
        p.setMode(HATCH, Mode.PROGRESSIVE);
        p.setMode(HATCH + 2, Mode.PROGRESSIVE);        // no change: no entry
        p.setMode(HATCH + 5, Mode.STRICT);
        p.setMode(HATCH + 5, Mode.ADAPTIVE);           // changed twice the same day: the last one counts
        assertEquals(2, p.modes.size());
        assertEquals(Mode.ADAPTIVE, p.modeOn(HATCH + 5));
        assertEquals(Mode.PROGRESSIVE, p.modeOn(HATCH + 4));
        PetStore.Pet back = PetStore.decode(PetStore.encode(p));
        assertEquals(p.modes, back.modes);
    }

    @Test
    public void unknownModeLinesAreSkipped() {
        PetStore.Pet p = PetStore.decode("fogg-pet 1\nspecies d\nhatch 1\nmode 1 turbo\nmode x strict\nmode 3 strict\n");
        assertEquals(1, p.modes.size());
        assertEquals(Mode.STRICT, p.modeOn(3));
    }

    @Test
    public void accessWalksTheListPages() {
        List<Integer> seen = new ArrayList<>();
        seen.add(1);
        seen.add(0xF02);
        assertEquals(PetAccess.Step.NEXT_PAGE, PetAccess.step(seen, 8, 2, PetAccess.APP_ID));
        seen.add(PetAccess.APP_ID);
        assertEquals(PetAccess.Step.FOUND, PetAccess.step(seen, 8, 1, PetAccess.APP_ID));
        seen.remove(Integer.valueOf(PetAccess.APP_ID));
        assertEquals(PetAccess.Step.ABSENT, PetAccess.step(seen, 2, 2, PetAccess.APP_ID));
        // A page with no entries ends the walk even if the total says more (never loop).
        assertEquals(PetAccess.Step.ABSENT, PetAccess.step(seen, 8, 0, PetAccess.APP_ID));
        assertEquals(PetAccess.Step.ABSENT, PetAccess.step(new ArrayList<Integer>(), 0, 0, PetAccess.APP_ID));
    }
}
