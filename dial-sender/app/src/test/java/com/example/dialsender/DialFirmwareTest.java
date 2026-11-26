package com.example.dialsender;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import org.junit.Test;

/** Dial elements as the firmware reads them; see jlufw-emu/tests/facts.rs, dial_*. */
public class DialFirmwareTest {

    @Test
    public void tensOfTheHourAre0x27() {
        assertEquals(0x27, DialCompiler.TYPE_HOUR_HI);
        assertEquals(0x28, DialCompiler.TYPE_HOUR_LO);
    }

    @Test
    public void everyTypeSurvivesTheTripThroughItsName() {
        int[] types = {
                DialCompiler.TYPE_HOUR_HI, DialCompiler.TYPE_HOUR_LO, DialCompiler.TYPE_MIN_HI,
                DialCompiler.TYPE_MIN_LO, DialCompiler.TYPE_FC_ICONS, DialCompiler.TYPE_FC_TEMPS,
                DialCompiler.TYPE_FC_DAYS, DialCompiler.TYPE_PROGRESS1, DialCompiler.TYPE_PROGRESS2,
                DialCompiler.TYPE_PROGRESS3, DialCompiler.TYPE_HEART_GAUGE, DialCompiler.TYPE_STEPS_GOAL,
                DialCompiler.TYPE_DISTANCE_GOAL, DialCompiler.TYPE_CALORIE_GOAL,
                DialCompiler.TYPE_LABEL, DialCompiler.TYPE_BATTERY_PCT,
        };
        for (int t : types)
            assertEquals(t, DialCompiler.getTypeFromString(DialCompiler.blockTypeToString(t)));
    }

    @Test
    public void framesTheFirmwareDraws() {
        assertEquals(12, DialCompiler.getDefaultFrameCount(DialCompiler.TYPE_TEMP));
        assertEquals(11, DialCompiler.getDefaultFrameCount(DialCompiler.TYPE_STEPS_GOAL));
        assertEquals(12, DialCompiler.getDefaultFrameCount(DialCompiler.TYPE_DISTANCE_GOAL));
        assertEquals(11, DialCompiler.getDefaultFrameCount(DialCompiler.TYPE_BATTERY_PCT));
        assertEquals(2, DialCompiler.getDefaultFrameCount(DialCompiler.TYPE_LABEL));
    }

    @Test
    public void animationPeriodIsInUnitsOf20Ms() {
        assertEquals(5, DialCompiler.animIntervalByte(100));
        assertEquals(1, DialCompiler.animIntervalByte(0));
        assertEquals(255, DialCompiler.animIntervalByte(60000));
        assertEquals(100, DialCompiler.animIntervalMs(5));
    }

    @Test
    public void weatherStripsCoverEveryCode() {
        int[] order = DialCompiler.weatherFrameOrder(12);
        assertEquals(21, order.length); // codes 0 to 20, under the limit of 24 frames
        assertEquals(4, order[14]);     // heavy rain shows rain
        assertNull(DialCompiler.weatherFrameOrder(21));
    }
}
