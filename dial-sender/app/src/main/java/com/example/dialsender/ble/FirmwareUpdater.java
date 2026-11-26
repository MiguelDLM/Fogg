package com.example.dialsender.ble;

import android.annotation.SuppressLint;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothGatt;
import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothGattDescriptor;
import android.bluetooth.BluetoothGattService;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothProfile;
import android.bluetooth.le.BluetoothLeScanner;
import android.bluetooth.le.ScanCallback;
import android.bluetooth.le.ScanRecord;
import android.bluetooth.le.ScanResult;
import android.bluetooth.le.ScanSettings;
import android.content.Context;
import android.os.Handler;
import android.os.Looper;

import java.security.SecureRandom;
import java.util.ArrayDeque;
import java.util.Arrays;
import java.util.Locale;
import java.util.UUID;

/**
 * Runs {@link JlOta} over its own GATT connection to the watch's RCSP service, and finds the
 * watch again when it restarts into its update loader.
 *
 * <p>Both the firmware and the loader in {@code ota.bin} have the same service in their GATT
 * tables: AE00 with AE01 (write without response, handle 0x82) and AE02 (notify, 0x84). The
 * loader advertises what the firmware prepared for it ({@code 0x604EEC8}): manufacturer
 * 0x05D6, then "ATOLJ" ("JLOTA" reversed), 1, and the watch's BLE address (byte-reversed),
 * which is how the original app's library recognises it.
 */
public final class FirmwareUpdater {

    public interface Listener {
        void stage(int stage, long done, long total);

        /** Looking for the watch's loader after the restart. */
        void searching();

        void done();

        void failed(String why);
    }

    static final UUID SERVICE = UUID.fromString("0000ae00-0000-1000-8000-00805f9b34fb");
    static final UUID WRITE = UUID.fromString("0000ae01-0000-1000-8000-00805f9b34fb");
    static final UUID NOTIFY = UUID.fromString("0000ae02-0000-1000-8000-00805f9b34fb");
    static final UUID CCCD = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb");
    static final int COMPANY = 0x05D6;
    static final byte[] LOADER = {'A', 'T', 'O', 'L', 'J'};

    private static final long QUIET_MS = 20_000, SEARCH_MS = 60_000;

    private final Context context;
    private final byte[] ufw;
    private final Listener listener;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final SecureRandom random = new SecureRandom();
    private final ArrayDeque<byte[]> out = new ArrayDeque<>();

    private BluetoothGatt gatt;
    private BluetoothGattCharacteristic write;
    private JlOta ota;
    private int payload = 20;
    private boolean writing;
    /** The watch's address before the restart, as the loader advertises it. */
    private String oldAddress;
    private byte[] infoAddress;
    private boolean searching, finished, anyLoader;
    private ScanCallback scan;

    private final Runnable quiet = () -> fail("timeout");

    public FirmwareUpdater(Context context, byte[] ufw, Listener listener) {
        this.context = context.getApplicationContext();
        this.ufw = ufw;
        this.listener = listener;
    }

    /** Update the watch at this address (running its normal firmware, or already in its loader). */
    public void start(String address) {
        oldAddress = address;
        BluetoothAdapter a = adapter();
        if (a == null) {
            fail("bluetooth");
            return;
        }
        connect(a.getRemoteDevice(address));
    }

    /** An update that stopped half way: the watch sits in its loader; find any and go on. */
    public void repair() {
        anyLoader = true;
        searchLoader();
    }

    public void cancel() {
        finished = true;
        stopScan();
        close();
        handler.removeCallbacksAndMessages(null);
    }

    // ------------------------------------------------------------------ connection

    @SuppressLint("MissingPermission")
    private void connect(BluetoothDevice d) {
        close();
        ota = new JlOta(ufw, link, random);
        out.clear();
        writing = false;
        kick();
        gatt = d.connectGatt(context, false, callback, BluetoothDevice.TRANSPORT_LE);
    }

    @SuppressLint("MissingPermission")
    private void close() {
        if (gatt != null) {
            try {
                gatt.disconnect();
                gatt.close();
            } catch (Exception ignored) {
            }
            gatt = null;
        }
        write = null;
    }

    private final BluetoothGattCallback callback = new BluetoothGattCallback() {
        @SuppressLint("MissingPermission")
        @Override
        public void onConnectionStateChange(BluetoothGatt g, int status, int state) {
            handler.post(() -> {
                if (g != gatt || finished) return;
                if (state == BluetoothProfile.STATE_CONNECTED) {
                    kick();
                    g.discoverServices();
                } else if (state == BluetoothProfile.STATE_DISCONNECTED) {
                    close();
                    if (searching) {
                        searchLoader();
                    } else {
                        fail("disconnected");
                    }
                }
            });
        }

        @SuppressLint("MissingPermission")
        @Override
        public void onServicesDiscovered(BluetoothGatt g, int status) {
            handler.post(() -> {
                if (g != gatt || finished) return;
                BluetoothGattService s = g.getService(SERVICE);
                BluetoothGattCharacteristic n = s == null ? null : s.getCharacteristic(NOTIFY);
                write = s == null ? null : s.getCharacteristic(WRITE);
                BluetoothGattDescriptor c = n == null ? null : n.getDescriptor(CCCD);
                if (write == null || c == null) {
                    fail("no AE00");
                    return;
                }
                g.setCharacteristicNotification(n, true);
                c.setValue(BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE);
                g.writeDescriptor(c);
            });
        }

        @SuppressLint("MissingPermission")
        @Override
        public void onDescriptorWrite(BluetoothGatt g, BluetoothGattDescriptor d, int status) {
            handler.post(() -> {
                if (g != gatt || finished) return;
                if (!g.requestMtu(512)) begin(23);
            });
        }

        @Override
        public void onMtuChanged(BluetoothGatt g, int mtu, int status) {
            handler.post(() -> {
                if (g != gatt || finished) return;
                begin(status == BluetoothGatt.GATT_SUCCESS ? mtu : 23);
            });
        }

        @Override
        public void onCharacteristicChanged(BluetoothGatt g, BluetoothGattCharacteristic ch) {
            byte[] v = ch.getValue();
            if (v == null) return;
            byte[] copy = v.clone();
            handler.post(() -> {
                if (g != gatt || finished || ota == null) return;
                kick();
                ota.received(copy);
            });
        }

        @Override
        public void onCharacteristicWrite(BluetoothGatt g, BluetoothGattCharacteristic ch, int status) {
            handler.post(() -> {
                if (g != gatt || finished) return;
                writing = false;
                if (status != BluetoothGatt.GATT_SUCCESS) {
                    fail("write " + status);
                    return;
                }
                next();
            });
        }
    };

    private void begin(int mtu) {
        payload = Math.max(20, mtu - 3);
        ota.start();
    }

    /** RCSP packets are a byte stream for the watch: cut them to what one write carries. */
    private void send(byte[] b) {
        for (int i = 0; i < b.length; i += payload) {
            out.add(Arrays.copyOfRange(b, i, Math.min(b.length, i + payload)));
        }
        if (!writing) next();
    }

    @SuppressLint("MissingPermission")
    private void next() {
        if (writing || gatt == null || write == null) return;
        byte[] b = out.poll();
        if (b == null) return;
        writing = true;
        write.setValue(b);
        write.setWriteType(BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE);
        if (!gatt.writeCharacteristic(write)) {
            writing = false;
            out.addFirst(b);
            handler.postDelayed(this::next, 20);
        }
    }

    private void kick() {
        handler.removeCallbacks(quiet);
        handler.postDelayed(quiet, searching ? SEARCH_MS : QUIET_MS);
    }

    private final JlOta.Link link = new JlOta.Link() {
        @Override
        public void write(byte[] bytes) {
            send(bytes);
        }

        @Override
        public void progress(int stage, long done, long total) {
            kick();
            listener.stage(stage, done, total);
        }

        @Override
        public void reconnect(boolean byAdvertisement, byte[] bleAddress) {
            infoAddress = bleAddress;
            searching = true;
            kick();
            listener.searching();
            // The watch lets go itself (MSG_JL_DEV_DISCONNECT) and restarts; scan once it has.
            handler.postDelayed(() -> {
                if (searching && gatt != null) {
                    close();
                    searchLoader();
                }
            }, 3000);
        }

        @Override
        public void done() {
            // E7 is queued: give it time to leave, then let the watch restart.
            handler.removeCallbacks(quiet);
            handler.postDelayed(() -> {
                finished = true;
                close();
                listener.done();
            }, 1500);
        }

        @Override
        public void failed(int reason, int code) {
            fail(String.format(Locale.ROOT, "%d/%02X", reason, code));
        }
    };

    // ------------------------------------------------------------------ the loader

    @SuppressLint("MissingPermission")
    private void searchLoader() {
        if (finished || scan != null) return;
        searching = true;
        kick();
        BluetoothAdapter a = adapter();
        BluetoothLeScanner s = a == null ? null : a.getBluetoothLeScanner();
        if (s == null) {
            fail("bluetooth");
            return;
        }
        scan = new ScanCallback() {
            @Override
            public void onScanResult(int type, ScanResult r) {
                ScanRecord rec = r.getScanRecord();
                byte[] m = rec == null ? null : rec.getManufacturerSpecificData(COMPANY);
                if (!isLoader(m, anyLoader ? null : oldAddress, infoAddress)) return;
                handler.post(() -> {
                    if (scan == null || finished) return;
                    stopScan();
                    searching = false;
                    connect(r.getDevice());
                });
            }

            @Override
            public void onScanFailed(int errorCode) {
                handler.post(() -> fail("scan " + errorCode));
            }
        };
        s.startScan(null, new ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build(), scan);
    }

    /**
     * Manufacturer data of 0x05D6: "ATOLJ", a version, and the old address reversed. With no
     * address to match, any loader is taken (repair).
     */
    static boolean isLoader(byte[] m, String address, byte[] infoAddress) {
        if (m == null || m.length < 12) return false;
        for (int i = 0; i < 5; i++) {
            if (m[i] != LOADER[i]) return false;
        }
        if (address == null) return true;
        byte[] a = Arrays.copyOfRange(m, 6, 12);
        String reversed = mac(a, true), straight = mac(a, false);
        if (reversed.equalsIgnoreCase(address) || straight.equalsIgnoreCase(address)) return true;
        return infoAddress != null && (reversed.equalsIgnoreCase(mac(infoAddress, true)) || reversed.equalsIgnoreCase(mac(infoAddress, false)));
    }

    static String mac(byte[] a, boolean reverse) {
        StringBuilder s = new StringBuilder();
        for (int i = 0; i < 6; i++) {
            if (i > 0) s.append(':');
            s.append(String.format(Locale.ROOT, "%02X", a[reverse ? 5 - i : i] & 0xFF));
        }
        return s.toString();
    }

    @SuppressLint("MissingPermission")
    private void stopScan() {
        if (scan == null) return;
        try {
            BluetoothAdapter a = adapter();
            BluetoothLeScanner s = a == null ? null : a.getBluetoothLeScanner();
            if (s != null) s.stopScan(scan);
        } catch (Exception ignored) {
        }
        scan = null;
    }

    private BluetoothAdapter adapter() {
        BluetoothManager m = (BluetoothManager) context.getSystemService(Context.BLUETOOTH_SERVICE);
        return m == null ? null : m.getAdapter();
    }

    private void fail(String why) {
        if (finished) return;
        finished = true;
        stopScan();
        close();
        handler.removeCallbacksAndMessages(null);
        listener.failed(why);
    }
}
