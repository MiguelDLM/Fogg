package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;

import org.junit.Test;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.List;

public class WatchLogTest {
    @Test
    public void sixtyFourBytesALine() {
        byte[] p = new byte[128];
        byte[] a = "01/01#10:08:01 exitSleep -> 1, fallAsleep=1320, wakeup=1745".getBytes(StandardCharsets.UTF_8);
        System.arraycopy(a, 0, p, 0, a.length);
        System.arraycopy(a, 0, p, 64, a.length);
        List<String> l = WatchLog.parse(p);
        assertEquals(2, l.size());
        assertEquals("01/01#10:08:01 exitSleep -> 1, fallAsleep=1320, wakeup=1745", l.get(0));
    }

    @Test
    public void mergeKeepsTheLastWithoutRepeats() {
        assertEquals("b\nc\nd", WatchLog.merge("a\nb\nc", Arrays.asList("c", "d"), 3));
    }
}
