package com.example.dialsender.ble;

import com.example.dialsender.R;

import java.util.ArrayList;
import java.util.List;

/**
 * The cards beside the watch face (swipe left from it): which are shown and in what order, read and
 * set through the {@code cards} mod over 07F5 (firmware/mods/cards/main.c). The watch keeps the list in
 * its persistent config and saves it to flash when it changes.
 */
public final class WatchCards {
    public static final byte KEY = (byte) 0xF5;
    public static final int N = 9;
    public static final int FORMAT = 1;
    public static final int OK = 0, UNKNOWN_REQUEST = 1, INVALID = 2;

    /** The firmware's card ids (table 0x60F4200, firmware/docs/08), in its factory order. */
    public static final int[] IDS = {1, 4, 0, 3, 5, 2, 6, 8, 9};

    private WatchCards() {}

    /** The watch's list: the first {@code shown} of {@code order} are shown. */
    public static final class State {
        public final int status, shown;
        public final int[] order;

        State(int status, int shown, int[] order) {
            this.status = status;
            this.shown = shown;
            this.order = order;
        }
    }

    public static byte[] readQuery() {
        return new byte[] {0};
    }

    /** Show the first {@code shown} cards of {@code order} (the 9 ids, each once). */
    public static byte[] setQuery(int shown, int[] order) {
        if (!valid(shown, order)) throw new IllegalArgumentException("not a list of the 9 cards");
        byte[] q = new byte[2 + N];
        q[0] = 1;
        q[1] = (byte) shown;
        for (int i = 0; i < N; i++) q[2 + i] = (byte) order[i];
        return q;
    }

    public static boolean valid(int shown, int[] order) {
        if (order == null || order.length != N || shown < 0 || shown > N) return false;
        boolean[] seen = new boolean[10];
        for (int id : order) {
            if (id < 0 || id > 9 || seen[id] || indexOf(id) < 0) return false;
            seen[id] = true;
        }
        return true;
    }

    /** The answer: status, format, shown, total, the 9 ids; {@code null} if it is not one. */
    public static State parse(byte[] p) {
        if (p == null || p.length < 4 + N || (p[1] & 0xFF) != FORMAT || (p[3] & 0xFF) != N) return null;
        int shown = p[2] & 0xFF;
        int[] order = new int[N];
        for (int i = 0; i < N; i++) order[i] = p[4 + i] & 0xFF;
        if (!valid(shown, order)) return null;
        return new State(p[0] & 0xFF, shown, order);
    }

    static int indexOf(int id) {
        for (int i = 0; i < IDS.length; i++) if (IDS[i] == id) return i;
        return -1;
    }

    /** The card's name as the watch shows it. */
    public static int nameRes(int id) {
        switch (id) {
            case 1: return R.string.cards_activity;
            case 4: return R.string.cards_sleep;
            case 0: return R.string.cards_heart_rate;
            case 3: return R.string.cards_spo2;
            case 5: return R.string.cards_weather;
            case 2: return R.string.cards_stress;
            case 6: return R.string.cards_music;
            case 8: return R.string.cards_calls;
            case 9: return R.string.cards_breathing;
            default: return R.string.cards_unknown;
        }
    }

    /** {@code order} with the shown ones first, as the watch stores it. */
    public static int[] compose(List<Integer> shownIds, List<Integer> hiddenIds) {
        List<Integer> all = new ArrayList<>(shownIds);
        all.addAll(hiddenIds);
        int[] o = new int[all.size()];
        for (int i = 0; i < o.length; i++) o[i] = all.get(i);
        return o;
    }
}
