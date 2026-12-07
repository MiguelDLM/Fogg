package com.example.dialsender.ble;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;

/** The 07F6 requests and answers of firmware/mods/menu (also tested in jlufw-emu tests/menu_store.rs). */
public class WatchMenuTest {
    private static FoggApps.Entry app(int addr, int id) {
        return new FoggApps.Entry(addr, 0x2000, 0, id, 1, "App" + id);
    }

    @Test
    public void requestsAreTheModsBytes() {
        assertArrayEquals(new byte[] {0}, WatchMenu.readQuery());
        assertArrayEquals(new byte[] {2}, WatchMenu.resetQuery());
        List<WatchMenu.Item> l = Arrays.asList(new WatchMenu.Item(0xF81000, 3844), WatchMenu.Item.firmware(4));
        assertArrayEquals(new byte[] {1, 2, 0, (byte) 0xF8, 0x10, 0x00, 0, 0, 0x0F, 0x04, 0, 0, 0, 4, 0, 0, 0, 0},
                WatchMenu.setQuery(l));
    }

    @Test
    public void validLists() {
        assertTrue(WatchMenu.valid(Collections.singletonList(WatchMenu.Item.firmware(35))));
        assertFalse(WatchMenu.valid(new ArrayList<>()));
        assertFalse("unknown app_id", WatchMenu.valid(Collections.singletonList(WatchMenu.Item.firmware(27))));
        assertFalse("repeat", WatchMenu.valid(Arrays.asList(WatchMenu.Item.firmware(4), WatchMenu.Item.firmware(4))));
        assertFalse("not a sector", WatchMenu.valid(Collections.singletonList(new WatchMenu.Item(0xF81800, 1))));
        assertFalse("firmware row with an app_id", WatchMenu.valid(Collections.singletonList(new WatchMenu.Item(4, 1))));
        List<WatchMenu.Item> many = new ArrayList<>();
        for (int id : WatchMenu.FIRMWARE_IDS) many.add(WatchMenu.Item.firmware(id));
        assertEquals(37, many.size());
        assertTrue(WatchMenu.valid(many));
        many.add(new WatchMenu.Item(0xF81000, 1));
        assertFalse("38 rows", WatchMenu.valid(many));
    }

    @Test
    public void parsesTheAnswer() {
        byte[] p = {0, 1, 2, 1, 0, (byte) 0xF8, 0x10, 0x00, 0, 0, 0x0F, 0x04, 0, 0, 0, 22, 0, 0, 0, 0};
        WatchMenu.State s = WatchMenu.parse(p);
        assertEquals(0, s.status);
        assertTrue(s.saved);
        assertEquals(Arrays.asList(new WatchMenu.Item(0xF81000, 3844), WatchMenu.Item.firmware(22)), s.items);
        assertTrue(s.items.get(0).isStore());
        assertFalse(s.items.get(1).isStore());
        assertNull("wrong format", WatchMenu.parse(new byte[] {0, 2, 1, 0, 0, 0, 0, 4, 0, 0, 0, 0}));
        assertNull("short", WatchMenu.parse(Arrays.copyOf(p, p.length - 1)));
        assertNull("empty (stock firmware)", WatchMenu.parse(new byte[0]));
    }

    @Test
    public void relocateFollowsUpdatedAppsAndDropsRemovedOnes() {
        List<WatchMenu.Item> l = Arrays.asList(new WatchMenu.Item(0xF81000, 7), WatchMenu.Item.firmware(4),
                new WatchMenu.Item(0xF8C000, 9));
        // Nothing moved.
        assertNull(WatchMenu.relocate(l, Arrays.asList(app(0xF81000, 7), app(0xF8C000, 9))));
        // App 7 updated (now at 0xF90000), app 9 removed.
        assertEquals(Arrays.asList(new WatchMenu.Item(0xF90000, 7), WatchMenu.Item.firmware(4)),
                WatchMenu.relocate(l, Collections.singletonList(app(0xF90000, 7))));
    }
}
