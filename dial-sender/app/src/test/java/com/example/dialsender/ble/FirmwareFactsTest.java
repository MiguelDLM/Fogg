package com.example.dialsender.ble;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.util.Calendar;
import java.util.GregorianCalendar;

/**
 * Behaviour of the Kronos Thunder V006 firmware the app depends on. Established
 * by running the firmware itself; see firmware/customizer/crates/jlufw-emu/tests/facts.rs.
 */
public class FirmwareFactsTest {

    @Test
    public void hourSystemZeroIs24h() {
        assertEquals(0, BleManager.hourSystemByte(true));
        assertEquals(1, BleManager.hourSystemByte(false));
    }

    @Test
    public void oldWorkoutKeyOnlyAfterAnEmptyWorkout2() {
        assertTrue(BleManager.shouldSkipHealthKey(BleManager.HEALTH_KEY_WORKOUT, false));
        assertFalse(BleManager.shouldSkipHealthKey(BleManager.HEALTH_KEY_WORKOUT, true));
        assertFalse(BleManager.shouldSkipHealthKey(BleManager.HEALTH_KEY_WORKOUT2, false));
        assertFalse(BleManager.shouldSkipHealthKey(BleManager.HEALTH_KEY_SLEEP, false));
    }

    @Test
    public void aWatchThatOnlyListsTheOldKeyIsStillAsked() {
        int[] keys = { BleManager.HEALTH_KEY_ACTIVITY, BleManager.HEALTH_KEY_WORKOUT };
        boolean workout2Empty = !BleManager.containsKey(keys, BleManager.HEALTH_KEY_WORKOUT2);
        assertFalse(BleManager.shouldSkipHealthKey(BleManager.HEALTH_KEY_WORKOUT, workout2Empty));
    }

    @Test
    public void notificationFilterIsWrittenBigEndianAndReadLittle() {
        assertArrayEquals(new byte[] { 0, 0, 0, 0x40 }, WatchNotificationFilter.encode(0x40));
        assertEquals(0x003FFFFD, WatchNotificationFilter.decode(new byte[] { (byte) 0xFD, (byte) 0xFF, 0x3F, 0 }));
        assertTrue(WatchNotificationFilter.blocksSomething(0x003FFFFD));
        assertFalse(WatchNotificationFilter.blocksSomething(WatchNotificationFilter.ALL_ON));
        assertEquals(6, WatchNotificationFilter.bitFor("com.whatsapp"));
        assertEquals(17, WatchNotificationFilter.bitFor("org.telegram.messenger.web"));
        assertEquals(29, WatchNotificationFilter.bitFor("com.discord"));
        assertEquals(-1, WatchNotificationFilter.bitFor("com.google.android.dialer"));
    }

    @Test
    public void languagesOfferedByTheWatch() {
        byte[] body = { 5, 0, 0, 0, 0, 3, 1, 4, 5 };
        assertArrayEquals(new int[] { 1, 4, 5 }, WatchLanguage.parseOffered(body));
        assertArrayEquals(new int[0], WatchLanguage.parseOffered(new byte[] { 5 }));
        assertEquals(5, WatchLanguage.codeFor("es"));
        assertEquals(0x31, WatchLanguage.codeFor("in"));
        assertEquals(-1, WatchLanguage.codeFor("fi"));
    }

    @Test
    public void workoutDataIs28BytesLittleEndian() {
        byte[] d = BleManager.workoutData(0x01020304, 1500, 90, 600, 650);
        assertEquals(28, d.length);
        assertEquals(4, d[0]);
        assertEquals(1500, (d[4] & 0xFF) | (d[5] & 0xFF) << 8);
        assertEquals(90, d[8]);
        assertEquals(600, (d[12] & 0xFF) | (d[13] & 0xFF) << 8);
        assertEquals(650, (d[16] & 0xFF) | (d[17] & 0xFF) << 8);
    }

    @Test
    public void workout2RecordIsReadToTheByte() {
        int head = 4 + 4 + 2 + 2 + 2 + 1 + 1 + 4 * 5 + 1 + 1;
        int detail = 1 + 1 + 2 + 2 + 4 + 4 + 2 + 2 + 1 + 1 + 1;
        assertEquals(128, head + detail + BleManager.WORKOUT2_TAIL);
    }

    @Test
    public void nightsBelongToTheMorningAfter() {
        assertEquals("20261126", NightMovement.nightOf(new GregorianCalendar(2026, Calendar.NOVEMBER, 25, 22, 0)));
        assertEquals("20261125", NightMovement.nightOf(new GregorianCalendar(2026, Calendar.NOVEMBER, 25, 8, 30)));
        assertEquals(120, NightMovement.recordedMinutes(new GregorianCalendar(2026, Calendar.NOVEMBER, 25, 22, 0)));
        assertEquals(750, NightMovement.recordedMinutes(new GregorianCalendar(2026, Calendar.NOVEMBER, 25, 8, 30)));
        assertEquals(900, NightMovement.recordedMinutes(new GregorianCalendar(2026, Calendar.NOVEMBER, 25, 15, 0)));
    }

    @Test
    public void nightIsDescribedNotStaged() {
        byte[] m = { 0, 0, 0, 5, 9, 0, 0, (byte) 255, 0, 3 };
        NightMovement d = NightMovement.describe(m, 0, m.length);
        assertEquals(6, d.stillMinutes);
        assertEquals(3, d.movingMinutes);
        assertEquals(2, d.stirs);
        assertEquals(3, d.longestStill);
        assertEquals(1, d.notWorn);
    }
}
