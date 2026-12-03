package com.example.dialsender.ble;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;

import org.junit.Test;

public class FoggRadarTest {

    @Test
    public void roundtripAndClamping() {
        FoggRadar.Config c = new FoggRadar.Config();
        c.blinkMs = 420;
        c.volume = 9;
        c.zoomLevels = 2;
        c.balls = new int[] { 3, 1, 2 };

        byte[] raw = FoggRadar.encode(c);
        assertEquals(FoggRadar.SIZE, raw.length);

        FoggRadar.Config out = FoggRadar.decode(raw);
        assertEquals(420, out.blinkMs);
        assertEquals(9, out.volume);
        assertEquals(2, out.zoomLevels);
        assertArrayEquals(new int[] { 3, 1, 2 }, out.balls);
    }

    @Test
    public void invalidMagicFallsBackToDefaults() {
        FoggRadar.Config out = FoggRadar.decode(new byte[12]);
        assertEquals(566, out.blinkMs);
        assertEquals(16, out.volume);
        assertEquals(3, out.zoomLevels);
        assertArrayEquals(new int[] { 3, 2, 1 }, out.balls);
    }
}
