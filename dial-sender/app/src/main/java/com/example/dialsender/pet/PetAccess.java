package com.example.dialsender.pet;

import android.content.Context;
import android.content.SharedPreferences;

import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.FoggApps;

import java.util.ArrayList;
import java.util.List;

/**
 * Who gets the pet: only a watch with Fogg firmware (its {@code app-host} store answers {@code 07F4}) that
 * has the pet watch app installed. Stock firmware answers the store query empty.
 *
 * The answer is checked with the watch (one {@code CMD_LIST} walk, a few short frames) after each health
 * sync and when the pet screen opens, and remembered for the watch it came from, so the background work
 * can ask {@link #isAllowed} without a round trip. While it is not allowed nothing about the pet runs; the
 * pet file and the app's health series stay, and the ledger catches up when the app is back.
 */
public final class PetAccess {

    /** Store id of the pet watch app ({@code firmware/apps/mascota}). */
    public static final int APP_ID = 0x00000F04;

    public enum Result { ALLOWED, NOT_CONNECTED, NO_FOGG_FIRMWARE, APP_NOT_INSTALLED }

    public interface Callback {
        void onResult(Result result);
    }

    static final String PREFS = "pet_access";
    static final String K_RESULT = "result";
    static final String K_WATCH = "watch";
    /** Where the pet app sits in the watch's store: a new address means it was reinstalled (data gone). */
    static final String K_APP_ADDR = "app_addr";

    enum Step { FOUND, NEXT_PAGE, ABSENT }

    private PetAccess() { }

    /**
     * After a {@code CMD_LIST} page: {@code seenIds} are the ids of all entries read so far, {@code total}
     * the count the watch reported, {@code pageSize} the entries in the last page.
     */
    static Step step(List<Integer> seenIds, int total, int pageSize, int appId) {
        if (seenIds.contains(appId))
            return Step.FOUND;
        if (pageSize > 0 && seenIds.size() < total)
            return Step.NEXT_PAGE;
        return Step.ABSENT;
    }

    /** The last answer for the watch now bound, without asking it. */
    public static boolean isAllowed(Context context) {
        String watch = BleManager.getInstance(context).getVerifiedDeviceAddress();
        SharedPreferences p = prefs(context);
        return watch != null && watch.equals(p.getString(K_WATCH, null))
                && Result.ALLOWED.name().equals(p.getString(K_RESULT, null));
    }

    /**
     * Asks the watch, remembers the answer and reports it on the main thread. NOT_CONNECTED is reported
     * but not remembered: the last real answer stands until the watch can be asked.
     */
    public static void check(Context context, Callback cb) {
        Context app = context.getApplicationContext();
        BleManager ble = BleManager.getInstance(app);
        if (!ble.isSessionReady()) {
            cb.onResult(Result.NOT_CONNECTED);
            return;
        }
        walk(app, ble, new ArrayList<Integer>(), cb);
    }

    private static void walk(Context app, BleManager ble, List<Integer> seen, Callback cb) {
        ble.queryAppStore(FoggApps.listQuery(seen.size()), payload -> {
            if (payload == null) {
                cb.onResult(Result.NOT_CONNECTED);
                return;
            }
            FoggApps.ListPage page = FoggApps.parseList(payload);
            if (page == null) {
                finish(app, ble, Result.NO_FOGG_FIRMWARE, cb);
                return;
            }
            for (FoggApps.Entry e : page.entries) {
                seen.add(e.appId);
                if (e.appId == APP_ID)
                    prefs(app).edit().putLong(K_APP_ADDR, e.addr & 0xFFFFFFFFL).apply();
            }
            switch (step(seen, page.total, page.entries.size(), APP_ID)) {
                case FOUND: finish(app, ble, Result.ALLOWED, cb); break;
                case NEXT_PAGE: walk(app, ble, seen, cb); break;
                default: finish(app, ble, Result.APP_NOT_INSTALLED, cb); break;
            }
        });
    }

    private static void finish(Context app, BleManager ble, Result r, Callback cb) {
        String watch = ble.getVerifiedDeviceAddress();
        SharedPreferences.Editor e = prefs(app).edit().putString(K_RESULT, r.name());
        if (watch != null)
            e.putString(K_WATCH, watch);
        e.apply();
        ble.log("Pet access: " + r);
        cb.onResult(r);
    }

    /** The pet app's store address as last seen, or -1. */
    public static long appAddress(Context c) {
        return prefs(c).getLong(K_APP_ADDR, -1);
    }

    private static SharedPreferences prefs(Context c) {
        return c.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
    }
}
