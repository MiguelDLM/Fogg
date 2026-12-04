package com.example.dialsender.ble;

import android.app.AlarmManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;

import java.util.Calendar;
import java.util.TimeZone;

/**
 * When the phone pulls the watch's health data, with or without the app on screen.
 *
 * Two triggers, both owned here so the activity and the service do not each fire their own sync:
 * <ul>
 *   <li><b>Session ready</b> (connect or reconnect): time, battery, then the health sync. A link that
 *       flaps does not sync again within {@link #MIN_RECONNECT_RESYNC_MS}.</li>
 *   <li><b>Checkpoints</b> ({@link #CHECKPOINTS_MIN}): an inexact {@code setAndAllowWhileIdle} alarm, which
 *       Doze delivers within its maintenance windows and which needs no permission. A {@code Handler}
 *       timer cannot do this: it counts only while the CPU is awake. The 00:10 one closes the day.</li>
 * </ul>
 * Syncing confirms (DELETEs) the records it reads, so the phone holds the history from then on; the watch
 * keeps what was not read yet while the phone is away.
 */
public final class HealthSyncScheduler implements BleManager.ConnectionObserver {

    /** Minutes of the day, ascending. */
    static final int[] CHECKPOINTS_MIN = { 10, 13 * 60, 18 * 60, 21 * 60 };
    /** After the connect burst (device info, time and settings), as MainActivity used to wait. */
    static final long POST_CONNECT_DELAY_MS = 4000;
    static final long MIN_RECONNECT_RESYNC_MS = 2 * 60_000L;
    /** Upper bound for keeping the CPU up through a checkpoint sync; released on completion. */
    static final long WAKE_LOCK_MS = 90_000L;

    static final String ACTION_CHECKPOINT = "com.example.dialsender.HEALTH_CHECKPOINT";
    private static final int REQUEST_CODE = 2001;

    private static HealthSyncScheduler instance;

    private final Context context;
    private final BleManager ble;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private Boolean lastSessionReady;
    private long lastAutoSyncAt;
    private PowerManager.WakeLock wakeLock;

    private final Runnable postConnectSync = this::syncNow;

    private final BleManager.BleStateListener completion = new BleManager.BleStateListener() {
        @Override public void onConnectionStateChange(boolean connected, boolean sessionReady) {
            if (!connected) releaseWakeLock();
        }
        @Override public void onHealthDataReceived(String keyName, byte[] payload) { }
        @Override public void onHealthSyncComplete() {
            // The pet only exists for Fogg watches with its app installed: ask (a few frames), then feed it.
            com.example.dialsender.pet.PetAccess.check(context, result -> {
                if (result != com.example.dialsender.pet.PetAccess.Result.ALLOWED) {
                    releaseWakeLock();
                    return;
                }
                if (com.example.dialsender.pet.PetSync.update(context))
                    ble.log("Pet ledger updated");
                // To the watch only if what it shows changed (at most daily, plus the user's changes).
                com.example.dialsender.pet.PetWatch.push(context, false, (err, detail) -> releaseWakeLock());
            });
        }
        @Override public void onTransferProgress(int percent, long done, long total) { }
        @Override public void onTransferComplete() { }
        @Override public void onLogUpdated() { }
    };

    private HealthSyncScheduler(Context context) {
        this.context = context.getApplicationContext();
        this.ble = BleManager.getInstance(this.context);
    }

    /** Idempotent: one scheduler per process, watching the link from the first call on. */
    public static synchronized HealthSyncScheduler install(Context context) {
        if (instance == null) {
            instance = new HealthSyncScheduler(context);
            instance.ble.addListener(instance.completion);
            instance.ble.addConnectionObserver(instance);
        }
        return instance;
    }

    @Override
    public void onConnectionStateChange(boolean connected, boolean sessionReady) {
        // This fires on every step of the connection, several times with sessionReady already true.
        if (lastSessionReady != null && lastSessionReady == sessionReady)
            return;
        lastSessionReady = sessionReady;
        if (!sessionReady) {
            handler.removeCallbacks(postConnectSync);
            return;
        }
        ble.syncTime();
        ble.readBattery();
        long now = System.currentTimeMillis();
        if (!shouldSyncOnConnect(now, lastAutoSyncAt)) {
            ble.log("Health sync on connect skipped: last one " + (now - lastAutoSyncAt) / 1000 + " s ago");
            return;
        }
        handler.removeCallbacks(postConnectSync);
        handler.postDelayed(postConnectSync, POST_CONNECT_DELAY_MS);
    }

    static boolean shouldSyncOnConnect(long now, long lastAutoSyncAt) {
        return lastAutoSyncAt == 0 || now - lastAutoSyncAt >= MIN_RECONNECT_RESYNC_MS || now < lastAutoSyncAt;
    }

    private void syncNow() {
        if (!ble.isSessionReady())
            return;
        lastAutoSyncAt = System.currentTimeMillis();
        ble.syncHealth();
    }

    /** A checkpoint alarm went off: sync now if linked, otherwise make sure the link is being sought. */
    void onCheckpoint() {
        arm(context);
        // The app's own update check rides on these wake-ups (at most daily, if the user allows it).
        com.example.dialsender.update.AppUpdater.maybeCheckInBackground(context);
        if (!ble.isAutoConnectEnabled() || ble.getVerifiedDeviceAddress() == null)
            return;
        if (ble.isSessionReady()) {
            ble.log("Health checkpoint: syncing");
            acquireWakeLock();
            syncNow();
        } else {
            // The connect path syncs once the session is ready.
            ble.log("Health checkpoint: watch not linked, (re)starting the link");
            BleForegroundService.start(context);
        }
    }

    // ---------- Alarm ----------

    /** Arms the next checkpoint (replacing any earlier one). */
    public static void arm(Context context) {
        AlarmManager am = context.getSystemService(AlarmManager.class);
        if (am == null)
            return;
        long at = nextCheckpoint(System.currentTimeMillis(), TimeZone.getDefault(), CHECKPOINTS_MIN);
        // Inexact on purpose: exact alarms need SCHEDULE_EXACT_ALARM, and a few minutes do not matter here.
        am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pendingIntent(context));
    }

    public static void cancel(Context context) {
        AlarmManager am = context.getSystemService(AlarmManager.class);
        if (am != null)
            am.cancel(pendingIntent(context));
    }

    private static PendingIntent pendingIntent(Context context) {
        Intent i = new Intent(context, Receiver.class).setAction(ACTION_CHECKPOINT);
        return PendingIntent.getBroadcast(context, REQUEST_CODE, i,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    /** The first checkpoint strictly after {@code now}, in local time (DST-safe: computed per day). */
    static long nextCheckpoint(long now, TimeZone tz, int[] minutesOfDay) {
        Calendar c = Calendar.getInstance(tz);
        for (int day = 0; day < 2; day++) {
            for (int m : minutesOfDay) {
                c.setTimeInMillis(now);
                c.add(Calendar.DAY_OF_YEAR, day);
                c.set(Calendar.HOUR_OF_DAY, m / 60);
                c.set(Calendar.MINUTE, m % 60);
                c.set(Calendar.SECOND, 0);
                c.set(Calendar.MILLISECOND, 0);
                if (c.getTimeInMillis() > now)
                    return c.getTimeInMillis();
            }
        }
        throw new IllegalArgumentException("no checkpoints");
    }

    // ---------- Wake lock ----------

    private void acquireWakeLock() {
        PowerManager pm = context.getSystemService(PowerManager.class);
        if (pm == null)
            return;
        if (wakeLock == null) {
            wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "dialsender:health-checkpoint");
            wakeLock.setReferenceCounted(false);
        }
        wakeLock.acquire(WAKE_LOCK_MS);
    }

    private void releaseWakeLock() {
        if (wakeLock != null && wakeLock.isHeld())
            wakeLock.release();
    }

    /** Delivers the checkpoint alarm. */
    public static final class Receiver extends BroadcastReceiver {
        @Override
        public void onReceive(Context context, Intent intent) {
            if (intent == null || !ACTION_CHECKPOINT.equals(intent.getAction()))
                return;
            install(context).onCheckpoint();
        }
    }
}
