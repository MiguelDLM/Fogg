package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import android.Manifest;
import android.app.Application;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothManager;
import android.content.Context;
import android.content.SharedPreferences;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.Shadows;
import org.robolectric.annotation.Config;

import java.lang.reflect.Method;

/**
 * After the watch is flashed or restarts, Android's cached GATT table can make discovery come back
 * without the watch's service. The watch this phone already verified must be kept (and retried), not
 * forgotten: forgetting it left the QR as the only way back. A device never verified is still
 * forgotten, as before.
 */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 33)
public class BleManagerKeepWatchTest {

    private static final String WATCH = "AA:BB:CC:DD:EE:11";
    private static final String OTHER = "AA:BB:CC:DD:EE:22";

    private static void incompatible(BleManager m, BluetoothDevice d) throws Exception {
        Method h = BleManager.class.getDeclaredMethod("handleIncompatibleDevice", BluetoothDevice.class, String.class);
        h.setAccessible(true);
        h.invoke(m, d, BleManager.REASON_NO_SERVICE);
    }

    @Test
    public void a_verified_watch_without_its_service_is_kept() throws Exception {
        Application app = RuntimeEnvironment.getApplication();
        Shadows.shadowOf(app).grantPermissions(Manifest.permission.BLUETOOTH_CONNECT,
                Manifest.permission.BLUETOOTH_SCAN);
        BluetoothAdapter adapter = ((BluetoothManager) app.getSystemService(Context.BLUETOOTH_SERVICE)).getAdapter();
        Shadows.shadowOf(adapter).setEnabled(true);
        SharedPreferences prefs = app.getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);
        BleManager m = BleManager.getInstance(app);

        prefs.edit().putString("last_device_address", WATCH).putBoolean("device_verified", true).commit();
        incompatible(m, adapter.getRemoteDevice(WATCH));
        assertEquals(WATCH, m.getVerifiedDeviceAddress());

        // A device that never answered our protocol is forgotten.
        prefs.edit().putString("last_device_address", OTHER).putBoolean("device_verified", false).commit();
        incompatible(m, adapter.getRemoteDevice(OTHER));
        assertNull(m.getLastDeviceAddress());
    }
}
