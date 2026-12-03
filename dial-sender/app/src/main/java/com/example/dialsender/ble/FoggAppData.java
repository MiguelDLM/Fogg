package com.example.dialsender.ble;

import android.os.Handler;
import android.os.Looper;

import java.util.ArrayList;
import java.util.List;

/**
 * Sends an installed Fogg app its data (ABI 2): what a phone-side companion manages for it, such as the
 * notes of Notas. The watch app reads it with {@code data_size}/{@code data_read} (firmware/apps/sdk/fapp.h).
 *
 * <p>Steps, as app-host expects them: the app is looked up by id in the store ({@code CMD_LIST}),
 * {@code CMD_DATA} checks it and its data area (a query, where the watch can read its flash), then the data
 * goes as a {@code 07F4} file, which the watch only erases and writes (firmware/apps/README.md).
 */
public final class FoggAppData implements BleManager.BleStateListener {

    public interface Done {
        /** {@code error} is {@code null} on success; otherwise one of the {@link Error} values. */
        void onDone(Error error, String detail);
    }

    public enum Error { NOT_CONNECTED, NO_STORE, NOT_INSTALLED, OLD_APP, TOO_BIG, RUNNING, REFUSED, TRANSFER }

    private final BleManager ble;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private Done done;
    private boolean sending;

    public FoggAppData(BleManager ble) {
        this.ble = ble;
    }

    /** Sends {@code data} to the installed app {@code appId}; {@code done} runs on the main thread. */
    public void send(int appId, byte[] data, Done done) {
        this.done = done;
        if (!ble.isSessionReady()) {
            finish(Error.NOT_CONNECTED, null);
            return;
        }
        find(appId, new ArrayList<>(), data);
    }

    private void find(int appId, List<FoggApps.Entry> seen, byte[] data) {
        ble.queryAppStore(FoggApps.listQuery(seen.size()), payload -> {
            FoggApps.ListPage page = FoggApps.parseList(payload);
            if (page == null) {
                finish(payload == null ? Error.NOT_CONNECTED : Error.NO_STORE, null);
                return;
            }
            seen.addAll(page.entries);
            for (FoggApps.Entry e : seen) {
                if (e.appId == appId) {
                    reserve(e, data);
                    return;
                }
            }
            if (!page.entries.isEmpty() && seen.size() < page.total) {
                find(appId, seen, data);
            } else {
                finish(Error.NOT_INSTALLED, null);
            }
        });
    }

    private void reserve(FoggApps.Entry e, byte[] data) {
        byte[] blob = FoggApps.dataBlob(data);
        ble.queryAppStore(FoggApps.dataQuery(e.addr, blob.length), payload -> {
            if (payload == null || payload.length == 0) {
                finish(Error.NOT_CONNECTED, null);
                return;
            }
            int st = payload[0] & 0xFF;
            if (st == FoggApps.ST_UNKNOWN) {
                finish(Error.OLD_APP, null);        // a watch whose app-host has no CMD_DATA
            } else if (st == FoggApps.ST_RUNNING) {
                finish(Error.RUNNING, null);
            } else if (st == FoggApps.ST_NO_SPACE) {
                finish(Error.TOO_BIG, null);
            } else if (st != FoggApps.ST_OK) {
                finish(Error.REFUSED, "status " + st);
            } else {
                ble.log("Fogg app data: " + blob.length + " B for " + e.name + " at 0x" + Integer.toHexString(e.addr));
                sending = true;
                ble.addListener(this);
                ble.startFileTransfer(blob, FoggApps.KEY);
            }
        });
    }

    private void finish(Error error, String detail) {
        if (sending) ble.removeListener(this);
        sending = false;
        Done d = done;
        done = null;
        if (d != null) handler.post(() -> d.onDone(error, detail));
    }

    // ------------------------------------------------------------------ BleStateListener (the transfer)

    @Override
    public void onTransferComplete() {
        if (sending) finish(null, null);
    }

    @Override
    public void onTransferFailed(String reason) {
        if (sending) finish(Error.TRANSFER, reason);
    }

    @Override
    public void onConnectionStateChange(boolean connected, boolean sessionReady) {
        if (sending && !sessionReady) finish(Error.NOT_CONNECTED, null);
    }

    @Override
    public void onHealthDataReceived(String keyName, byte[] payload) {}

    @Override
    public void onHealthSyncComplete() {}

    @Override
    public void onTransferProgress(int percent, long bytesTransferred, long totalBytes) {}

    @Override
    public void onLogUpdated() {}
}
