package com.example.dialsender.ble;

import com.example.dialsender.R;

import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;

/**
 * The watch's main menu: which apps it lists, in what order, in all 5 menu styles. Read and set through
 * the {@code menu} mod over 07F6 (firmware/mods/menu/main.c). A row is a firmware app (its app_id) or an
 * app installed from the Fogg store (the address of its store header, and its app_id); the watch draws
 * a store app with the icon it brings and opens it straight away. The list lives in its own sector of
 * external flash; erasing it brings back the one built into the firmware.
 */
public final class WatchMenu {
    public static final byte KEY = (byte) 0xF6;
    public static final int FORMAT = 1;
    public static final int MAX = 37;
    public static final int OK = 0, MALFORMED = 1, INVALID = 2;

    /** The firmware apps the menu can show (its two row tables, firmware/docs/08 §2). */
    public static final int[] FIRMWARE_IDS = {
        25, 4, 8, 6, 0, 37, 1, 33, 11, 13, 16, 17, 12, 14, 9, 15, 36, 35, 19, 3, 40, 41, 42,
        22, 10, 32, 31, 21, 24, 34, 23, 26, 18, 2, 5, 7, 20,
    };

    private WatchMenu() {}

    /** One row. */
    public static final class Item {
        /** A firmware app_id (&lt; 0x100), or the store header address of an installed app. */
        public final int ref;
        /** The store app's id; 0 for a firmware app. */
        public final int appId;

        public Item(int ref, int appId) {
            this.ref = ref;
            this.appId = appId;
        }

        public static Item firmware(int id) {
            return new Item(id, 0);
        }

        public static Item store(FoggApps.Entry e) {
            return new Item(e.addr, e.appId);
        }

        public boolean isStore() {
            return (ref & 0xFFFFFFFFL) >= 0x100;
        }

        @Override
        public boolean equals(Object o) {
            return o instanceof Item && ((Item) o).ref == ref && ((Item) o).appId == appId;
        }

        @Override
        public int hashCode() {
            return ref * 31 + appId;
        }
    }

    /** The watch's answer: status, whether the list is one saved from the phone, the rows. */
    public static final class State {
        public final int status;
        public final boolean saved;
        public final List<Item> items;

        State(int status, boolean saved, List<Item> items) {
            this.status = status;
            this.saved = saved;
            this.items = items;
        }
    }

    public static byte[] readQuery() {
        return new byte[] {0};
    }

    /** Erase the saved list: the watch goes back to the firmware's built-in one. */
    public static byte[] resetQuery() {
        return new byte[] {2};
    }

    public static byte[] setQuery(List<Item> items) {
        if (!valid(items)) throw new IllegalArgumentException("not a menu list");
        ByteBuffer b = ByteBuffer.allocate(2 + 8 * items.size());
        b.put((byte) 1).put((byte) items.size());
        for (Item i : items) b.putInt(i.ref).putInt(i.appId);
        return b.array();
    }

    public static boolean isFirmwareId(int id) {
        for (int f : FIRMWARE_IDS) if (f == id) return true;
        return false;
    }

    /** 1..37 rows, each once; firmware rows known to the menu, store rows at a sector of the store. */
    public static boolean valid(List<Item> items) {
        if (items == null || items.isEmpty() || items.size() > MAX) return false;
        List<Integer> refs = new ArrayList<>();
        for (Item i : items) {
            if (refs.contains(i.ref)) return false;
            refs.add(i.ref);
            if (i.isStore() ? (i.ref & 0xFFF) != 0 : !isFirmwareId(i.ref) || i.appId != 0) return false;
        }
        return true;
    }

    /** Status, format, n, source (1 saved, 0 built-in), n × (ref, app_id) big-endian; {@code null} if not. */
    public static State parse(byte[] p) {
        if (p == null || p.length < 4 || (p[1] & 0xFF) != FORMAT) return null;
        int n = p[2] & 0xFF;
        if (n < 1 || n > MAX || p.length != 4 + 8 * n) return null;
        ByteBuffer b = ByteBuffer.wrap(p, 4, 8 * n);
        List<Item> items = new ArrayList<>();
        for (int i = 0; i < n; i++) items.add(new Item(b.getInt(), b.getInt()));
        return new State(p[0] & 0xFF, p[3] == 1, items);
    }

    /**
     * {@code items} with each store row pointed at where its app is installed now (found by app_id; an
     * update can move it), and rows of apps no longer installed left out. {@code null} when nothing changes.
     */
    public static List<Item> relocate(List<Item> items, List<FoggApps.Entry> installed) {
        List<Item> out = new ArrayList<>();
        boolean changed = false;
        for (Item i : items) {
            if (!i.isStore()) {
                out.add(i);
                continue;
            }
            FoggApps.Entry at = null;
            for (FoggApps.Entry e : installed) if (e.appId == i.appId) at = e;
            if (at == null) {
                changed = true;
            } else {
                Item moved = Item.store(at);
                if (!moved.equals(i)) changed = true;
                if (!out.contains(moved)) out.add(moved);
            }
        }
        return changed && !out.isEmpty() ? out : null;
    }

    /** The firmware app's name as the watch shows it. */
    public static int nameRes(int id) {
        switch (id) {
            case 0: return R.string.menu_app_sports;
            case 1: return R.string.menu_app_records;
            case 2: return R.string.menu_app_dialpad;
            case 3: return R.string.menu_app_contacts;
            case 4: return R.string.menu_app_heart_rate;
            case 5: return R.string.menu_app_stress;
            case 6: return R.string.menu_app_sleep;
            case 7: return R.string.menu_app_blood_pressure;
            case 8: return R.string.menu_app_spo2;
            case 9: return R.string.menu_app_breathing;
            case 10: return R.string.menu_app_notifications;
            case 11: return R.string.menu_app_alarm;
            case 12: return R.string.menu_app_music;
            case 13: return R.string.menu_app_weather;
            case 14: return R.string.menu_app_camera;
            case 15: return R.string.menu_app_find_phone;
            case 16: return R.string.menu_app_stopwatch;
            case 17: return R.string.menu_app_timer;
            case 18: return R.string.menu_app_world_clock;
            case 19: return R.string.menu_app_voice;
            case 20: return R.string.menu_app_stock;
            case 21: return R.string.menu_app_always_on;
            case 22: return R.string.menu_app_settings;
            case 23: return R.string.menu_app_calculator;
            case 24: return R.string.menu_app_menu_style;
            case 25: return R.string.menu_app_activity;
            case 26: return R.string.menu_app_calendar;
            case 31: return R.string.menu_app_dnd;
            case 32: return R.string.menu_app_brightness;
            case 33: return R.string.menu_app_calls;
            case 34: return R.string.menu_app_language;
            case 35: return R.string.menu_app_store_launcher;
            case 36: return R.string.menu_app_tools;
            case 37: return R.string.menu_app_game_record;
            case 40: return R.string.menu_app_compass;
            case 41: return R.string.menu_app_altimeter;
            case 42: return R.string.menu_app_barometer;
            default: return R.string.menu_app_unknown;
        }
    }
}
