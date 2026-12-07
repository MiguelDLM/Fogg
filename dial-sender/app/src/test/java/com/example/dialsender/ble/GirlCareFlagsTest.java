package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

/** GIRL_CARE byte 0: the firmware tests the whole byte, so "off" must be 0 (docs/protocols/18). */
public class GirlCareFlagsTest {
    @Test
    public void offIsZeroEvenWithTheReminderOn() {
        assertEquals(0, BleManager.girlCareFlags(false, true));
        assertEquals(0, BleManager.girlCareFlags(false, false));
    }

    @Test
    public void onKeepsTheVerifiedLayout() {
        assertEquals((byte) 0x81, BleManager.girlCareFlags(true, true));
        assertEquals((byte) 0x01, BleManager.girlCareFlags(true, false));
    }
}
