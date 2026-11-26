package com.example.dialsender.ble;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashSet;
import java.util.List;

/**
 * LOG (0x050B): text the firmware writes about itself, 64 bytes per line,
 * "MM/DD#hh:mm:ss message", NUL-padded. In V006 almost all of it is the sleep
 * algorithm explaining when it decided you fell asleep and woke up
 * (fallAsleep/wakeup in minutes). Checked in facts.rs.
 */
public final class WatchLog {
    private WatchLog() {
    }

    public static List<String> parse(byte[] payload) {
        List<String> out = new ArrayList<>();
        for (int i = 0; i + 64 <= payload.length; i += 64) {
            int n = 0;
            while (n < 64 && payload[i + n] != 0) n++;
            String s = new String(payload, i, n, StandardCharsets.UTF_8).trim();
            if (!s.isEmpty()) out.add(s);
        }
        return out;
    }

    /** Old lines then new, without repeats, the last {@code keep}. */
    public static String merge(String old, List<String> fresh, int keep) {
        LinkedHashSet<String> all = new LinkedHashSet<>();
        if (!old.isEmpty()) all.addAll(Arrays.asList(old.split("\n")));
        all.addAll(fresh);
        List<String> l = new ArrayList<>(all);
        return String.join("\n", l.subList(Math.max(0, l.size() - keep), l.size()));
    }
}
