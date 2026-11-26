package com.example.dialsender.ble;

import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

/** The loader's advertisement as the firmware builds it for the loader (0x604EEC8). */
public class FirmwareUpdaterTest {
    /** After manufacturer 0x05D6: "ATOLJ", version 1, the BLE address as stored (reversed). */
    private static final byte[] ADV = JlAuth.hex("41544f4c4a01" + "ffeeddccbbaa" + "0000000000000000");

    @Test
    public void theLoaderOfThisWatch() {
        assertTrue(FirmwareUpdater.isLoader(ADV, "AA:BB:CC:DD:EE:FF", null));
        assertFalse(FirmwareUpdater.isLoader(ADV, "AA:BB:CC:DD:EE:00", null));
    }

    @Test
    public void anyLoaderWhenRepairing() {
        assertTrue(FirmwareUpdater.isLoader(ADV, null, null));
        assertFalse(FirmwareUpdater.isLoader(JlAuth.hex("4a4c4f544101ffeeddccbbaa"), null, null));
        assertFalse(FirmwareUpdater.isLoader(null, null, null));
    }
}
