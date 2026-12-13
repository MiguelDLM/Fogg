package com.example.dialsender.ble;

import static org.junit.Assert.assertEquals;

import android.Manifest;
import android.app.Application;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothManager;
import android.content.Context;

import org.robolectric.RuntimeEnvironment;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.Shadows;
import org.robolectric.annotation.Config;

import java.lang.reflect.Field;

/**
 * Switching watches: connect() to a newly picked watch starts the foreground service, which calls
 * reconnect() with the remembered (previous) watch. That call must not take the target back.
 */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 33)
public class BleManagerSwitchTest {

    private static final String PICKED = "AA:BB:CC:DD:EE:01";
    private static final String REMEMBERED = "AA:BB:CC:DD:EE:02";

    private static String target(BleManager m) throws Exception {
        Field f = BleManager.class.getDeclaredField("targetAddress");
        f.setAccessible(true);
        return (String) f.get(m);
    }

    @Test
    public void the_service_start_does_not_take_back_the_picked_watch() throws Exception {
        Application app = RuntimeEnvironment.getApplication();
        Shadows.shadowOf(app).grantPermissions(Manifest.permission.BLUETOOTH_CONNECT,
                Manifest.permission.BLUETOOTH_SCAN);
        BluetoothAdapter adapter = ((BluetoothManager) app.getSystemService(Context.BLUETOOTH_SERVICE)).getAdapter();
        Shadows.shadowOf(adapter).setEnabled(true);

        BleManager m = BleManager.getInstance(app);
        m.connect(adapter.getRemoteDevice(PICKED));
        m.reconnect(REMEMBERED); // what BleForegroundService.onStartCommand does
        assertEquals(PICKED, target(m));

        // A user disconnect stays: the service does not bring any watch back.
        m.disconnect();
        m.reconnect(REMEMBERED);
        assertEquals(null, target(m));
    }
}
