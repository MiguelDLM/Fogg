package com.example.dialsender.fragments;

import android.Manifest;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothManager;
import android.bluetooth.BluetoothProfile;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.Handler;
import android.os.Looper;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.util.TypedValue;
import android.view.Gravity;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TimePicker;
import android.widget.TextView;
import android.widget.Toast;

import androidx.annotation.NonNull;

import com.example.dialsender.theme.ThemeManager;

import com.example.dialsender.ble.WatchCallController;
import androidx.annotation.Nullable;
import androidx.appcompat.app.AlertDialog;
import androidx.core.content.ContextCompat;
import androidx.fragment.app.Fragment;

import com.example.dialsender.R;
import com.example.dialsender.ble.AgpsFile;
import com.example.dialsender.ble.BleManager;
import com.example.dialsender.ble.WatchCustomCaps;
import com.example.dialsender.ble.WatchFilter;
import com.example.dialsender.ble.WatchPack;

import java.io.File;
import java.io.FileWriter;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.List;
import java.util.Locale;

public class DeviceFragment extends Fragment implements BleManager.BleStateListener {

    private View statusIndicator;
    private TextView txtStatus;
    private Button btnConnect;
    private android.widget.ImageView imgWatch;

    private TextView txtBattery;
    private TextView txtRssi;
    private TextView txtDeviceName;
    private TextView txtDeviceMac;
    private View statsRow;

    private TextView txtBacklight;
    private TextView txtRaiseToWake;
    private TextView txtFirmware;
    private TextView txtFirmwareRowValue;
    private View rowCustomImage;
    private View dividerCustomImage;
    private TextView txtCustomImageSub;
    private View rowAppStore;
    private View rowCards, dividerCards;
    private TextView txtCardsSub;
    private View rowWatchDials, dividerWatchDials;
    private TextView txtWatchDialsSub;
    private View rowMenu, dividerMenu;
    private TextView txtMenuSub;
    private TextView txtFoggFirmwareSub;
    private View dividerAppStore;
    private View rowBackup, dividerBackup;
    private TextView txtBackupSub;
    private TextView txtAppStoreSub;

    private BleManager bleManager;
    private BluetoothManager bluetoothManager;
    private BluetoothAdapter bluetoothAdapter;
    private final Handler handler = new Handler(Looper.getMainLooper());

    private boolean isAgpsTransferActive = false;
    private String activeTransferTitle = "";
    private AlertDialog activeProgressDialog;
    private android.widget.ProgressBar activeProgressBar;

    @Nullable
    @Override
    public View onCreateView(@NonNull LayoutInflater inflater, @Nullable ViewGroup container,
            @Nullable Bundle savedInstanceState) {
        View view = inflater.inflate(R.layout.fragment_device, container, false);

        // Connection UI
        imgWatch = view.findViewById(R.id.imgWatch);
        statusIndicator = view.findViewById(R.id.statusIndicator);
        txtStatus = view.findViewById(R.id.txtStatus);
        btnConnect = view.findViewById(R.id.btnConnect);

        txtBattery = view.findViewById(R.id.txtBattery);
        txtRssi = view.findViewById(R.id.txtRssi);
        txtDeviceName = view.findViewById(R.id.txtDeviceName);
        txtDeviceMac = view.findViewById(R.id.txtDeviceMac);
        statsRow = view.findViewById(R.id.statsRow);

        txtBacklight = view.findViewById(R.id.txtBacklight);
        txtRaiseToWake = view.findViewById(R.id.txtRaiseToWake);
        txtFirmware = view.findViewById(R.id.txtFirmware);
        txtFirmwareRowValue = view.findViewById(R.id.txtFirmwareRowValue);
        rowCustomImage = view.findViewById(R.id.rowCustomImage);
        dividerCustomImage = view.findViewById(R.id.dividerCustomImage);
        txtCustomImageSub = view.findViewById(R.id.txtCustomImageSub);
        rowAppStore = view.findViewById(R.id.rowAppStore);
        rowCards = view.findViewById(R.id.rowCards);
        dividerCards = view.findViewById(R.id.dividerCards);
        txtCardsSub = view.findViewById(R.id.txtCardsSub);
        rowWatchDials = view.findViewById(R.id.rowWatchDials);
        dividerWatchDials = view.findViewById(R.id.dividerWatchDials);
        txtWatchDialsSub = view.findViewById(R.id.txtWatchDialsSub);
        rowMenu = view.findViewById(R.id.rowMenu);
        dividerMenu = view.findViewById(R.id.dividerMenu);
        txtMenuSub = view.findViewById(R.id.txtMenuSub);
        dividerAppStore = view.findViewById(R.id.dividerAppStore);
        rowBackup = view.findViewById(R.id.rowBackup);
        dividerBackup = view.findViewById(R.id.dividerBackup);
        txtBackupSub = view.findViewById(R.id.txtBackupSub);
        txtAppStoreSub = view.findViewById(R.id.txtAppStoreSub);

        bluetoothManager = (BluetoothManager) requireContext()
                .getSystemService(Context.BLUETOOTH_SERVICE);
        if (bluetoothManager != null) {
            bluetoothAdapter = bluetoothManager.getAdapter();
        }

        bleManager = BleManager.getInstance(requireContext());
        bleManager.addListener(this);

        btnConnect.setOnClickListener(v -> handleConnect());

        View btnQrPair = view.findViewById(R.id.btnQrPair);
        if (btnQrPair != null) {
            btnQrPair.setOnClickListener(v ->
                    startActivity(new Intent(requireContext(), com.example.dialsender.QrDeviceScannerActivity.class)));
        }

        // Device function entries
        View btnWatchFaces = view.findViewById(R.id.btnWatchFaces);
        if (btnWatchFaces != null) {
            btnWatchFaces.setOnClickListener(v -> {
                if (getActivity() instanceof com.example.dialsender.MainActivity) {
                    ((com.example.dialsender.MainActivity) getActivity())
                            .showFragment(new DialsFragment());
                }
            });
        }
        if (rowCustomImage != null) {
            rowCustomImage.setOnClickListener(v -> {
                WatchCustomCaps.Caps caps = bleManager.getCustomCaps();
                if (!bleManager.isSessionReady() || caps == null || !caps.hasExtImage()) {
                    Toast.makeText(requireContext(), getString(R.string.device_not_connected), Toast.LENGTH_SHORT).show();
                    return;
                }
                startActivity(new Intent(requireContext(), com.example.dialsender.WatchImageEditorActivity.class));
            });
        }
        if (rowBackup != null) {
            rowBackup.setOnClickListener(v ->
                    startActivity(new Intent(requireContext(), com.example.dialsender.WatchBackupActivity.class)));
        }
        if (rowMenu != null) {
            rowMenu.setOnClickListener(v ->
                    startActivity(new Intent(requireContext(), com.example.dialsender.WatchMenuActivity.class)));
        }
        if (rowWatchDials != null) {
            rowWatchDials.setOnClickListener(v ->
                    startActivity(new Intent(requireContext(), com.example.dialsender.WatchDialsActivity.class)));
        }
        if (rowCards != null) {
            rowCards.setOnClickListener(v ->
                    startActivity(new Intent(requireContext(), com.example.dialsender.WatchCardsActivity.class)));
        }
        if (rowAppStore != null) {
            rowAppStore.setOnClickListener(v ->
                    startActivity(new Intent(requireContext(), com.example.dialsender.AppStoreActivity.class)));
        }
        View rowNotifications = view.findViewById(R.id.rowNotifications);
        if (rowNotifications != null) {
            rowNotifications.setOnClickListener(v ->
                    startActivity(new Intent(requireContext(), com.example.dialsender.NotificationSettingsActivity.class)));
        }
        View rowAlarms = view.findViewById(R.id.rowAlarms);
        if (rowAlarms != null) {
            rowAlarms.setOnClickListener(v ->
                    startActivity(new Intent(requireContext(), com.example.dialsender.AlarmsActivity.class)));
        }
        View rowWorldClock = view.findViewById(R.id.rowWorldClock);
        if (rowWorldClock != null) {
            rowWorldClock.setOnClickListener(v ->
                    startActivity(new Intent(requireContext(), com.example.dialsender.WorldClockActivity.class)));
        }
        View rowStock = view.findViewById(R.id.rowStock);
        if (rowStock != null) {
            rowStock.setOnClickListener(v ->
                    startActivity(new Intent(requireContext(), com.example.dialsender.StockMarketActivity.class)));
        }
        setupCallControl(view);
        // Find watch (FIND_WATCH 0x0234): the frame is accepted but the watch
        // never rings — see docs/protocols/15-MONITORING-AND-ACTIONS.md §2.
        // setupFindWatch(view);
        setupMonitoring(view);
        setupStandbyRow(view, R.id.rowStandby, R.id.txtStandby);

        View btnCamera = view.findViewById(R.id.btnCamera);
        if (btnCamera != null) {
            btnCamera.setOnClickListener(v ->
                    startActivity(new Intent(requireContext(), com.example.dialsender.CameraActivity.class)));
        }

        View btnAgps = view.findViewById(R.id.btnAgps);
        if (btnAgps != null) {
            btnAgps.setOnClickListener(v -> startAgpsSync());
        }
        View rowSms = view.findViewById(R.id.rowSmsReplies);
        if (rowSms != null) rowSms.setOnClickListener(v -> editSmsReplies());
        View rowLog = view.findViewById(R.id.rowWatchLog);
        if (rowLog != null) rowLog.setOnClickListener(v -> showWatchLog());
        View btnPacks = view.findViewById(R.id.btnPacks);
        if (btnPacks != null) {
            btnPacks.setOnClickListener(v -> showPacks());
        }
        View rowFirmware = view.findViewById(R.id.rowFirmware);
        if (rowFirmware != null) rowFirmware.setOnClickListener(v -> askFirmware(false));
        View rowFogg = view.findViewById(R.id.rowFoggFirmware);
        if (rowFogg != null) rowFogg.setOnClickListener(v -> askFoggFirmware());
        txtFoggFirmwareSub = view.findViewById(R.id.txtFoggFirmwareSub);
        View rowRepair = view.findViewById(R.id.rowFirmwareRepair);
        if (rowRepair != null) rowRepair.setOnClickListener(v -> askFirmware(true));

        // Anti-pérdida toggle (verified: SET ANTI_LOST 0x0215, int8 0/1)
        TextView txtAntiLost = view.findViewById(R.id.txtAntiLost);
        View rowAntiLost = view.findViewById(R.id.rowAntiLost);
        if (txtAntiLost != null && rowAntiLost != null) {
            android.content.SharedPreferences sp = requireContext()
                    .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);
            boolean[] state = { sp.getBoolean("set_antilost", false) };
            txtAntiLost.setText(state[0] ? R.string.state_on : R.string.state_off);
            rowAntiLost.setOnClickListener(v -> {
                state[0] = !state[0];
                txtAntiLost.setText(state[0] ? R.string.state_on : R.string.state_off);
                sp.edit().putBoolean("set_antilost", state[0]).apply();
                if (bleManager.isSessionReady()) {
                    bleManager.sendSetting(0x15, new byte[] { (byte) (state[0] ? 1 : 0) });
                } else {
                    Toast.makeText(requireContext(), getString(R.string.device_not_connected), Toast.LENGTH_SHORT).show();
                }
            });
        }

        android.content.SharedPreferences sp2 = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);

        // No molestar (verified: NO_DISTURB_RANGE 0x020A = enabled + 3x BleTimeRange[en,sh,sm,eh,em])
        TextView txtDnd = view.findViewById(R.id.txtDnd);
        View rowDnd = view.findViewById(R.id.rowDnd);
        if (txtDnd != null && rowDnd != null) {
            boolean[] on = { sp2.getBoolean("set_dnd", false) };
            txtDnd.setText(on[0] ? R.string.state_on : R.string.state_off);
            rowDnd.setOnClickListener(v -> {
                on[0] = !on[0];
                txtDnd.setText(on[0] ? R.string.state_on : R.string.state_off);
                sp2.edit().putBoolean("set_dnd", on[0]).apply();
                if (bleManager.isSessionReady()) {
                    byte en = (byte) (on[0] ? 1 : 0);
                    byte[] p = new byte[16];
                    p[0] = en;                 // global enabled
                    p[1] = en; p[2] = 22; p[3] = 0; p[4] = 8; p[5] = 0; // range1 22:00–08:00
                    bleManager.sendSetting(0x0A, p);
                } else {
                    Toast.makeText(requireContext(), getString(R.string.device_not_connected), Toast.LENGTH_SHORT).show();
                }
            });
        }


        // Luz de fondo (Backlight)
        View rowBacklight = view.findViewById(R.id.rowBacklight);
        if (rowBacklight != null && txtBacklight != null) {
            rowBacklight.setOnClickListener(v -> {
                String[] options = {getString(R.string.device_backlight_5s), getString(R.string.device_backlight_10s), getString(R.string.device_backlight_15s), getString(R.string.device_backlight_20s)};
                int[] values = {5, 10, 15, 20};
                new androidx.appcompat.app.AlertDialog.Builder(requireContext())
                    .setTitle(getString(R.string.device_backlight_title))
                    .setItems(options, (dialog, which) -> {
                        int seconds = values[which];
                        txtBacklight.setText(seconds + "s");
                        sp2.edit().putInt("set_backlight", seconds).apply();
                        if (bleManager.isSessionReady()) {
                            bleManager.sendSetting(0x08, new byte[] { (byte) seconds });
                        } else {
                            Toast.makeText(requireContext(), getString(R.string.device_not_connected), Toast.LENGTH_SHORT).show();
                        }
                    })
                    .show();
            });
        }

        // Activar al levantar (Raise to Wake)
        View rowRaiseToWake = view.findViewById(R.id.rowRaiseToWake);
        if (rowRaiseToWake != null && txtRaiseToWake != null) {
            boolean[] on = { sp2.getBoolean("set_raise_to_wake", false) };
            txtRaiseToWake.setText(on[0] ? R.string.state_on : R.string.state_off);
            rowRaiseToWake.setOnClickListener(v -> {
                on[0] = !on[0];
                txtRaiseToWake.setText(on[0] ? R.string.state_on : R.string.state_off);
                sp2.edit().putBoolean("set_raise_to_wake", on[0]).apply();
                if (bleManager.isSessionReady()) {
                    byte[] p = new byte[] { (byte) (on[0] ? 1 : 0), 0, 0, 23, 59 };
                    bleManager.sendSetting(0x0C, p);
                } else {
                    Toast.makeText(requireContext(), getString(R.string.device_not_connected), Toast.LENGTH_SHORT).show();
                }
            });
        }

        // Shake wrist for photo: there is no such key in the protocol, and the
        // handler only opened the same CameraActivity the camera row opens.
        // View btnShakeCamera = view.findViewById(R.id.btnShakeCamera);
        // if (btnShakeCamera != null) {
        //     btnShakeCamera.setOnClickListener(v ->
        //             startActivity(new Intent(requireContext(), com.example.dialsender.CameraActivity.class)));
        // }

        // Desconectar
        View btnDisconnect = view.findViewById(R.id.btnDisconnect);
        if (btnDisconnect != null) {
            btnDisconnect.setOnClickListener(v -> {
                bleManager.disconnect();
                Toast.makeText(requireContext(), getString(R.string.device_disconnecting), Toast.LENGTH_SHORT).show();
            });
        }

        return view;
    }

    @Override
    public void onResume() {
        super.onResume();
        bleManager.addListener(this);
        syncConnectionUi();
        checkNotificationListenerAccess();
    }

    private void syncConnectionUi() {
        boolean sessionReady = bleManager.isSessionReady();
        boolean connected = bleManager.isConnected();

        // Device identity (name + MAC) from the last bound device
        String name = bleManager.getLastDeviceName();
        String addr = bleManager.getLastDeviceAddress();
        if (txtDeviceName != null)
            txtDeviceName.setText(name != null && !name.isEmpty() ? name : getString(R.string.device_default_name));
        loadWatchImage(name);
        if (txtDeviceMac != null)
            txtDeviceMac.setText(addr != null ? addr : getString(R.string.device_unbound));

        if (sessionReady) {
            statusIndicator.setBackgroundResource(R.drawable.indicator_connected);
            txtStatus.setText(R.string.connected);
            txtStatus.setTextColor(com.example.dialsender.theme.ThemeManager.getTheme(requireContext()).success);
            btnConnect.setText(R.string.reconnect);

            android.content.SharedPreferences sp = requireContext()
                    .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);
            int batt = sp.getInt("battery_level", 0);
            // Battery shown inline next to device name
            if (txtBattery != null)
                // The layout already shows a battery vector next to this label.
                txtBattery.setText(batt > 0 ? batt + "%" : "");

            // Firmware version shown in the statsRow chip
            if (statsRow != null)
                statsRow.setVisibility(View.VISIBLE);
            if (txtRssi != null)
                txtRssi.setText("FW:");
            String version = sp.getString("firmware_version", "");
            if (version.isEmpty() || version.equals("v") || version.equals("v0.0.0")) {
                String fwVer = sp.getString("device_info_firmware_version", "");
                String fullVer = sp.getString("device_info_full_version", "");
                if (!fwVer.isEmpty() && !fwVer.equals("0.0.0")) {
                    version = "v" + fwVer;
                } else if (!fullVer.isEmpty()) {
                    version = (fullVer.startsWith("v") || fullVer.startsWith("V")) ? fullVer : "v" + fullVer;
                } else {
                    version = "—";
                }
            }
            if (txtFirmware != null)
                txtFirmware.setText(version);
            if (txtFirmwareRowValue != null)
                txtFirmwareRowValue.setText(getString(R.string.fw_row_version, version));
        } else if (connected) {
            txtStatus.setText(R.string.connecting);
            txtStatus.setTextColor(com.example.dialsender.theme.ThemeManager.getTheme(requireContext()).warning);
            if (txtBattery != null) txtBattery.setText("");
            if (statsRow != null)
                statsRow.setVisibility(View.GONE);
            if (txtFirmwareRowValue != null)
                txtFirmwareRowValue.setText("—");
        } else {
            statusIndicator.setBackgroundResource(R.drawable.indicator_disconnected);
            txtStatus.setText(R.string.disconnected);
            txtStatus.setTextColor(com.example.dialsender.theme.ThemeManager.getTheme(requireContext()).danger);
            btnConnect.setText(R.string.scan_connect);
            if (txtBattery != null) txtBattery.setText("");
            if (statsRow != null)
                statsRow.setVisibility(View.GONE);
            if (txtFirmwareRowValue != null)
                txtFirmwareRowValue.setText("—");
        }

        android.content.SharedPreferences sp = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);
        if (txtBacklight != null) {
            int sec = sp.getInt("set_backlight", 5);
            txtBacklight.setText(sec + "s");
        }
        if (txtRaiseToWake != null) {
            boolean rt = sp.getBoolean("set_raise_to_wake", false);
            txtRaiseToWake.setText(rt ? R.string.state_on : R.string.state_off);
        }

        // Custom firmware capabilities (07FE): show custom image row only if watch announces CAP_EXT_IMAGE.
        WatchCustomCaps.Caps caps = sessionReady ? bleManager.getCustomCaps() : null;
        boolean showExtImage = caps != null && caps.hasExtImage();
        int vis = showExtImage ? View.VISIBLE : View.GONE;
        if (rowCustomImage != null) rowCustomImage.setVisibility(vis);
        if (dividerCustomImage != null) dividerCustomImage.setVisibility(vis);
        if (showExtImage && txtCustomImageSub != null) {
            txtCustomImageSub.setText(getString(R.string.dev_custom_image_sub, 466, 466));
        }

        if (txtFoggFirmwareSub != null) {
            String flag = requireContext().getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE)
                    .getString("device_info_firmware_flag", "");
            java.util.List<com.example.dialsender.ble.FoggPatches.Entry> patches =
                    com.example.dialsender.ble.FoggPatches.forFlag(requireContext(), flag);
            txtFoggFirmwareSub.setText(foggSubtitle(caps, patches));
            refreshFoggPatches();
        }

        // Backup of the font and UI pack (mem-read): shown on a Fogg watch of a known model.
        String backupFlag = requireContext().getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE)
                .getString("device_info_firmware_flag", "");
        boolean canBackup = caps != null && caps.hasMemRead()
                && com.example.dialsender.ble.WatchBackup.supported(backupFlag);
        int backupVis = canBackup ? View.VISIBLE : View.GONE;
        if (rowBackup != null) rowBackup.setVisibility(backupVis);
        if (dividerBackup != null) dividerBackup.setVisibility(backupVis);
        if (canBackup && txtBackupSub != null) {
            com.example.dialsender.ble.WatchBackup.Status bs = com.example.dialsender.ble.WatchBackup.status(
                    com.example.dialsender.ble.WatchBackup.dir(requireContext().getFilesDir(), backupFlag));
            txtBackupSub.setText(bs != null
                    ? getString(R.string.backup_row_done,
                            java.text.DateFormat.getDateInstance(java.text.DateFormat.MEDIUM).format(new java.util.Date(bs.time)),
                            (int) (bs.total() / (1024 * 1024)))
                    : getString(R.string.backup_row_pending));
        }

        // App store (mod app-host): shown when the watch answers 07F4 with its memory.
        com.example.dialsender.ble.FoggApps.Memory apps = sessionReady ? bleManager.getAppStoreMemory() : null;
        int appsVis = apps != null ? View.VISIBLE : View.GONE;
        if (rowAppStore != null) rowAppStore.setVisibility(appsVis);
        if (dividerAppStore != null) dividerAppStore.setVisibility(appsVis);
        if (apps != null && txtAppStoreSub != null) {
            txtAppStoreSub.setText(getString(R.string.apps_row_sub, (int) apps.apps, (int) (apps.free() / 1024)));
        }

        // The watch's own dials (mod dial-slots): shown when the watch answers 07F7.
        com.example.dialsender.ble.WatchDials.Info wd = sessionReady ? bleManager.getWatchDials() : null;
        int wdVis = wd != null ? View.VISIBLE : View.GONE;
        if (rowWatchDials != null) rowWatchDials.setVisibility(wdVis);
        if (dividerWatchDials != null) dividerWatchDials.setVisibility(wdVis);
        if (wd != null && txtWatchDialsSub != null) {
            txtWatchDialsSub.setText(wd.on() ? getString(R.string.dials_row_on, wd.count) : getString(R.string.dials_row_off));
        }

        // Cards beside the watch face (mod cards): shown when the watch answers 07F5.
        com.example.dialsender.ble.WatchCards.State cards = sessionReady ? bleManager.getWatchCards() : null;
        int cardsVis = cards != null ? View.VISIBLE : View.GONE;
        if (rowCards != null) rowCards.setVisibility(cardsVis);
        if (dividerCards != null) dividerCards.setVisibility(cardsVis);
        if (cards != null && txtCardsSub != null) {
            txtCardsSub.setText(getResources().getQuantityString(R.plurals.cards_row_sub, cards.shown, cards.shown));
        }
        com.example.dialsender.ble.WatchMenu.State menu = sessionReady ? bleManager.getWatchMenu() : null;
        int menuVis = menu != null ? View.VISIBLE : View.GONE;
        if (rowMenu != null) rowMenu.setVisibility(menuVis);
        if (dividerMenu != null) dividerMenu.setVisibility(menuVis);
        if (menu != null && txtMenuSub != null) {
            txtMenuSub.setText(getString(menu.saved ? R.string.menu_row_sub_saved : R.string.menu_row_sub_builtin,
                    menu.items.size()));
        }
    }

    private void checkNotificationListenerAccess() {
        androidx.core.app.NotificationManagerCompat nmc = androidx.core.app.NotificationManagerCompat.from(requireContext());
        boolean granted = nmc.getEnabledListenerPackages(requireContext()).contains(requireContext().getPackageName());
        if (!granted) {
            new androidx.appcompat.app.AlertDialog.Builder(requireContext())
                    .setTitle(getString(R.string.device_notif_disabled_title))
                    .setMessage(getString(R.string.device_notif_disabled_msg))
                    .setPositiveButton(getString(R.string.go_to_settings), (d, w) ->
                            startActivity(new Intent(android.provider.Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)))
                    .setNegativeButton(getString(R.string.ignore), null)
                    .show();
        }
    }

    @Override
    public void onPause() {
        super.onPause();
        // Stay subscribed while paused so connection callbacks still land; the
        // subscription is dropped in onDestroyView.
    }

    @Override
    public void onDestroyView() {
        super.onDestroyView();
        bleManager.removeListener(this);
    }

    /**
     * handleConnect() returns early to ask for permissions; without this the
     * user had to find and press "Conectar" a second time, with no hint why.
     */
    @Override
    public void onRequestPermissionsResult(int requestCode, @NonNull String[] permissions,
            @NonNull int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);

        if (requestCode == REQ_CALL_PERMISSIONS) {
            WatchCallController calls = bleManager.getCallController();
            if (calls.hasPermissions()) {
                requireContext().getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE)
                        .edit().putBoolean(WatchCallController.PREF_CALL_CONTROL, true).apply();
                calls.refresh();
            } else {
                Toast.makeText(requireContext(), R.string.call_control_needs_permission,
                        Toast.LENGTH_LONG).show();
            }
            renderCallControl();
            return;
        }

        if (requestCode != 1)
            return;
        boolean granted = grantResults.length > 0;
        for (int r : grantResults)
            granted &= r == PackageManager.PERMISSION_GRANTED;
        if (granted)
            handleConnect();
        else
            Toast.makeText(requireContext(), R.string.enable_bt, Toast.LENGTH_SHORT).show();
    }

    // ========== BleStateListener callbacks ==========

    @Override
    public void onConnectionStateChange(boolean connected, boolean sessionReady) {
        if (!isAdded())
            return;
        requireActivity().runOnUiThread(this::syncConnectionUi);
        // setupMonitoring() runs while the watch is still connecting, so its
        // one-shot read never fires on a cold start and the rows keep showing
        // phone-side values. Ask again as soon as the session is up.
        if (sessionReady) {
            bleManager.readAllMonitoring();
            bleManager.readReminders();
        }
    }

    @Override
    public void onHealthDataReceived(String keyName, byte[] payload) {
        // Health data will be handled elsewhere or logged
    }

    @Override
    public void onHealthSyncComplete() {
        // Health sync completion handled in StatusFragment
    }

    @Override
    public void onTransferProgress(int percent, long bytesTransferred, long totalBytes) {
        if (isAgpsTransferActive && activeProgressDialog != null && activeProgressBar != null) {
            activeProgressBar.setProgress(percent);
            activeProgressDialog.setMessage(getString(R.string.device_file_progress, percent, bytesTransferred / 1024, totalBytes / 1024));
        }
    }

    @Override
    public void onTransferComplete() {
        if (isAgpsTransferActive) {
            isAgpsTransferActive = false;
            if (activeProgressDialog != null) {
                activeProgressDialog.dismiss();
            }
            Toast.makeText(requireContext(), getString(R.string.device_file_ok, activeTransferTitle), Toast.LENGTH_SHORT).show();
            bleManager.readWatchSettings();
        }
    }

    @Override
    public void onTransferFailed(String reason) {
        if (isAgpsTransferActive) {
            isAgpsTransferActive = false;
            if (activeProgressDialog != null) {
                activeProgressDialog.dismiss();
            }
            Toast.makeText(requireContext(), getString(R.string.device_file_error, activeTransferTitle, reason), Toast.LENGTH_LONG).show();
        }
    }

    /**
     * The peer cannot speak the watch protocol. Say so explicitly and point at
     * the GATT dump BleManager just wrote: the old behaviour was to drop
     * silently back to "disconnected", which reads as a bug in the app rather
     * than as unsupported hardware.
     */
    @Override
    public void onDeviceIncompatible(String deviceName, String reason) {
        if (!isAdded())
            return;
        int bodyRes;
        if (BleManager.REASON_NO_CHARACTERISTICS.equals(reason))
            bodyRes = R.string.incompatible_no_characteristics;
        else if (BleManager.REASON_NO_CCCD.equals(reason))
            bodyRes = R.string.incompatible_no_cccd;
        else
            bodyRes = R.string.incompatible_no_service;

        String body = getString(bodyRes, deviceName)
                + "\n\n" + getString(R.string.incompatible_dump_hint);

        new AlertDialog.Builder(requireContext())
                .setTitle(R.string.incompatible_title)
                .setMessage(body)
                .setPositiveButton(R.string.incompatible_open_devtools, (d, w) ->
                        startActivity(new android.content.Intent(requireContext(),
                                com.example.dialsender.DeveloperToolsActivity.class)))
                .setNegativeButton(android.R.string.ok, null)
                .show();
    }

    @Override
    public void onLogUpdated() {
        // BLE log now lives in the hidden developer tools (Yo → version taps)
    }

    // ========== Connection ==========

    private void handleConnect() {
        if (bluetoothAdapter == null || !bluetoothAdapter.isEnabled()) {
            Toast.makeText(requireContext(), R.string.enable_bt, Toast.LENGTH_SHORT).show();
            return;
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            if (ContextCompat.checkSelfPermission(requireContext(),
                    Manifest.permission.BLUETOOTH_SCAN) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(
                        new String[] { Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT }, 1);
                return;
            }
        } else {
            if (ContextCompat.checkSelfPermission(requireContext(),
                    Manifest.permission.ACCESS_FINE_LOCATION) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[] { Manifest.permission.ACCESS_FINE_LOCATION }, 1);
                return;
            }
        }

        // Devices the phone already knows about: an active GATT link first, then
        // the bonded list (the watch stops advertising once it is bonded, so a
        // scan alone would find nothing).
        //
        // Both lists are full of things that are not watches — headphones,
        // speakers, car kits — so every candidate goes through WatchFilter,
        // exactly like the original app checks its product-name list before
        // offering a device for binding. Without this, a pair of BLE headphones
        // with an open GATT link was picked as the single candidate and the app
        // tried to talk the watch protocol to them.
        if (bluetoothManager != null && hasConnectPermission()) {
            // Only a watch we have actually completed a session with skips the
            // picker. Without the "verified" flag a single bad tap would bind
            // the app to the wrong device forever.
            String lastAddress = bleManager.getVerifiedDeviceAddress();
            if (lastAddress != null) {
                for (BluetoothDevice d : bluetoothAdapter.getBondedDevices()) {
                    if (lastAddress.equalsIgnoreCase(d.getAddress())) {
                        txtStatus.setText(R.string.connecting);
                        bleManager.connect(d);
                        return;
                    }
                }
            }

            List<BluetoothDevice> candidates = new ArrayList<>();

            for (BluetoothDevice d : bluetoothManager.getConnectedDevices(BluetoothProfile.GATT)) {
                if (!WatchFilter.isExcluded(d) && !containsDevice(candidates, d)) {
                    candidates.add(d);
                }
            }

            if (candidates.isEmpty()) {
                for (BluetoothDevice d : bluetoothAdapter.getBondedDevices()) {
                    if (!WatchFilter.isExcluded(d) && !containsDevice(candidates, d)) {
                        candidates.add(d);
                    }
                }
            }

            rankKnownFirst(candidates);

            if (candidates.size() == 1) {
                txtStatus.setText(R.string.connecting);
                bleManager.connect(candidates.get(0));
                return;
            } else if (candidates.size() > 1) {
                showDevicePicker(candidates);
                return;
            }
        }

        startWatchScan();
    }

    /** Recognised watches float to the top of the picker. */
    private void rankKnownFirst(List<BluetoothDevice> devices) {
        final Context ctx = requireContext();
        java.util.Collections.sort(devices, (a, b) -> {
            boolean ka = WatchFilter.isKnownWatch(ctx, a);
            boolean kb = WatchFilter.isKnownWatch(ctx, b);
            if (ka == kb)
                return 0;
            return ka ? -1 : 1;
        });
    }

    private boolean hasConnectPermission() {
        return Build.VERSION.SDK_INT < Build.VERSION_CODES.S
                || ContextCompat.checkSelfPermission(requireContext(),
                        Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED;
    }

    private static boolean containsDevice(List<BluetoothDevice> list, BluetoothDevice device) {
        for (BluetoothDevice d : list) {
            if (d.getAddress().equals(device.getAddress()))
                return true;
        }
        return false;
    }

    private String describeDevice(BluetoothDevice d) {
        String fallback = getString(R.string.unknown_device);
        String name = hasConnectPermission() ? WatchFilter.displayName(d, fallback) : fallback;
        String label = name + " (" + d.getAddress() + ")";
        if (WatchFilter.isKnownWatch(requireContext(), d))
            label = "⌚ " + label;
        return label;
    }

    private void showDevicePicker(List<BluetoothDevice> devices) {
        String[] names = new String[devices.size()];
        for (int i = 0; i < devices.size(); i++) {
            names[i] = describeDevice(devices.get(i));
        }
        new AlertDialog.Builder(requireContext())
                .setTitle(R.string.select_watch)
                .setItems(names, (dialog, which) -> {
                    txtStatus.setText(R.string.connecting);
                    bleManager.connect(devices.get(which));
                })
                .show();
    }

    /**
     * Scans for advertising watches. Results are split into compatible devices
     * (shown by default) and everything else, which is only offered behind an
     * explicit "show all" so an unlisted model is still reachable.
     */
    private void startWatchScan() {
        final android.bluetooth.le.BluetoothLeScanner scanner = bluetoothAdapter.getBluetoothLeScanner();
        if (scanner == null) {
            Toast.makeText(requireContext(), R.string.no_ble_found, Toast.LENGTH_SHORT).show();
            return;
        }

        btnConnect.setText(R.string.scanning);
        btnConnect.setEnabled(false);

        final List<BluetoothDevice> compatible = new ArrayList<>();
        final List<BluetoothDevice> others = new ArrayList<>();

        // A bonded watch stops advertising, so it can never show up in the scan.
        // Seed the fallback list with the bonded devices we filtered out, so an
        // unlisted model is still reachable through "show all".
        if (hasConnectPermission()) {
            for (BluetoothDevice d : bluetoothAdapter.getBondedDevices()) {
                if (!WatchFilter.isExcluded(d) && !containsDevice(compatible, d))
                    compatible.add(d);
            }
        }

        final android.bluetooth.le.ScanCallback scanCallback = new android.bluetooth.le.ScanCallback() {
            @Override
            public void onScanResult(int callbackType, android.bluetooth.le.ScanResult result) {
                if (result == null || result.getDevice() == null || !isAdded())
                    return;
                BluetoothDevice device = result.getDevice();
                if (WatchFilter.isCandidate(requireContext(), result)) {
                    if (!containsDevice(compatible, device))
                        compatible.add(device);
                } else if (!containsDevice(others, device)) {
                    others.add(device);
                }
            }

            @Override
            public void onScanFailed(int errorCode) {
                if (!isAdded())
                    return;
                Toast.makeText(requireContext(),
                        getString(R.string.scan_failed, errorCode), Toast.LENGTH_SHORT).show();
            }
        };

        try {
            android.bluetooth.le.ScanSettings settings = new android.bluetooth.le.ScanSettings.Builder()
                    .setScanMode(android.bluetooth.le.ScanSettings.SCAN_MODE_LOW_LATENCY)
                    .build();
            scanner.startScan(null, settings, scanCallback);
        } catch (Exception e) {
            btnConnect.setText(R.string.scan_connect);
            btnConnect.setEnabled(true);
            Toast.makeText(requireContext(), R.string.no_ble_found, Toast.LENGTH_SHORT).show();
            return;
        }

        // Same 10s window the original app uses for its bind screen.
        handler.postDelayed(() -> {
            try {
                scanner.stopScan(scanCallback);
            } catch (Exception ignored) {
            }
            if (!isAdded())
                return;
            btnConnect.setText(R.string.scan_connect);
            btnConnect.setEnabled(true);

            rankKnownFirst(compatible);

            if (!compatible.isEmpty()) {
                if (compatible.size() == 1) {
                    txtStatus.setText(R.string.connecting);
                    bleManager.connect(compatible.get(0));
                } else {
                    showDevicePicker(compatible);
                }
            } else if (!others.isEmpty()) {
                new AlertDialog.Builder(requireContext())
                        .setTitle(R.string.no_compatible_found_title)
                        .setMessage(getString(R.string.no_compatible_found_msg, others.size()))
                        .setPositiveButton(R.string.show_all_devices, (d, w) -> showDevicePicker(others))
                        .setNegativeButton(R.string.cancel, null)
                        .show();
            } else {
                Toast.makeText(requireContext(), R.string.no_ble_found, Toast.LENGTH_SHORT).show();
            }
        }, 10000);
    }

    private void startAgpsSync() {
        int agpsType = requireContext().getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE).getInt("device_info_agps_type", AgpsFile.TYPE_6228);
        String agpsUrl = AgpsFile.url(agpsType);
        if (agpsUrl == null) {
            Toast.makeText(requireContext(), getString(R.string.device_agps_unsupported, agpsType), Toast.LENGTH_LONG).show();
            return;
        }
        sendFile(getString(R.string.dev_agps), () -> download(agpsUrl), f -> {
            if (f.length > AgpsFile.MAX_SIZE || (agpsType == AgpsFile.TYPE_6228
                    && AgpsFile.validUntil(f, System.currentTimeMillis() / 1000) == 0)) {
                throw new Exception(getString(R.string.device_agps_bad_file));
            }
        }, 0x02);
    }

    private interface Source {
        byte[] get() throws Exception;
    }

    private interface Check {
        void run(byte[] file) throws Exception;
    }

    /** Fetch a file, refuse it if it would not work, and send it under the 0x07xx key. */
    private void sendFile(String title, Source source, Check check, int key) {
        if (!bleManager.isSessionReady()) {
            Toast.makeText(requireContext(), getString(R.string.device_not_connected), Toast.LENGTH_SHORT).show();
            return;
        }
        android.widget.ProgressBar progressBar = new android.widget.ProgressBar(requireContext(), null, android.R.attr.progressBarStyleHorizontal);
        progressBar.setIndeterminate(true);
        progressBar.setKeepScreenOn(true);
        int padding = (int) (16 * getResources().getDisplayMetrics().density);
        progressBar.setPadding(padding, padding, padding, padding);
        AlertDialog progressDialog = new AlertDialog.Builder(requireContext())
                .setTitle(title)
                .setMessage(getString(R.string.device_file_preparing))
                .setCancelable(false)
                .setView(progressBar)
                .create();
        progressDialog.show();

        new Thread(() -> {
            try {
                byte[] file = source.get();
                check.run(file);
                handler.post(() -> {
                    if (!isAdded()) return;
                    progressDialog.setMessage(getString(R.string.device_file_sending));
                    progressBar.setIndeterminate(false);
                    progressBar.setMax(100);
                    isAgpsTransferActive = true;
                    activeTransferTitle = title;
                    activeProgressDialog = progressDialog;
                    activeProgressBar = progressBar;
                    if (key == 0x02) bleManager.sendAgpsPosition();
                    bleManager.startFileTransfer(file, (byte) key);
                });
            } catch (Exception e) {
                handler.post(() -> {
                    progressDialog.dismiss();
                    if (isAdded())
                        Toast.makeText(requireContext(), getString(R.string.device_file_error, title, e.getMessage()), Toast.LENGTH_LONG).show();
                });
            }
        }).start();
    }

    private static byte[] download(String url) throws Exception {
        java.net.HttpURLConnection conn = (java.net.HttpURLConnection) new java.net.URL(url).openConnection();
        conn.setConnectTimeout(10000);
        conn.setReadTimeout(20000);
        if (conn.getResponseCode() != java.net.HttpURLConnection.HTTP_OK)
            throw new Exception("HTTP " + conn.getResponseCode());
        try (java.io.InputStream in = conn.getInputStream()) {
            return readAll(in);
        }
    }

    private static byte[] readAll(java.io.InputStream in) throws Exception {
        java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
        byte[] buf = new byte[8192];
        for (int n; (n = in.read(buf)) > 0; ) {
            out.write(buf, 0, n);
            if (out.size() > 16 << 20) throw new Exception("> 16 MB");
        }
        return out.toByteArray();
    }

    // ---------------------------------------------------------------- packs

    private String packName(int key) {
        return getString(key == WatchPack.GPS ? R.string.pack_gps : key == WatchPack.UI ? R.string.pack_ui : R.string.pack_font);
    }

    private final androidx.activity.result.ActivityResultLauncher<String> askSms = registerForActivityResult(
            new androidx.activity.result.contract.ActivityResultContracts.RequestPermission(), granted -> {
                if (!granted && isAdded())
                    Toast.makeText(requireContext(), R.string.sms_replies_need_permission, Toast.LENGTH_LONG).show();
            });

    /** What the watch wrote about itself, newest last. */
    private void showWatchLog() {
        String log = requireContext().getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE)
                .getString(BleManager.PREF_WATCH_LOG, "");
        android.widget.TextView t = new android.widget.TextView(requireContext());
        t.setText(log.isEmpty() ? getString(R.string.watch_log_empty) : log);
        t.setTypeface(android.graphics.Typeface.MONOSPACE);
        t.setTextIsSelectable(true);
        t.setTextSize(11);
        int pad = (int) (16 * getResources().getDisplayMetrics().density);
        t.setPadding(pad, pad / 2, pad, 0);
        android.widget.ScrollView sv = new android.widget.ScrollView(requireContext());
        sv.addView(t);
        sv.post(() -> sv.fullScroll(View.FOCUS_DOWN));
        new AlertDialog.Builder(requireContext())
                .setTitle(R.string.watch_log_title)
                .setMessage(R.string.watch_log_explain)
                .setView(sv)
                .setPositiveButton(android.R.string.ok, null)
                .show();
    }

    /** Up to five replies, one per line. */
    private void editSmsReplies() {
        android.widget.EditText e = new android.widget.EditText(requireContext());
        e.setText(String.join("\n", com.example.dialsender.ble.SmsReplies.load(requireContext())));
        e.setMinLines(5);
        e.setHint(R.string.sms_replies_hint);
        int pad = (int) (20 * getResources().getDisplayMetrics().density);
        android.widget.FrameLayout box = new android.widget.FrameLayout(requireContext());
        box.setPadding(pad, pad / 2, pad, 0);
        box.addView(e);
        new AlertDialog.Builder(requireContext())
                .setTitle(R.string.sms_replies_title)
                .setMessage(R.string.sms_replies_explain)
                .setView(box)
                .setPositiveButton(R.string.save, (d, w) -> {
                    java.util.List<String> l = new java.util.ArrayList<>();
                    for (String x : e.getText().toString().split("\n"))
                        if (!x.trim().isEmpty() && l.size() < com.example.dialsender.ble.SmsReplies.MAX) l.add(x.trim());
                    com.example.dialsender.ble.SmsReplies.save(requireContext(), l);
                    bleManager.sendSmsReplies();
                    if (!l.isEmpty() && androidx.core.content.ContextCompat.checkSelfPermission(requireContext(),
                            android.Manifest.permission.SEND_SMS) != android.content.pm.PackageManager.PERMISSION_GRANTED)
                        askSms.launch(android.Manifest.permission.SEND_SMS);
                })
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    /** What the maker publishes for this watch, plus sending one from a file. */
    private void showPacks() {
        if (!bleManager.isSessionReady()) {
            Toast.makeText(requireContext(), getString(R.string.device_not_connected), Toast.LENGTH_SHORT).show();
            return;
        }
        android.content.SharedPreferences p = requireContext().getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);
        String fw = p.getString("firmware_version", "0.0.0").replaceFirst("^[vV]", "");
        AlertDialog wait = new AlertDialog.Builder(requireContext()).setMessage(R.string.pack_checking).create();
        wait.show();
        new Thread(() -> {
            java.util.List<WatchPack.Published> found = null;
            try {
                found = WatchPack.published(p.getString("device_info_name", ""), p.getString("device_info_firmware_flag", ""), fw);
            } catch (Exception ignored) {
            }
            java.util.List<WatchPack.Published> packs = found;
            handler.post(() -> {
                wait.dismiss();
                if (isAdded()) choosePack(packs, p.getString("gps_firmware_version", ""));
            });
        }).start();
    }

    private void choosePack(java.util.List<WatchPack.Published> packs, String gpsInstalled) {
        java.util.List<String> items = new java.util.ArrayList<>();
        if (packs != null) {
            for (WatchPack.Published q : packs) {
                String line = getString(R.string.pack_item, packName(q.key), q.version, q.size / 1024);
                if (q.key == WatchPack.GPS && !gpsInstalled.isEmpty())
                    line += "\n" + getString(R.string.pack_installed, gpsInstalled);
                items.add(line);
            }
        }
        int online = items.size();
        for (int key : new int[] { WatchPack.GPS, WatchPack.FONT, WatchPack.UI })
            items.add(getString(R.string.pack_from_file, packName(key)));
        new AlertDialog.Builder(requireContext())
                .setTitle(packs == null ? R.string.pack_offline : online == 0 ? R.string.pack_none : R.string.dev_packs)
                .setItems(items.toArray(new String[0]), (d, which) -> {
                    if (which < online) {
                        WatchPack.Published q = packs.get(which);
                        confirmPack(q.key, () -> download(q.url));
                    } else {
                        pickedPackKey = new int[] { WatchPack.GPS, WatchPack.FONT, WatchPack.UI }[which - online];
                        pickPack.launch(new String[] { "*/*" });
                    }
                })
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    private int pickedPackKey = 0;
    private final androidx.activity.result.ActivityResultLauncher<String[]> pickPack = registerForActivityResult(
            new androidx.activity.result.contract.ActivityResultContracts.OpenDocument(), uri -> {
                if (uri == null || pickedPackKey == 0) return;
                android.content.ContentResolver cr = requireContext().getContentResolver();
                confirmPack(pickedPackKey, () -> {
                    try (java.io.InputStream in = cr.openInputStream(uri)) {
                        return readAll(in);
                    }
                });
            });

    private void confirmPack(int key, Source source) {
        new AlertDialog.Builder(requireContext())
                .setTitle(packName(key))
                .setMessage(key == WatchPack.GPS ? R.string.pack_warn_gps : key == WatchPack.UI ? R.string.pack_warn_ui : R.string.pack_warn_font)
                .setPositiveButton(R.string.pack_send, (d, w) -> sendFile(packName(key), source, f -> {
                    WatchPack.Problem bad = WatchPack.problem(key, f);
                    if (bad != null)
                        throw new Exception(getString(bad == WatchPack.Problem.TOO_BIG ? R.string.transfer_too_big
                                : bad == WatchPack.Problem.OTHER_BUILD ? R.string.pack_other_build : R.string.pack_not_a_pack));
                }, key))
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    // ---------------------------------------------------------------- firmware (RCSP)

    private boolean firmwareRepair;
    private static com.example.dialsender.ble.FirmwareUpdater runningUpdate;

    /** The model this watch says it is (device information), or the Thunder's when unknown. */
    private String watchProduct() {
        String f = requireContext().getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE)
                .getString("device_info_firmware_flag", "");
        int sep = f.indexOf("<>");
        if (sep >= 0) f = f.substring(0, sep);
        return f.isEmpty() ? com.example.dialsender.ble.UfwFile.THUNDER : f;
    }

    private void askFirmware(boolean repair) {
        if (runningUpdate != null) return;
        if (!repair && bleManager.getLastDeviceAddress() == null) {
            Toast.makeText(requireContext(), R.string.fw_not_connected, Toast.LENGTH_LONG).show();
            return;
        }
        int batt = requireContext().getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE).getInt("battery_level", -1);
        String message = repair ? getString(R.string.fw_repair_explain)
                : getString(R.string.fw_explain, batt < 0 ? "?" : batt + " %");
        new AlertDialog.Builder(requireContext())
                .setTitle(repair ? R.string.fw_repair_title : R.string.fw_title)
                .setMessage(message)
                .setPositiveButton(R.string.fw_pick, (d, w) -> {
                    firmwareRepair = repair;
                    pickFirmware.launch(new String[] { "*/*" });
                })
                .setNeutralButton(R.string.fw_download_original, (d, w) -> {
                    firmwareRepair = repair;
                    askDownloadOriginal();
                })
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    // ---- Migration to Fogg: the user's original firmware + a published patch (ble/FoggPatch) ----

    /** Last time the published patch index was checked (once every 6 h while the app runs). */
    private static long foggPatchesChecked;

    /** The Fogg row's subtitle: the version on the watch and, if there is one, the update. */
    private String foggSubtitle(WatchCustomCaps.Caps caps, java.util.List<com.example.dialsender.ble.FoggPatches.Entry> patches) {
        if (caps == null) {
            return patches.isEmpty() ? getString(R.string.fogg_fw_unsupported)
                    : getString(R.string.fogg_fw_available, patches.size());
        }
        if (caps.isDevBuild()) return getString(R.string.fogg_fw_dev);
        String have = caps.foggVersion();
        com.example.dialsender.ble.FoggPatches.Entry next = have == null ? newest(patches)
                : com.example.dialsender.ble.FoggPatches.forVariant(patches, caps.foggVariant);
        boolean update = next != null && !next.foggVersion.isEmpty()
                && com.example.dialsender.ble.FoggPatches.compareVersions(next.foggVersion, have == null ? "" : have) > 0;
        String now = have == null ? getString(R.string.fogg_fw_installed) : getString(R.string.fogg_fw_installed_version, have);
        return update ? getString(R.string.fogg_fw_update_available, now, next.foggVersion) : now;
    }

    private static com.example.dialsender.ble.FoggPatches.Entry newest(java.util.List<com.example.dialsender.ble.FoggPatches.Entry> l) {
        com.example.dialsender.ble.FoggPatches.Entry best = null;
        for (com.example.dialsender.ble.FoggPatches.Entry e : l) {
            if (best == null || com.example.dialsender.ble.FoggPatches.compareVersions(e.foggVersion, best.foggVersion) > 0) best = e;
        }
        return best;
    }

    /** Checks the published patches in the background now and then; redraws the row if they changed. */
    private void refreshFoggPatches() {
        long now = System.currentTimeMillis();
        // GitHub Pages caches for 10 min (max-age=600): checking more often finds nothing new.
        if (now - foggPatchesChecked < 10 * 60_000L) return;
        foggPatchesChecked = now;
        android.content.Context app = requireContext().getApplicationContext();
        new Thread(() -> {
            if (com.example.dialsender.ble.FoggPatches.refresh(app, null)) {
                handler.post(() -> {
                    if (isAdded()) syncConnectionUi();
                });
            }
        }).start();
    }

    private void askFoggFirmware() {
        if (runningUpdate != null) return;
        AlertDialog wait = new AlertDialog.Builder(requireContext())
                .setTitle(R.string.fogg_fw_title)
                .setMessage(R.string.fogg_fw_checking)
                .setCancelable(false)
                .create();
        wait.show();
        android.content.Context app = requireContext().getApplicationContext();
        new Thread(() -> {
            StringBuilder why = new StringBuilder();
            boolean fresh = com.example.dialsender.ble.FoggPatches.refresh(app, why);   // offline: the copies it has
            foggPatchesChecked = System.currentTimeMillis();
            handler.post(() -> {
                wait.dismiss();
                if (!isAdded()) return;
                if (!fresh) {
                    // Say so: the list then only has what the app carries and what it accepted before.
                    Toast.makeText(requireContext(), getString(R.string.fogg_fw_check_failed, why), Toast.LENGTH_LONG).show();
                }
                syncConnectionUi();
                chooseFoggFirmware();
            });
        }).start();
    }

    private void chooseFoggFirmware() {
        android.content.SharedPreferences sp = requireContext().getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);
        String flag = sp.getString("device_info_firmware_flag", "");
        String name = sp.getString("device_info_name", "");
        java.util.List<com.example.dialsender.ble.FoggPatches.Entry> list =
                com.example.dialsender.ble.FoggPatches.forFlag(requireContext(), flag);
        if (flag.isEmpty() || name.isEmpty() || list.isEmpty()) {
            new AlertDialog.Builder(requireContext())
                    .setTitle(R.string.fogg_fw_title)
                    .setMessage(flag.isEmpty() ? getString(R.string.fw_download_no_model)
                            : getString(R.string.fogg_fw_no_patch, name, flag))
                    .setPositiveButton(android.R.string.ok, null)
                    .show();
            return;
        }
        if (bleManager.getLastDeviceAddress() == null) {
            Toast.makeText(requireContext(), R.string.fw_not_connected, Toast.LENGTH_LONG).show();
            return;
        }
        String[] labels = new String[list.size()];
        for (int i = 0; i < labels.length; i++) {
            com.example.dialsender.ble.FoggPatches.Entry e = list.get(i);
            String langs = android.text.TextUtils.join(", ", e.languages);
            WatchCustomCaps.Caps caps = bleManager.getCustomCaps();
            boolean installed = caps != null && caps.foggVariant == e.variantCode
                    && e.foggVersion.equals(caps.foggVersion());
            labels[i] = e.foggVersion.isEmpty() ? getString(R.string.fogg_fw_variant, e.variant, langs)
                    : getString(installed ? R.string.fogg_fw_variant_installed : R.string.fogg_fw_variant_version,
                            e.variant, e.foggVersion, langs);
        }
        new AlertDialog.Builder(requireContext())
                .setTitle(R.string.fogg_fw_choose)
                .setItems(labels, (d, which) -> {
                    com.example.dialsender.ble.FoggPatches.Entry e = list.get(which);
                    Runnable go = () -> buildFogg(name, flag, e);
                    if (sp.getBoolean("vendor_fw_consent", false)) {
                        go.run();
                    } else {
                        new AlertDialog.Builder(requireContext())
                                .setTitle(R.string.fogg_fw_title)
                                .setMessage(getString(R.string.fw_download_consent, name, flag))
                                .setPositiveButton(R.string.fw_download_go, (d2, w2) -> {
                                    sp.edit().putBoolean("vendor_fw_consent", true).apply();
                                    go.run();
                                })
                                .setNegativeButton(R.string.cancel, null)
                                .show();
                    }
                })
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    /** The original (kept copy if it is the right one, else the manufacturer's), the patch, the checks. */
    private void buildFogg(String name, String flag, com.example.dialsender.ble.FoggPatches.Entry e) {
        AlertDialog wait = new AlertDialog.Builder(requireContext())
                .setTitle(R.string.fogg_fw_title)
                .setMessage(R.string.fogg_fw_preparing)
                .setCancelable(false)
                .create();
        wait.show();
        String product = watchProduct();
        java.io.File copy = originalCopy(flag);
        android.content.Context app = requireContext().getApplicationContext();
        new Thread(() -> {
            byte[] result = null;
            String error = null;
            try {
                byte[] oem = null;
                if (copy.isFile()) {
                    try (java.io.InputStream in = new java.io.FileInputStream(copy)) {
                        oem = readAll(in);
                    }
                    if (!com.example.dialsender.ble.FoggPatch.hex(com.example.dialsender.ble.FoggPatch.sha256(oem)).equals(e.oemSha256)) {
                        oem = null;
                    }
                }
                if (oem == null) {
                    com.example.dialsender.ble.VendorFirmware.Info info = com.example.dialsender.ble.VendorFirmware.latest(name, flag);
                    oem = com.example.dialsender.ble.VendorFirmware.download(info, null);
                    copy.getParentFile().mkdirs();
                    try (java.io.FileOutputStream out = new java.io.FileOutputStream(copy)) {
                        out.write(oem);
                    }
                    if (!com.example.dialsender.ble.FoggPatch.hex(com.example.dialsender.ble.FoggPatch.sha256(oem)).equals(e.oemSha256)) {
                        throw new IllegalArgumentException(app.getString(R.string.fogg_fw_other_version, info.version, e.oemVersion));
                    }
                }
                com.example.dialsender.ble.FoggPatch p = com.example.dialsender.ble.FoggPatch.parse(
                        com.example.dialsender.ble.FoggPatches.load(app, e));
                result = p.apply(oem);
            } catch (Exception ex) {
                error = vendorError(ex, name, flag);
            }
            byte[] f = result;
            String err = error;
            com.example.dialsender.ble.UfwFile u = f == null ? null : com.example.dialsender.ble.UfwFile.check(f, product);
            handler.post(() -> {
                wait.dismiss();
                if (!isAdded()) return;
                if (f == null || !u.ok()) {
                    new AlertDialog.Builder(requireContext())
                            .setTitle(R.string.fogg_fw_title)
                            .setMessage(getString(R.string.fogg_fw_failed, err != null ? err : firmwareProblem(u)))
                            .setPositiveButton(android.R.string.ok, null)
                            .show();
                    return;
                }
                firmwareRepair = false;
                new AlertDialog.Builder(requireContext())
                        .setTitle(R.string.fogg_fw_title)
                        .setMessage((e.foggVersion.isEmpty() ? "" : getString(R.string.fogg_fw_whats_new, e.foggVersion,
                                e.notes.isEmpty() ? "—" : e.notes))
                                + getString(R.string.fogg_fw_confirm, e.id,
                                com.example.dialsender.ble.FoggPatch.hex(com.example.dialsender.ble.FoggPatch.sha256(f)).substring(0, 16)))
                        .setPositiveButton(R.string.fw_install, (d, w) -> runFirmware(f))
                        .setNegativeButton(R.string.cancel, null)
                        .show();
            });
        }).start();
    }

    // ---- The original firmware from the manufacturer's server (ble/VendorFirmware) ----

    /** Kept copy of the last original firmware downloaded for this model: repair works offline. */
    private java.io.File originalCopy(String flag) {
        java.io.File dir = new java.io.File(requireContext().getFilesDir(), "oem_firmware");
        return new java.io.File(dir, flag.replaceAll("[^A-Za-z0-9_.-]", "_") + ".ufw");
    }

    private void askDownloadOriginal() {
        android.content.SharedPreferences sp = requireContext().getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);
        String name = sp.getString("device_info_name", "");
        String flag = sp.getString("device_info_firmware_flag", "");
        if (name.isEmpty() || flag.isEmpty()) {
            new AlertDialog.Builder(requireContext())
                    .setTitle(R.string.fw_download_original)
                    .setMessage(R.string.fw_download_no_model)
                    .setPositiveButton(android.R.string.ok, null)
                    .show();
            return;
        }
        if (sp.getBoolean("vendor_fw_consent", false)) {
            downloadOriginal(name, flag);
            return;
        }
        new AlertDialog.Builder(requireContext())
                .setTitle(R.string.fw_download_original)
                .setMessage(getString(R.string.fw_download_consent, name, flag))
                .setPositiveButton(R.string.fw_download_go, (d, w) -> {
                    sp.edit().putBoolean("vendor_fw_consent", true).apply();
                    downloadOriginal(name, flag);
                })
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    /** A failure of the manufacturer's server, in the user's language when it is a known case. */
    private String vendorError(Exception e, String name, String flag) {
        if (e instanceof com.example.dialsender.ble.VendorFirmware.Failure
                && ((com.example.dialsender.ble.VendorFirmware.Failure) e).noFirmware) {
            return getString(R.string.fw_download_none, name, flag);
        }
        return e.getMessage() == null ? "?" : e.getMessage();
    }

    /** The version the watch reported (0204), without "v"; "" if unknown. */
    private String watchFirmwareVersion() {
        String v = requireContext().getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE)
                .getString("firmware_version", "");
        v = v.replaceFirst("^[vV]", "").trim();
        return v.equals("0.0.0") ? "" : v;
    }

    /** First the server's latest version; on a stock watch that already runs it, ask before downloading. */
    private void downloadOriginal(String name, String flag) {
        AlertDialog wait = new AlertDialog.Builder(requireContext())
                .setTitle(R.string.fw_download_original)
                .setMessage(R.string.fw_download_asking)
                .setCancelable(false)
                .create();
        wait.show();
        boolean stock = bleManager.getCustomCaps() == null;
        String have = watchFirmwareVersion();
        new Thread(() -> {
            com.example.dialsender.ble.VendorFirmware.Info info = null;
            Exception error = null;
            try {
                info = com.example.dialsender.ble.VendorFirmware.latest(name, flag);
            } catch (Exception e) {
                error = e;
            }
            com.example.dialsender.ble.VendorFirmware.Info i = info;
            Exception err = error;
            handler.post(() -> {
                wait.dismiss();
                if (!isAdded()) return;
                if (i == null) {
                    // Offline, or nothing published: the copy kept from an earlier download, if any.
                    fetchOriginal(name, flag, null, vendorError(err, name, flag));
                } else if (!firmwareRepair && stock && !have.isEmpty() && have.equals(i.version.replaceFirst("^[vV]", ""))) {
                    new AlertDialog.Builder(requireContext())
                            .setTitle(R.string.fw_download_original)
                            .setMessage(getString(R.string.fw_download_up_to_date, have))
                            .setPositiveButton(android.R.string.ok, null)
                            .setNeutralButton(R.string.fw_download_anyway, (d, w) -> fetchOriginal(name, flag, i, null))
                            .show();
                } else {
                    fetchOriginal(name, flag, i, null);
                }
            });
        }).start();
    }

    /** Downloads {@code info} (or, when it is null, uses the kept copy) and offers to install it. */
    private void fetchOriginal(String name, String flag, com.example.dialsender.ble.VendorFirmware.Info info, String askError) {
        android.widget.ProgressBar bar = new android.widget.ProgressBar(requireContext(), null, android.R.attr.progressBarStyleHorizontal);
        bar.setIndeterminate(true);
        bar.setMax(100);
        int pad = (int) (16 * getResources().getDisplayMetrics().density);
        bar.setPadding(pad, pad, pad, pad);
        AlertDialog wait = new AlertDialog.Builder(requireContext())
                .setTitle(R.string.fw_download_original)
                .setMessage(info == null ? getString(R.string.fw_download_asking)
                        : getString(R.string.fw_download_progress, info.version, info.fileSize / 1024))
                .setView(bar)
                .setCancelable(false)
                .create();
        wait.show();
        String product = watchProduct();
        java.io.File copy = originalCopy(flag);
        new Thread(() -> {
            byte[] file = null;
            String label = null;
            String error = askError;
            try {
                if (info == null) throw new java.io.IOException(askError);
                bar.post(() -> bar.setIndeterminate(false));
                file = com.example.dialsender.ble.VendorFirmware.download(info,
                        (done, total) -> handler.post(() -> bar.setProgress((int) (done * 100 / Math.max(1, total)))));
                label = info.fileName + " (" + info.version + ")";
                copy.getParentFile().mkdirs();
                try (java.io.FileOutputStream out = new java.io.FileOutputStream(copy)) {
                    out.write(file);
                }
            } catch (Exception e) {
                if (error == null) error = vendorError(e, name, flag);
                file = null;
                if (copy.isFile()) {
                    try (java.io.InputStream in = new java.io.FileInputStream(copy)) {
                        file = readAll(in);
                        label = getString(R.string.fw_download_cached, copy.getName());
                    } catch (Exception ignored) {
                        file = null;
                    }
                }
            }
            byte[] f = file;
            String l = label;
            String err = error;
            com.example.dialsender.ble.UfwFile u = f == null ? null : com.example.dialsender.ble.UfwFile.check(f, product);
            handler.post(() -> {
                wait.dismiss();
                if (!isAdded()) return;
                if (f == null) {
                    new AlertDialog.Builder(requireContext())
                            .setTitle(R.string.fw_download_original)
                            .setMessage(getString(R.string.fw_download_failed, err == null ? "?" : err))
                            .setPositiveButton(android.R.string.ok, null)
                            .show();
                    return;
                }
                confirmFirmware(f, u, l, product);
            });
        }).start();
    }

    @Override
    public void onViewCreated(@NonNull View view, @Nullable Bundle savedInstanceState) {
        super.onViewCreated(view, savedInstanceState);
        openSharedFirmware();
    }

    /**
     * A firmware shared to Fogg (OpenFileActivity, copied to the cache): the same check and confirmation
     * as a firmware picked here. Never a repair: that one is chosen from its own button.
     */
    private void openSharedFirmware() {
        Bundle a = getArguments();
        String path = a == null ? null : a.getString(com.example.dialsender.OpenFileActivity.EXTRA_PATH);
        if (path == null) return;
        a.remove(com.example.dialsender.OpenFileActivity.EXTRA_PATH);
        String name = a.getString(com.example.dialsender.OpenFileActivity.EXTRA_NAME, "");
        String product = watchProduct();
        firmwareRepair = false;
        AlertDialog wait = new AlertDialog.Builder(requireContext()).setMessage(R.string.fw_checking).setCancelable(false).create();
        wait.show();
        new Thread(() -> {
            byte[] raw = null;
            try (java.io.InputStream in = new java.io.FileInputStream(path)) {
                raw = readAll(in);
            } catch (Exception ignored) {
            }
            com.example.dialsender.ble.UfwFile u = com.example.dialsender.ble.UfwFile.check(raw, product);
            byte[] file = raw;
            handler.post(() -> {
                wait.dismiss();
                if (isAdded()) confirmFirmware(file, u, name, product);
            });
        }).start();
    }

    private final androidx.activity.result.ActivityResultLauncher<String[]> pickFirmware = registerForActivityResult(
            new androidx.activity.result.contract.ActivityResultContracts.OpenDocument(), uri -> {
                if (uri == null || !isAdded()) return;
                android.content.ContentResolver cr = requireContext().getContentResolver();
                String name = uri.getLastPathSegment() == null ? "" : uri.getLastPathSegment();
                String product = watchProduct();
                AlertDialog wait = new AlertDialog.Builder(requireContext()).setMessage(R.string.fw_checking).setCancelable(false).create();
                wait.show();
                new Thread(() -> {
                    byte[] raw = null;
                    try (java.io.InputStream in = cr.openInputStream(uri)) {
                        raw = readAll(in);
                    } catch (Exception ignored) {
                    }
                    com.example.dialsender.ble.UfwFile u = com.example.dialsender.ble.UfwFile.check(raw, product);
                    byte[] file = raw;
                    handler.post(() -> {
                        wait.dismiss();
                        if (isAdded()) confirmFirmware(file, u, name, product);
                    });
                }).start();
            });

    private String firmwareProblem(com.example.dialsender.ble.UfwFile u) {
        switch (u.problem) {
            case com.example.dialsender.ble.UfwFile.BAD_HEADER: return getString(R.string.fw_bad_header);
            case com.example.dialsender.ble.UfwFile.BAD_LIST: return getString(R.string.fw_bad_list);
            case com.example.dialsender.ble.UfwFile.NOT_THIS_CHIP: return getString(R.string.fw_bad_chip, u.detail);
            case com.example.dialsender.ble.UfwFile.BAD_SIZE: return getString(R.string.fw_bad_size);
            case com.example.dialsender.ble.UfwFile.BAD_MEMBER: return getString(R.string.fw_bad_member, u.detail);
            case com.example.dialsender.ble.UfwFile.MISSING: return getString(R.string.fw_bad_missing, u.detail);
            case com.example.dialsender.ble.UfwFile.NOT_THIS_KEY: return getString(R.string.fw_bad_key);
            case com.example.dialsender.ble.UfwFile.BAD_APP: return getString(R.string.fw_bad_app);
            case com.example.dialsender.ble.UfwFile.NOT_THIS_WATCH: return getString(R.string.fw_bad_watch, u.detail);
            default: return getString(R.string.fw_bad_short);
        }
    }

    private void confirmFirmware(byte[] file, com.example.dialsender.ble.UfwFile u, String name, String product) {
        if (!u.ok()) {
            new AlertDialog.Builder(requireContext())
                    .setTitle(R.string.fw_title)
                    .setMessage(getString(R.string.fw_bad, firmwareProblem(u)))
                    .setPositiveButton(android.R.string.ok, null)
                    .show();
            return;
        }
        new AlertDialog.Builder(requireContext())
                .setTitle(firmwareRepair ? R.string.fw_repair_title : R.string.fw_title)
                .setMessage(getString(R.string.fw_valid, product, name, file.length / 1024, u.appLength / 1024))
                .setPositiveButton(R.string.fw_install, (d, w) -> runFirmware(file))
                .setNegativeButton(R.string.cancel, null)
                .show();
    }

    private void runFirmware(byte[] file) {
        String address = bleManager.getLastDeviceAddress();
        boolean repair = firmwareRepair;
        android.widget.ProgressBar bar = new android.widget.ProgressBar(requireContext(), null, android.R.attr.progressBarStyleHorizontal);
        bar.setIndeterminate(true);
        bar.setMax(100);
        bar.setKeepScreenOn(true);
        int pad = (int) (16 * getResources().getDisplayMetrics().density);
        bar.setPadding(pad, pad, pad, pad);
        AlertDialog dialog = new AlertDialog.Builder(requireContext())
                .setTitle(repair ? R.string.fw_repair_title : R.string.fw_title)
                .setMessage(getString(R.string.fw_connecting))
                .setView(bar)
                .setCancelable(false)
                .create();
        dialog.show();
        Context app = requireContext().getApplicationContext();
        // The watch's own connection lets go: once the watch restarts into its loader, the usual
        // reconnection would find a device without the watch protocol and forget the watch.
        bleManager.disconnect();
        runningUpdate = new com.example.dialsender.ble.FirmwareUpdater(app, file, new com.example.dialsender.ble.FirmwareUpdater.Listener() {
            @Override
            public void stage(int stage, long done, long total) {
                if (stage == com.example.dialsender.ble.JlOta.STAGE_AUTH) {
                    bar.setIndeterminate(true);
                    dialog.setMessage(app.getString(R.string.fw_connecting));
                    return;
                }
                int pct = total > 0 ? (int) Math.min(100, done * 100 / total) : 0;
                bar.setIndeterminate(total <= 0);
                bar.setProgress(pct);
                dialog.setMessage(app.getString(stage == com.example.dialsender.ble.JlOta.STAGE_LOADER ? R.string.fw_loader : R.string.fw_firmware, pct));
            }

            @Override
            public void searching() {
                bar.setIndeterminate(true);
                dialog.setMessage(app.getString(R.string.fw_searching));
            }

            @Override
            public void done() {
                runningUpdate = null;
                dialog.dismiss();
                Toast.makeText(app, R.string.fw_done, Toast.LENGTH_LONG).show();
                if (address != null) {
                    // The new firmware needs a few seconds to start.
                    new Handler(Looper.getMainLooper()).postDelayed(() -> {
                        BluetoothManager m = (BluetoothManager) app.getSystemService(Context.BLUETOOTH_SERVICE);
                        if (m != null && m.getAdapter() != null)
                            BleManager.getInstance(app).connect(m.getAdapter().getRemoteDevice(address));
                    }, 12000);
                }
            }

            @Override
            public void failed(String why) {
                runningUpdate = null;
                dialog.dismiss();
                if (isAdded())
                    new AlertDialog.Builder(requireContext())
                            .setTitle(repair ? R.string.fw_repair_title : R.string.fw_title)
                            .setMessage(getString(R.string.fw_failed, why))
                            .setPositiveButton(android.R.string.ok, null)
                            .show();
                else
                    Toast.makeText(app, app.getString(R.string.fw_failed, why), Toast.LENGTH_LONG).show();
            }
        });
        if (repair) runningUpdate.repair();
        else runningUpdate.start(address);
    }

    private void loadWatchImage(String deviceName) {
        if (deviceName == null || deviceName.isEmpty()) {
            return;
        }
        final String finalDeviceName = deviceName;
        final String cacheFileName = "watch_image_" + deviceName.replaceAll("[^a-zA-Z0-9]", "_") + ".png";
        final File cacheFile = new File(requireContext().getCacheDir(), cacheFileName);

        if (cacheFile.exists()) {
            android.graphics.Bitmap bmp = android.graphics.BitmapFactory.decodeFile(cacheFile.getAbsolutePath());
            if (bmp != null && imgWatch != null) {
                imgWatch.setImageBitmap(bmp);
                return;
            }
        }

        new Thread(() -> {
            try {
                String imageUrl = "https://api-oss.iot-solution.net/device/1719481068100_" + android.net.Uri.encode(finalDeviceName) + ".png";
                java.net.URL url = new java.net.URL(imageUrl);
                java.net.HttpURLConnection conn = (java.net.HttpURLConnection) url.openConnection();
                conn.setConnectTimeout(8000);
                conn.setReadTimeout(8000);
                conn.connect();
                if (conn.getResponseCode() == java.net.HttpURLConnection.HTTP_OK) {
                    java.io.InputStream is = conn.getInputStream();
                    android.graphics.Bitmap bmp = android.graphics.BitmapFactory.decodeStream(is);
                    if (bmp != null) {
                        try (java.io.FileOutputStream fos = new java.io.FileOutputStream(cacheFile)) {
                            bmp.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, fos);
                        }
                        if (isAdded()) {
                            requireActivity().runOnUiThread(() -> {
                                if (imgWatch != null) {
                                    imgWatch.setImageBitmap(bmp);
                                }
                            });
                        }
                    }
                    is.close();
                }
            } catch (Exception e) {
                e.printStackTrace();
            }
        }).start();
    }

    // ===== Call control (INCOMING_CALL 0x0603) =====

    private static final int REQ_CALL_PERMISSIONS = 4301;

    private TextView txtCallControl;

    /**
     * Answer/hang up from the watch, off by default.
     *
     * It needs READ_PHONE_STATE and ANSWER_PHONE_CALLS, so the switch only
     * turns on once those are actually granted — flipping the label first and
     * discovering the denial later would leave the row lying about what the
     * watch can do.
     */
    private void setupCallControl(View view) {
        View row = view.findViewById(R.id.rowCallControl);
        txtCallControl = view.findViewById(R.id.txtCallControl);
        if (row == null || txtCallControl == null)
            return;

        renderCallControl();
        row.setOnClickListener(v -> {
            WatchCallController calls = bleManager.getCallController();
            android.content.SharedPreferences sp = requireContext()
                    .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);

            if (calls.isEnabled()) {
                sp.edit().putBoolean(WatchCallController.PREF_CALL_CONTROL, false).apply();
                calls.refresh();
                renderCallControl();
                return;
            }

            if (!calls.hasPermissions()) {
                requestPermissions(new String[] {
                        android.Manifest.permission.READ_PHONE_STATE,
                        android.Manifest.permission.ANSWER_PHONE_CALLS
                }, REQ_CALL_PERMISSIONS);
                return;
            }
            sp.edit().putBoolean(WatchCallController.PREF_CALL_CONTROL, true).apply();
            calls.refresh();
            renderCallControl();
        });
    }

    private void renderCallControl() {
        if (txtCallControl == null)
            return;
        WatchCallController calls = bleManager.getCallController();
        boolean on = calls.isEnabled() && calls.hasPermissions();
        txtCallControl.setText(on ? R.string.state_on : R.string.state_off);
    }


    // ===== Find the watch (FIND_WATCH 0x0234) =====

    /**
     * The watch stops ringing on its own once the user acknowledges it there
     * and tells us nothing when it does, so the row cannot show live state. It
     * shows "Ringing…" for a few seconds as feedback that the frame went out,
     * then goes back to offering the action.
     */
    /** Long enough to walk to the next room, short enough not to annoy. */
    private static final long FIND_WATCH_TIMEOUT_MS = 30_000;

    /*
     * Find watch is disabled: the write is ACKed but the watch never rings.
     * Kept for a model that does honour FIND_WATCH (0x0234).
     *
     * private void setupFindWatch(View view) {
     * View row = view.findViewById(R.id.rowFindWatch);
     * TextView value = view.findViewById(R.id.txtFindWatch);
     * if (row == null || value == null)
     * return;
     *
     * final boolean[] ringing = { false };
     * row.setOnClickListener(v -> {
     * if (!bleManager.isSessionReady()) {
     * Toast.makeText(requireContext(), R.string.device_not_connected,
     * Toast.LENGTH_SHORT).show();
     * return;
     * }
     * ringing[0] = !ringing[0];
     * bleManager.sendFindWatch(ringing[0]);
     * value.setText(ringing[0] ? R.string.find_watch_ringing : R.string.find_watch_ring);
     * if (ringing[0]) {
     * // The watch never reports that it stopped, so the phone owns
     * // the stop: after a while, send it rather than just relabelling
     * // the row. Letting the label lapse on its own made the next tap
     * // start a second ring instead of ending the first.
     * value.postDelayed(() -> {
     * if (!ringing[0])
     * return;
     * ringing[0] = false;
     * bleManager.sendFindWatch(false);
     * value.setText(R.string.find_watch_ring);
     * }, FIND_WATCH_TIMEOUT_MS);
     * }
     * });
     * }
     */

    // ===== Health monitoring windows =====

    private static final String PREF_HR_MON = "hr_monitoring";
    private static final String PREF_SPO2_MON = "spo2_monitoring";
    private static final String PREF_SLEEP_MON = "sleep_monitoring";
    private static final String PREF_TEMP_MON = "temp_monitoring";

    private final java.util.List<Runnable> monitoringRepaint = new ArrayList<>();

    private void setupMonitoring(View view) {
        monitoringRepaint.clear();
        setupMonitoringRow(view, R.id.rowHrMonitoring, R.id.txtHrMonitoring,
                PREF_HR_MON, R.string.dev_hr_monitoring, true, 0, 0, 23, 59, 30);
        setupMonitoringRow(view, R.id.rowSpo2Monitoring, R.id.txtSpo2Monitoring,
                PREF_SPO2_MON, R.string.dev_spo2_monitoring, true, 0, 0, 23, 59, 60);
        setupMonitoringRow(view, R.id.rowSleepMonitoring, R.id.txtSleepMonitoring,
                PREF_SLEEP_MON, R.string.dev_sleep_monitoring, false, 21, 0, 10, 0, 0);

        setupReminderRow(view, R.id.rowSedentary, R.id.txtSedentary,
                "set_sedentary", R.string.dev_sedentary, 8, 0, 22, 0, 60, true);
        setupReminderRow(view, R.id.rowDrinkWater, R.id.txtDrinkWater,
                "drink_water", R.string.dev_drink_water, 8, 0, 22, 0, 60, false);
        // Hand wash (WASH_SET 0x0226) and automatic temperature
        // (TEMPERATURE_DETECTING 0x021B) are commented out on purpose: both
        // keys answer a READ on this watch, so the protocol side works and is
        // kept in BleManager, but the Kronos Thunder has no such feature in its
        // own menus and the rows promised something the hardware does not do.
        // Re-enable together with their layout rows in fragment_device.xml and
        // the keys in BleManager.readWatchSettings()/readReminders().
        //
        // setupMonitoringRow(view, R.id.rowTempMonitoring, R.id.txtTempMonitoring,
        //         PREF_TEMP_MON, R.string.dev_temp_monitoring, true, 0, 0, 23, 59, 60);
        // setupReminderRow(view, R.id.rowWash, R.id.txtWash,
        //         "wash", R.string.dev_wash, 8, 0, 18, 0, 60, false);
        setupFemaleCareRow(view, R.id.rowFemaleCare, R.id.txtFemaleCare);
        setupHrWarningRow(view, R.id.rowHrWarning, R.id.txtHrWarning);
        setupVibrationRow(view, R.id.rowVibration, R.id.txtVibration);
        setupWatchPasswordRow(view, R.id.rowWatchPassword, R.id.txtWatchPassword);
        // SOS (SOS_SET 0x024E): stored and read back correctly, but the watch
        // has no SOS feature of its own to act on it.
        // setupSosRow(view, R.id.rowSos, R.id.txtSos);
        setupGameTimeRow(view, R.id.rowGameTime, R.id.txtGameTime);
        setupShutdownRow(view, R.id.rowShutdown);
        setupUnitsRow(view, R.id.rowUnits, R.id.txtUnits);
        setupChoiceRow(view, R.id.rowTempUnit, R.id.txtTempUnit, R.string.dev_temp_unit, "watch_temp_unit", 0,
                new int[] { 0, 1 }, v -> v == 1 ? "\u00B0F" : "\u00B0C", bleManager::sendTemperatureUnit);
        setupChoiceRow(view, R.id.rowDateFormat, R.id.txtDateFormat, R.string.dev_date_format, "watch_date_format", 0,
                new int[] { 0, 1 }, v -> getString(v == 1 ? R.string.date_format_1 : R.string.date_format_0),
                bleManager::sendDateFormat);
        setupChoiceRow(view, R.id.rowBrightness, R.id.txtBrightness, R.string.dev_brightness, "watch_brightness", 3,
                new int[] { 1, 2, 3, 4, 5 }, v -> (v * 20) + " %", bleManager::sendBrightness);
        setupLanguageRow(view);

        // The watch holds the real setting; ask for it and repaint when it
        // answers, so the rows never show a phone-side guess.
        bleManager.setMonitoringListener(() -> {
            if (isAdded())
                for (Runnable r : monitoringRepaint)
                    r.run();
        });
        if (bleManager.isSessionReady()) {
            bleManager.readAllMonitoring();
            bleManager.readReminders();
        }
    }

    /**
     * One monitoring window.
     *
     * The watch is not asked for its current setting: these keys are stored
     * phone-side and pushed, because a READ that the firmware does not answer
     * would leave the row stuck on a placeholder with no way to tell that from
     * "disabled". Pushing on every change keeps the two in step in the
     * direction that matters.
     *
     * @param hasInterval false for sleep, whose payload is five bytes with no
     *                    sampling interval
     */
    private void setupMonitoringRow(View view, int rowId, int valueId, final String pref,
                                    final int titleRes, final boolean hasInterval,
                                    final int defStartH, final int defStartM,
                                    final int defEndH, final int defEndM,
                                    final int defInterval) {
        final View row = view.findViewById(rowId);
        final TextView value = view.findViewById(valueId);
        if (row == null || value == null)
            return;

        final android.content.SharedPreferences sp = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);

        final int[] cfg = {
                sp.getBoolean(pref + "_on", false) ? 1 : 0,
                sp.getInt(pref + "_sh", defStartH), sp.getInt(pref + "_sm", defStartM),
                sp.getInt(pref + "_eh", defEndH), sp.getInt(pref + "_em", defEndM),
                sp.getInt(pref + "_interval", defInterval)
        };
        renderMonitoring(value, cfg, hasInterval);

        monitoringRepaint.add(() -> {
            cfg[0] = sp.getBoolean(pref + "_on", false) ? 1 : 0;
            cfg[1] = sp.getInt(pref + "_sh", defStartH);
            cfg[2] = sp.getInt(pref + "_sm", defStartM);
            cfg[3] = sp.getInt(pref + "_eh", defEndH);
            cfg[4] = sp.getInt(pref + "_em", defEndM);
            cfg[5] = sp.getInt(pref + "_interval", defInterval);
            renderMonitoring(value, cfg, hasInterval);
        });

        row.setOnClickListener(v -> showMonitoringDialog(pref, titleRes, hasInterval, cfg,
                () -> {
                    sp.edit()
                            .putBoolean(pref + "_on", cfg[0] == 1)
                            .putInt(pref + "_sh", cfg[1]).putInt(pref + "_sm", cfg[2])
                            .putInt(pref + "_eh", cfg[3]).putInt(pref + "_em", cfg[4])
                            .putInt(pref + "_interval", cfg[5])
                            .apply();
                    renderMonitoring(value, cfg, hasInterval);
                    pushMonitoring(pref, cfg, hasInterval);
                }));
    }

    private void renderMonitoring(TextView value, int[] cfg, boolean hasInterval) {
        if (cfg[0] == 0) {
            value.setText(R.string.state_off);
            return;
        }
        String window = getString(R.string.monitoring_window, cfg[1], cfg[2], cfg[3], cfg[4]);
        value.setText(hasInterval
                ? window + " · " + getString(R.string.monitoring_every, cfg[5])
                : window);
    }

    private void pushMonitoring(String pref, int[] cfg, boolean hasInterval) {
        if (!bleManager.isSessionReady()) {
            Toast.makeText(requireContext(), R.string.device_not_connected,
                    Toast.LENGTH_SHORT).show();
            return;
        }
        boolean on = cfg[0] == 1;
        if (PREF_HR_MON.equals(pref))
            bleManager.sendHeartRateMonitoring(on, cfg[1], cfg[2], cfg[3], cfg[4], cfg[5]);
        else if (PREF_SPO2_MON.equals(pref))
            bleManager.sendBloodOxygenMonitoring(on, cfg[1], cfg[2], cfg[3], cfg[4], cfg[5]);
        else if (PREF_TEMP_MON.equals(pref))
            bleManager.sendTemperatureMonitoring(on, cfg[1], cfg[2], cfg[3], cfg[4], cfg[5]);
        else
            bleManager.sendSleepMonitoring(on, cfg[1], cfg[2], cfg[3], cfg[4]);
    }

    private void showMonitoringDialog(String pref, int titleRes, boolean hasInterval,
                                      int[] cfg, Runnable onSave) {
        LinearLayout box = new LinearLayout(requireContext());
        box.setOrientation(LinearLayout.VERTICAL);
        int pad = (int) (24 * getResources().getDisplayMetrics().density);
        box.setPadding(pad, pad / 2, pad, 0);

        final com.google.android.material.switchmaterial.SwitchMaterial toggle =
                new com.google.android.material.switchmaterial.SwitchMaterial(requireContext());
        toggle.setText(R.string.monitoring_enabled);
        toggle.setChecked(cfg[0] == 1);
        box.addView(toggle);

        final TimePicker from = new TimePicker(requireContext());
        final TimePicker to = new TimePicker(requireContext());
        for (TimePicker p : new TimePicker[] { from, to })
            p.setIs24HourView(true);
        setPickerTime(from, cfg[1], cfg[2]);
        setPickerTime(to, cfg[3], cfg[4]);
        box.addView(labelledPicker(getString(R.string.monitoring_window, cfg[1], cfg[2], cfg[3], cfg[4]), from));
        box.addView(to);

        final EditText interval = new EditText(requireContext());
        if (hasInterval) {
            TextView lbl = new TextView(requireContext());
            lbl.setText(R.string.monitoring_interval);
            box.addView(lbl);
            interval.setInputType(android.text.InputType.TYPE_CLASS_NUMBER);
            interval.setText(String.valueOf(cfg[5]));
            box.addView(interval);
        }

        ScrollView scroll = new ScrollView(requireContext());
        scroll.addView(box);

        new androidx.appcompat.app.AlertDialog.Builder(requireContext())
                .setTitle(titleRes)
                .setView(scroll)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(R.string.save, (d, w) -> {
                    cfg[0] = toggle.isChecked() ? 1 : 0;
                    cfg[1] = pickerHour(from);
                    cfg[2] = pickerMinute(from);
                    cfg[3] = pickerHour(to);
                    cfg[4] = pickerMinute(to);
                    if (hasInterval) {
                        try {
                            cfg[5] = Math.max(1, Math.min(255,
                                    Integer.parseInt(interval.getText().toString().trim())));
                        } catch (NumberFormatException e) {
                            // Keep the previous interval rather than sending 0,
                            // which the watch reads as "never sample".
                        }
                    }
                    onSave.run();
                })
                .show();
    }

    private View labelledPicker(String text, View picker) {
        LinearLayout wrap = new LinearLayout(requireContext());
        wrap.setOrientation(LinearLayout.VERTICAL);
        TextView t = new TextView(requireContext());
        t.setText(text);
        wrap.addView(t);
        wrap.addView(picker);
        return wrap;
    }

    @SuppressWarnings("deprecation")
    private static void setPickerTime(TimePicker p, int h, int m) {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.M) {
            p.setHour(h);
            p.setMinute(m);
        } else {
            p.setCurrentHour(h);
            p.setCurrentMinute(m);
        }
    }

    @SuppressWarnings("deprecation")
    private static int pickerHour(TimePicker p) {
        return android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.M
                ? p.getHour() : p.getCurrentHour();
    }

    @SuppressWarnings("deprecation")
    private static int pickerMinute(TimePicker p) {
        return android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.M
                ? p.getMinute() : p.getCurrentMinute();
    }

    // ===== Reminders & Female Care Rows =====

    private void setupReminderRow(View view, int rowId, int valueId, final String pref,
                                  final int titleRes, final int defStartH, final int defStartM,
                                  final int defEndH, final int defEndM, final int defInterval,
                                  final boolean isSedentary) {
        final View row = view.findViewById(rowId);
        final TextView value = view.findViewById(valueId);
        if (row == null || value == null)
            return;

        final android.content.SharedPreferences sp = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);

        // Backwards compatibility for set_sedentary
        boolean defOn = isSedentary ? sp.getBoolean("set_sedentary", false) : sp.getBoolean(pref + "_on", false);

        final int[] cfg = {
                (sp.getBoolean(pref + "_on", defOn)) ? 1 : 0,
                sp.getInt(pref + "_repeat", 0x7F), // default everyday
                sp.getInt(pref + "_sh", defStartH), sp.getInt(pref + "_sm", defStartM),
                sp.getInt(pref + "_eh", defEndH), sp.getInt(pref + "_em", defEndM),
                sp.getInt(pref + "_interval", defInterval)
        };
        renderReminder(value, cfg);

        monitoringRepaint.add(() -> {
            boolean curOn = isSedentary ? sp.getBoolean("set_sedentary", false) : sp.getBoolean(pref + "_on", false);
            cfg[0] = sp.getBoolean(pref + "_on", curOn) ? 1 : 0;
            cfg[1] = sp.getInt(pref + "_repeat", 0x7F);
            cfg[2] = sp.getInt(pref + "_sh", defStartH);
            cfg[3] = sp.getInt(pref + "_sm", defStartM);
            cfg[4] = sp.getInt(pref + "_eh", defEndH);
            cfg[5] = sp.getInt(pref + "_em", defEndM);
            cfg[6] = sp.getInt(pref + "_interval", defInterval);
            renderReminder(value, cfg);
        });

        row.setOnClickListener(v -> showReminderDialog(pref, titleRes, cfg, isSedentary,
                () -> {
                    sp.edit()
                            .putBoolean(pref + "_on", cfg[0] == 1)
                            .putBoolean(isSedentary ? "set_sedentary" : pref + "_on", cfg[0] == 1)
                            .putInt(pref + "_repeat", cfg[1])
                            .putInt(pref + "_sh", cfg[2]).putInt(pref + "_sm", cfg[3])
                            .putInt(pref + "_eh", cfg[4]).putInt(pref + "_em", cfg[5])
                            .putInt(pref + "_interval", cfg[6])
                            .apply();
                    renderReminder(value, cfg);
                    pushReminder(pref, cfg, isSedentary);
                }));
    }

    private void renderReminder(TextView value, int[] cfg) {
        if (cfg[0] == 0) {
            value.setText(R.string.state_off);
            return;
        }
        String window = getString(R.string.monitoring_window, cfg[2], cfg[3], cfg[4], cfg[5]);
        String repeatStr = formatRepeatDays(cfg[1]);
        value.setText(window + " · " + getString(R.string.monitoring_every, cfg[6]) + " · " + repeatStr);
    }

    private String formatRepeatDays(int repeatMask) {
        int rep = repeatMask & 0x7F;
        if (rep == 0x7F) return getString(R.string.reminder_repeat_everyday);
        if (rep == 0x1F) return getString(R.string.reminder_repeat_workdays);
        if (rep == 0x60) return getString(R.string.reminder_repeat_weekends);
        if (rep == 0) return getString(R.string.state_off);

        boolean isEn = Locale.getDefault().getLanguage().startsWith("en");
        String[] dayNames = isEn
                ? new String[]{"Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"}
                : new String[]{"Lun", "Mar", "Mié", "Jue", "Vie", "Sáb", "Dom"};

        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < 7; i++) {
            if ((rep & (1 << i)) != 0) {
                if (sb.length() > 0) sb.append(", ");
                sb.append(dayNames[i]);
            }
        }
        return sb.toString();
    }

    private void pushReminder(String pref, int[] cfg, boolean isSedentary) {
        if (!bleManager.isSessionReady()) {
            // The edit is already in prefs but never reached the watch. Mark it
            // so the next connect pushes it, instead of reading the watch's
            // older setting back over the top of it.
            requireContext().getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE)
                    .edit().putBoolean(pref + "_pending", true).apply();
            Toast.makeText(requireContext(), R.string.device_not_connected, Toast.LENGTH_SHORT).show();
            return;
        }
        boolean on = cfg[0] == 1;
        if (isSedentary) {
            bleManager.sendSedentariness(on, cfg[1], cfg[2], cfg[3], cfg[4], cfg[5], cfg[6]);
        } else if ("wash".equals(pref)) {
            bleManager.sendWash(on, cfg[1], cfg[2], cfg[3], cfg[4], cfg[5], cfg[6]);
        } else {
            bleManager.sendDrinkWater(on, cfg[1], cfg[2], cfg[3], cfg[4], cfg[5], cfg[6]);
        }
    }

    private void showReminderDialog(String pref, int titleRes, int[] cfg, boolean isSedentary, Runnable onSave) {
        ThemeManager.AppTheme theme = ThemeManager.getTheme(requireContext());
        LinearLayout box = new LinearLayout(requireContext());
        box.setOrientation(LinearLayout.VERTICAL);
        int pad = (int) (20 * getResources().getDisplayMetrics().density);
        box.setPadding(pad, pad / 2, pad, pad);

        final com.google.android.material.switchmaterial.SwitchMaterial toggle =
                new com.google.android.material.switchmaterial.SwitchMaterial(requireContext());
        toggle.setText(R.string.monitoring_enabled);
        toggle.setChecked(cfg[0] == 1);
        box.addView(toggle);

        final TimePicker from = new TimePicker(requireContext());
        final TimePicker to = new TimePicker(requireContext());
        for (TimePicker p : new TimePicker[] { from, to })
            p.setIs24HourView(true);
        setPickerTime(from, cfg[2], cfg[3]);
        setPickerTime(to, cfg[4], cfg[5]);
        box.addView(labelledPicker(getString(R.string.monitoring_window, cfg[2], cfg[3], cfg[4], cfg[5]), from));
        box.addView(to);

        // Interval selector
        TextView lblInt = new TextView(requireContext());
        lblInt.setText(R.string.reminder_interval);
        lblInt.setTextColor(theme.textSecondary);
        lblInt.setPadding(0, pad / 2, 0, 4);
        box.addView(lblInt);

        final EditText interval = new EditText(requireContext());
        interval.setInputType(android.text.InputType.TYPE_CLASS_NUMBER);
        interval.setText(String.valueOf(cfg[6]));
        box.addView(interval);

        // Weekday selection
        TextView lblRep = new TextView(requireContext());
        lblRep.setText(R.string.reminder_repeat);
        lblRep.setTextColor(theme.textSecondary);
        lblRep.setPadding(0, pad / 2, 0, 8);
        box.addView(lblRep);

        final int[] repeatHolder = { cfg[1] & 0x7F };
        if (repeatHolder[0] == 0) repeatHolder[0] = 0x7F; // default everyday if 0

        // Weekday circular buttons row (L, M, M, J, V, S, D / M, T, W, T, F, S, S)
        LinearLayout daysRow = new LinearLayout(requireContext());
        daysRow.setOrientation(LinearLayout.HORIZONTAL);
        daysRow.setGravity(Gravity.CENTER);
        daysRow.setLayoutParams(new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        boolean isEn = Locale.getDefault().getLanguage().startsWith("en");
        String[] dayLetters = isEn
                ? new String[]{"M", "T", "W", "T", "F", "S", "S"}
                : new String[]{"L", "M", "M", "J", "V", "S", "D"};

        final TextView[] dayButtons = new TextView[7];

        Runnable refreshDayButtons = () -> {
            for (int i = 0; i < 7; i++) {
                boolean active = (repeatHolder[0] & (1 << i)) != 0;
                GradientDrawable bg = new GradientDrawable();
                bg.setShape(GradientDrawable.OVAL);
                if (active) {
                    bg.setColor(theme.accentPrimary);
                    dayButtons[i].setTextColor(theme.onAccent);
                } else {
                    bg.setColor(Color.parseColor("#1AFFFFFF"));
                    dayButtons[i].setTextColor(theme.textSecondary);
                }
                dayButtons[i].setBackground(bg);
            }
        };

        float density = getResources().getDisplayMetrics().density;
        int size = (int) (36 * density);

        for (int i = 0; i < 7; i++) {
            final int dayIndex = i;
            TextView btnDay = new TextView(requireContext());
            btnDay.setText(dayLetters[i]);
            btnDay.setGravity(Gravity.CENTER);
            btnDay.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
            btnDay.setTypeface(Typeface.DEFAULT_BOLD);

            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(size, size);
            if (i > 0) lp.setMarginStart((int) (6 * density));
            btnDay.setLayoutParams(lp);

            btnDay.setOnClickListener(v -> {
                repeatHolder[0] = repeatHolder[0] ^ (1 << dayIndex);
                if ((repeatHolder[0] & 0x7F) == 0) {
                    repeatHolder[0] = 1 << dayIndex; // Keep at least 1 day selected
                }
                refreshDayButtons.run();
            });

            dayButtons[i] = btnDay;
            daysRow.addView(btnDay);
        }

        refreshDayButtons.run();
        box.addView(daysRow);

        // Quick Preset Chips (Todos, Laborales, Finde)
        LinearLayout presetsRow = new LinearLayout(requireContext());
        presetsRow.setOrientation(LinearLayout.HORIZONTAL);
        presetsRow.setGravity(Gravity.CENTER);
        presetsRow.setPadding(0, (int) (10 * density), 0, 0);

        Button btnEveryday = new Button(requireContext(), null, 0, android.R.style.Widget_Button_Small);
        btnEveryday.setText(R.string.reminder_repeat_everyday);
        btnEveryday.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        btnEveryday.setOnClickListener(v -> {
            repeatHolder[0] = 0x7F;
            refreshDayButtons.run();
        });
        presetsRow.addView(btnEveryday);

        Button btnWorkdays = new Button(requireContext(), null, 0, android.R.style.Widget_Button_Small);
        btnWorkdays.setText(R.string.reminder_repeat_workdays);
        btnWorkdays.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        btnWorkdays.setOnClickListener(v -> {
            repeatHolder[0] = 0x1F;
            refreshDayButtons.run();
        });
        presetsRow.addView(btnWorkdays);

        Button btnWeekends = new Button(requireContext(), null, 0, android.R.style.Widget_Button_Small);
        btnWeekends.setText(R.string.reminder_repeat_weekends);
        btnWeekends.setTextSize(TypedValue.COMPLEX_UNIT_SP, 11);
        btnWeekends.setOnClickListener(v -> {
            repeatHolder[0] = 0x60;
            refreshDayButtons.run();
        });
        presetsRow.addView(btnWeekends);

        box.addView(presetsRow);

        ScrollView scroll = new ScrollView(requireContext());
        scroll.addView(box);

        new androidx.appcompat.app.AlertDialog.Builder(requireContext())
                .setTitle(titleRes)
                .setView(scroll)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(R.string.save, (d, w) -> {
                    cfg[0] = toggle.isChecked() ? 1 : 0;
                    cfg[1] = repeatHolder[0] & 0x7F;
                    cfg[2] = pickerHour(from);
                    cfg[3] = pickerMinute(from);
                    cfg[4] = pickerHour(to);
                    cfg[5] = pickerMinute(to);
                    try {
                        cfg[6] = Math.max(15, Math.min(240, Integer.parseInt(interval.getText().toString().trim())));
                    } catch (Exception ignored) {}

                    onSave.run();
                })
                .show();
    }

    private void setupFemaleCareRow(View view, int rowId, int valueId) {
        final View row = view.findViewById(rowId);
        final TextView value = view.findViewById(valueId);
        if (row == null || value == null) return;

        renderFemaleCare(value);

        monitoringRepaint.add(() -> renderFemaleCare(value));

        row.setOnClickListener(v -> {
            startActivity(new Intent(requireContext(), com.example.dialsender.PeriodTrackerActivity.class));
        });
    }

    private void renderFemaleCare(TextView value) {
        if (!com.example.dialsender.ble.PeriodTrackerManager.isEnabled(requireContext())) {
            value.setText(R.string.state_off);
            return;
        }
        com.example.dialsender.ble.PeriodTrackerManager.CycleStatus status =
                com.example.dialsender.ble.PeriodTrackerManager.getCycleStatus(requireContext());
        int phaseRes;
        switch (status.currentPhase) {
            case MENSTRUATION:
                phaseRes = R.string.period_phase_menstruation;
                break;
            case FERTILE_WINDOW:
                phaseRes = R.string.period_phase_fertile;
                break;
            case OVULATION_DAY:
                phaseRes = R.string.period_phase_ovulation;
                break;
            case LUTEAL_SAFE:
                phaseRes = R.string.period_phase_luteal;
                break;
            case FOLLICULAR_SAFE:
            default:
                phaseRes = R.string.period_phase_follicular;
                break;
        }
        value.setText(getString(R.string.period_day_in_cycle, status.currentDayInCycle) + " · " + getString(phaseRes));
    }

    private void setupStandbyRow(View view, int rowId, int valueId) {
        final View row = view.findViewById(rowId);
        final TextView value = view.findViewById(valueId);
        if (row == null || value == null) return;

        final android.content.SharedPreferences sp = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);

        renderStandby(value, sp);

        // The watch is the source of truth wherever its firmware answers
        // 0x0254; this repaint picks that reply up whenever it lands.
        monitoringRepaint.add(() -> renderStandby(value, sp));

        row.setOnClickListener(v -> {
            if (bleManager.isSessionReady())
                bleManager.readStandby();
            showStandbyDialog(sp, value);
        });
    }

    private void renderStandby(TextView value, android.content.SharedPreferences sp) {
        if (!sp.getBoolean("standby_enabled", false)) {
            value.setText(R.string.state_off);
            return;
        }
        if (sp.getBoolean("standby_allday", true)) {
            value.setText(getString(R.string.state_on) + " · " + getString(R.string.standby_mode_allday));
        } else {
            value.setText(getString(R.string.state_on) + " · " + String.format(Locale.getDefault(),
                    "%02d:%02d - %02d:%02d",
                    sp.getInt("standby_sh", 8), sp.getInt("standby_sm", 0),
                    sp.getInt("standby_eh", 22), sp.getInt("standby_em", 0)));
        }
    }

    /**
     * The protocol carries no watch-face style here: STANDBY_SET is a single
     * on/off byte and STANDBY_WATCH_FACE_SET repeats that switch alongside the
     * all-day / scheduled pair, so the dialog offers exactly those choices.
     */
    private void showStandbyDialog(android.content.SharedPreferences sp, TextView value) {
        LinearLayout box = new LinearLayout(requireContext());
        box.setOrientation(LinearLayout.VERTICAL);
        int pad = (int) (24 * getResources().getDisplayMetrics().density);
        box.setPadding(pad, pad / 2, pad, 0);

        final com.google.android.material.switchmaterial.SwitchMaterial toggle =
                new com.google.android.material.switchmaterial.SwitchMaterial(requireContext());
        toggle.setText(R.string.standby_desc);
        toggle.setChecked(sp.getBoolean("standby_enabled", false));
        box.addView(toggle);

        final com.google.android.material.switchmaterial.SwitchMaterial allDay =
                new com.google.android.material.switchmaterial.SwitchMaterial(requireContext());
        allDay.setText(R.string.standby_mode_allday);
        allDay.setChecked(sp.getBoolean("standby_allday", true));
        box.addView(allDay);

        final TimePicker from = new TimePicker(requireContext());
        final TimePicker to = new TimePicker(requireContext());
        for (TimePicker p : new TimePicker[] { from, to })
            p.setIs24HourView(true);
        setPickerTime(from, sp.getInt("standby_sh", 8), sp.getInt("standby_sm", 0));
        setPickerTime(to, sp.getInt("standby_eh", 22), sp.getInt("standby_em", 0));

        final LinearLayout window = new LinearLayout(requireContext());
        window.setOrientation(LinearLayout.VERTICAL);
        window.addView(labelledPicker(getString(R.string.standby_mode_schedule), from));
        window.addView(to);
        box.addView(window);

        final Runnable refresh = () -> {
            boolean on = toggle.isChecked();
            allDay.setEnabled(on);
            window.setVisibility(on && !allDay.isChecked() ? View.VISIBLE : View.GONE);
        };
        toggle.setOnCheckedChangeListener((b, c) -> refresh.run());
        allDay.setOnCheckedChangeListener((b, c) -> refresh.run());
        refresh.run();

        ScrollView scroll = new ScrollView(requireContext());
        scroll.addView(box);

        new AlertDialog.Builder(requireContext())
                .setTitle(R.string.standby_title)
                .setView(scroll)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(R.string.save, (d, w) -> {
                    boolean on = toggle.isChecked();
                    boolean everyDay = allDay.isChecked();
                    int nsh = pickerHour(from), nsm = pickerMinute(from);
                    int neh = pickerHour(to), nem = pickerMinute(to);

                    sp.edit()
                            .putBoolean("standby_enabled", on)
                            .putBoolean("standby_allday", everyDay)
                            .putInt("standby_sh", nsh)
                            .putInt("standby_sm", nsm)
                            .putInt("standby_eh", neh)
                            .putInt("standby_em", nem)
                            .apply();

                    renderStandby(value, sp);

                    if (bleManager.isSessionReady()) {
                        bleManager.sendStandby(on, everyDay, nsh, nsm, neh, nem);
                        Toast.makeText(requireContext(), R.string.standby_saved, Toast.LENGTH_SHORT).show();
                    } else {
                        Toast.makeText(requireContext(), R.string.status_not_connected, Toast.LENGTH_SHORT).show();
                    }
                })
                .show();
    }
    // ===== Watch settings read straight off the device =====
    //
    // All three keys answer a READ, so the rows render from what the watch
    // reports and an edit is a push followed by that read confirming it.

    private void setupHrWarningRow(View view, int rowId, int valueId) {
        final View row = view.findViewById(rowId);
        final TextView value = view.findViewById(valueId);
        if (row == null || value == null) return;

        final android.content.SharedPreferences sp = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);

        renderHrWarning(value, sp);
        monitoringRepaint.add(() -> renderHrWarning(value, sp));
        row.setOnClickListener(v -> showHrWarningDialog(sp, value));
    }

    private void renderHrWarning(TextView value, android.content.SharedPreferences sp) {
        boolean high = sp.getBoolean("hr_warn_high_on", false);
        boolean low = sp.getBoolean("hr_warn_low_on", false);
        if (!high && !low) {
            value.setText(R.string.state_off);
            return;
        }
        value.setText(getString(R.string.hr_warning_summary,
                sp.getInt("hr_warn_high", 150), sp.getInt("hr_warn_low", 60)));
    }

    private void showHrWarningDialog(android.content.SharedPreferences sp, TextView value) {
        LinearLayout box = new LinearLayout(requireContext());
        box.setOrientation(LinearLayout.VERTICAL);
        int pad = (int) (24 * getResources().getDisplayMetrics().density);
        box.setPadding(pad, pad / 2, pad, 0);

        final com.google.android.material.switchmaterial.SwitchMaterial highOn =
                new com.google.android.material.switchmaterial.SwitchMaterial(requireContext());
        highOn.setText(R.string.hr_warning_high);
        highOn.setChecked(sp.getBoolean("hr_warn_high_on", false));
        box.addView(highOn);

        final EditText highBpm = new EditText(requireContext());
        highBpm.setInputType(android.text.InputType.TYPE_CLASS_NUMBER);
        highBpm.setHint(R.string.hr_warning_bpm);
        highBpm.setText(String.valueOf(sp.getInt("hr_warn_high", 150)));
        box.addView(highBpm);

        final com.google.android.material.switchmaterial.SwitchMaterial lowOn =
                new com.google.android.material.switchmaterial.SwitchMaterial(requireContext());
        lowOn.setText(R.string.hr_warning_low);
        lowOn.setChecked(sp.getBoolean("hr_warn_low_on", false));
        box.addView(lowOn);

        final EditText lowBpm = new EditText(requireContext());
        lowBpm.setInputType(android.text.InputType.TYPE_CLASS_NUMBER);
        lowBpm.setHint(R.string.hr_warning_bpm);
        lowBpm.setText(String.valueOf(sp.getInt("hr_warn_low", 60)));
        box.addView(lowBpm);

        ScrollView scroll = new ScrollView(requireContext());
        scroll.addView(box);

        new AlertDialog.Builder(requireContext())
                .setTitle(R.string.dev_hr_warning)
                .setView(scroll)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(R.string.save, (d, w) -> {
                    int high = parseBpm(highBpm, sp.getInt("hr_warn_high", 150));
                    int low = parseBpm(lowBpm, sp.getInt("hr_warn_low", 60));
                    sp.edit()
                            .putBoolean("hr_warn_high_on", highOn.isChecked())
                            .putInt("hr_warn_high", high)
                            .putBoolean("hr_warn_low_on", lowOn.isChecked())
                            .putInt("hr_warn_low", low)
                            .apply();
                    renderHrWarning(value, sp);
                    if (bleManager.isSessionReady())
                        bleManager.sendHrWarning(highOn.isChecked(), high, lowOn.isChecked(), low);
                    else
                        Toast.makeText(requireContext(), R.string.device_not_connected,
                                Toast.LENGTH_SHORT).show();
                })
                .show();
    }

    /** Keeps the stored value rather than sending a 0 the watch would take literally. */
    private static int parseBpm(EditText field, int fallback) {
        try {
            return Integer.parseInt(field.getText().toString().trim());
        } catch (NumberFormatException e) {
            return fallback;
        }
    }

    private void setupVibrationRow(View view, int rowId, int valueId) {
        final View row = view.findViewById(rowId);
        final TextView value = view.findViewById(valueId);
        if (row == null || value == null) return;

        final android.content.SharedPreferences sp = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);

        final Runnable render = () -> {
            int times = sp.getInt("watch_vibration", 1);
            value.setText(times == 0 ? getString(R.string.vibration_off)
                    : getString(R.string.vibration_times, times));
        };
        render.run();
        monitoringRepaint.add(render);

        row.setOnClickListener(v -> {
            CharSequence[] items = {
                    getString(R.string.vibration_off),
                    getString(R.string.vibration_times, 1),
                    getString(R.string.vibration_times, 2),
                    getString(R.string.vibration_times, 3)
            };
            new AlertDialog.Builder(requireContext())
                    .setTitle(R.string.dev_vibration)
                    .setSingleChoiceItems(items, sp.getInt("watch_vibration", 1), (d, which) -> {
                        sp.edit().putInt("watch_vibration", which).apply();
                        render.run();
                        if (bleManager.isSessionReady())
                            bleManager.sendVibration(which);
                        else
                            Toast.makeText(requireContext(), R.string.device_not_connected,
                                    Toast.LENGTH_SHORT).show();
                        d.dismiss();
                    })
                    .setNegativeButton(android.R.string.cancel, null)
                    .show();
        });
    }

    private interface Label {
        String of(int value);
    }

    private interface Sender {
        void send(int value);
    }

    /** A one-byte setting of the watch: the row shows the mirrored pref, a tap offers the values. */
    private void setupChoiceRow(View view, int rowId, int valueId, int titleRes, String pref, int def,
            int[] values, Label label, Sender sender) {
        final View row = view.findViewById(rowId);
        final TextView value = view.findViewById(valueId);
        if (row == null || value == null) return;

        final android.content.SharedPreferences sp = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);
        final Runnable render = () -> value.setText(label.of(sp.getInt(pref, def)));
        render.run();
        monitoringRepaint.add(render);

        row.setOnClickListener(v -> showChoice(titleRes, values, sp.getInt(pref, def), label, picked -> {
            sp.edit().putInt(pref, picked).apply();
            render.run();
            sender.send(picked);
        }));
    }

    private void showChoice(int titleRes, int[] values, int current, Label label, Sender onPick) {
        CharSequence[] items = new CharSequence[values.length];
        int checked = -1;
        for (int i = 0; i < values.length; i++) {
            items[i] = label.of(values[i]);
            if (values[i] == current)
                checked = i;
        }
        new AlertDialog.Builder(requireContext())
                .setTitle(titleRes)
                .setSingleChoiceItems(items, checked, (d, which) -> {
                    if (bleManager.isSessionReady())
                        onPick.send(values[which]);
                    else
                        Toast.makeText(requireContext(), R.string.device_not_connected,
                                Toast.LENGTH_SHORT).show();
                    d.dismiss();
                })
                .setNegativeButton(android.R.string.cancel, null)
                .show();
    }

    /** The watch lists the languages it ships; nothing to choose from until it has. */
    private void setupLanguageRow(View view) {
        final View row = view.findViewById(R.id.rowWatchLanguage);
        final TextView value = view.findViewById(R.id.txtWatchLanguage);
        if (row == null || value == null) return;

        final android.content.SharedPreferences sp = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);
        final Runnable render = () -> {
            int code = sp.getInt("watch_language", -1);
            value.setText(code < 0 ? "--" : com.example.dialsender.ble.WatchLanguage.name(code));
        };
        render.run();
        monitoringRepaint.add(render);

        row.setOnClickListener(v -> {
            java.util.List<Integer> codes = new java.util.ArrayList<>();
            for (String c : sp.getString("watch_languages", "").split(",")) {
                if (!c.isEmpty())
                    codes.add(Integer.parseInt(c));
            }
            if (codes.isEmpty()) {
                Toast.makeText(requireContext(), R.string.device_not_connected, Toast.LENGTH_SHORT).show();
                return;
            }
            int[] values = new int[codes.size()];
            for (int i = 0; i < values.length; i++)
                values[i] = codes.get(i);
            showChoice(R.string.dev_watch_language, values, sp.getInt("watch_language", -1),
                    com.example.dialsender.ble.WatchLanguage::name, picked -> {
                        sp.edit().putInt("watch_language", picked).apply();
                        render.run();
                        bleManager.sendWatchLanguage(picked);
                    });
        });
    }

    private void setupUnitsRow(View view, int rowId, int valueId) {
        final View row = view.findViewById(rowId);
        final TextView value = view.findViewById(valueId);
        if (row == null || value == null) return;

        final android.content.SharedPreferences sp = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);

        final Runnable render = () -> value.setText(sp.getInt("watch_units", 0) == 1
                ? R.string.units_imperial : R.string.units_metric);
        render.run();
        monitoringRepaint.add(render);

        row.setOnClickListener(v -> {
            CharSequence[] items = {
                    getString(R.string.units_metric), getString(R.string.units_imperial)
            };
            new AlertDialog.Builder(requireContext())
                    .setTitle(R.string.dev_units)
                    .setSingleChoiceItems(items, sp.getInt("watch_units", 0), (d, which) -> {
                        sp.edit().putInt("watch_units", which).apply();
                        render.run();
                        if (bleManager.isSessionReady())
                            bleManager.sendUnits(which);
                        else
                            Toast.makeText(requireContext(), R.string.device_not_connected,
                                    Toast.LENGTH_SHORT).show();
                        d.dismiss();
                    })
                    .setNegativeButton(android.R.string.cancel, null)
                    .show();
        });
    }
    private void setupWatchPasswordRow(View view, int rowId, int valueId) {
        final View row = view.findViewById(rowId);
        final TextView value = view.findViewById(valueId);
        if (row == null || value == null) return;

        final android.content.SharedPreferences sp = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);

        final Runnable render = () -> value.setText(sp.getBoolean("watch_password_on", false)
                ? R.string.state_on : R.string.state_off);
        render.run();
        monitoringRepaint.add(render);

        row.setOnClickListener(v -> {
            LinearLayout box = new LinearLayout(requireContext());
            box.setOrientation(LinearLayout.VERTICAL);
            int pad = (int) (24 * getResources().getDisplayMetrics().density);
            box.setPadding(pad, pad / 2, pad, 0);

            final com.google.android.material.switchmaterial.SwitchMaterial toggle =
                    new com.google.android.material.switchmaterial.SwitchMaterial(requireContext());
            toggle.setText(R.string.dev_watch_password);
            toggle.setChecked(sp.getBoolean("watch_password_on", false));
            box.addView(toggle);

            final EditText digits = new EditText(requireContext());
            digits.setInputType(android.text.InputType.TYPE_CLASS_NUMBER);
            digits.setHint(R.string.watch_password_hint);
            digits.setText(sp.getString("watch_password", ""));
            box.addView(digits);

            new AlertDialog.Builder(requireContext())
                    .setTitle(R.string.dev_watch_password)
                    .setView(box)
                    .setNegativeButton(android.R.string.cancel, null)
                    .setPositiveButton(R.string.save, (d, w) -> {
                        String pw = digits.getText().toString().trim();
                        if (pw.length() > 4) pw = pw.substring(0, 4);
                        sp.edit()
                                .putBoolean("watch_password_on", toggle.isChecked())
                                .putString("watch_password", pw)
                                .apply();
                        render.run();
                        if (bleManager.isSessionReady())
                            bleManager.sendWatchPassword(toggle.isChecked(), pw);
                        else
                            Toast.makeText(requireContext(), R.string.device_not_connected,
                                    Toast.LENGTH_SHORT).show();
                    })
                    .show();
        });
    }

    private void setupGameTimeRow(View view, int rowId, int valueId) {
        final View row = view.findViewById(rowId);
        final TextView value = view.findViewById(valueId);
        if (row == null || value == null) return;

        final android.content.SharedPreferences sp = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);

        final Runnable render = () -> value.setText(sp.getBoolean("game_time_on", false)
                ? getString(R.string.game_time_minutes, sp.getInt("game_time_min", 60))
                : getString(R.string.state_off));
        render.run();
        monitoringRepaint.add(render);

        row.setOnClickListener(v -> {
            LinearLayout box = new LinearLayout(requireContext());
            box.setOrientation(LinearLayout.VERTICAL);
            int pad = (int) (24 * getResources().getDisplayMetrics().density);
            box.setPadding(pad, pad / 2, pad, 0);

            final com.google.android.material.switchmaterial.SwitchMaterial toggle =
                    new com.google.android.material.switchmaterial.SwitchMaterial(requireContext());
            toggle.setText(R.string.monitoring_enabled);
            toggle.setChecked(sp.getBoolean("game_time_on", false));
            box.addView(toggle);

            final EditText minutes = new EditText(requireContext());
            minutes.setInputType(android.text.InputType.TYPE_CLASS_NUMBER);
            minutes.setText(String.valueOf(sp.getInt("game_time_min", 60)));
            box.addView(minutes);

            new AlertDialog.Builder(requireContext())
                    .setTitle(R.string.dev_game_time)
                    .setView(box)
                    .setNegativeButton(android.R.string.cancel, null)
                    .setPositiveButton(R.string.save, (d, w) -> {
                        int min = parseBpm(minutes, sp.getInt("game_time_min", 60));
                        sp.edit()
                                .putBoolean("game_time_on", toggle.isChecked())
                                .putInt("game_time_min", min)
                                .apply();
                        render.run();
                        if (bleManager.isSessionReady())
                            bleManager.sendGameTimeReminder(toggle.isChecked(), min);
                        else
                            Toast.makeText(requireContext(), R.string.device_not_connected,
                                    Toast.LENGTH_SHORT).show();
                    })
                    .show();
        });
    }

    /** There is no undo from the phone, so this one always asks first. */
    private void setupShutdownRow(View view, int rowId) {
        final View row = view.findViewById(rowId);
        if (row == null) return;
        row.setOnClickListener(v -> new AlertDialog.Builder(requireContext())
                .setTitle(R.string.dev_shutdown)
                .setMessage(R.string.shutdown_confirm)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(android.R.string.ok, (d, w) -> {
                    if (bleManager.isSessionReady())
                        bleManager.sendShutdown();
                    else
                        Toast.makeText(requireContext(), R.string.device_not_connected,
                                Toast.LENGTH_SHORT).show();
                })
                .show());
    }
    private void setupSosRow(View view, int rowId, int valueId) {
        final View row = view.findViewById(rowId);
        final TextView value = view.findViewById(valueId);
        if (row == null || value == null) return;

        final android.content.SharedPreferences sp = requireContext()
                .getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);

        final Runnable render = () -> {
            String phone = sp.getString("sos_phone", "");
            value.setText(sp.getBoolean("sos_on", false) && phone != null && !phone.isEmpty()
                    ? phone : getString(R.string.state_off));
        };
        render.run();
        monitoringRepaint.add(render);

        row.setOnClickListener(v -> {
            LinearLayout box = new LinearLayout(requireContext());
            box.setOrientation(LinearLayout.VERTICAL);
            int pad = (int) (24 * getResources().getDisplayMetrics().density);
            box.setPadding(pad, pad / 2, pad, 0);

            final com.google.android.material.switchmaterial.SwitchMaterial toggle =
                    new com.google.android.material.switchmaterial.SwitchMaterial(requireContext());
            toggle.setText(R.string.monitoring_enabled);
            toggle.setChecked(sp.getBoolean("sos_on", false));
            box.addView(toggle);

            final EditText phone = new EditText(requireContext());
            phone.setInputType(android.text.InputType.TYPE_CLASS_PHONE);
            phone.setHint(R.string.sos_phone_hint);
            phone.setText(sp.getString("sos_phone", ""));
            box.addView(phone);

            new AlertDialog.Builder(requireContext())
                    .setTitle(R.string.dev_sos)
                    .setView(box)
                    .setNegativeButton(android.R.string.cancel, null)
                    .setPositiveButton(R.string.save, (d, w) -> {
                        String number = phone.getText().toString().trim();
                        // The wire field is 18 bytes; anything longer would be
                        // truncated silently on the watch instead.
                        if (number.length() > 18) number = number.substring(0, 18);
                        sp.edit()
                                .putBoolean("sos_on", toggle.isChecked())
                                .putString("sos_phone", number)
                                .apply();
                        render.run();
                        if (bleManager.isSessionReady())
                            bleManager.sendSos(toggle.isChecked(), number);
                        else
                            Toast.makeText(requireContext(), R.string.device_not_connected,
                                    Toast.LENGTH_SHORT).show();
                    })
                    .show();
        });
    }
}
