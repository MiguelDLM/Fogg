package com.example.dialsender.ble;

import org.json.JSONObject;

import java.net.URLEncoder;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/**
 * The files besides dials and AGPS that the watch keeps in external flash.
 *
 * It stores whatever it is sent, checking only the size: a wrong UI pack shows
 * up as missing images and a wrong GPS firmware as a GPS that never starts.
 * {@link #problem} applies here, before sending, what the watch applies later.
 */
public final class WatchPack {
    public static final int FONT = 0x03, UI = 0x05, GPS = 0x0E;

    /** version_build the V006 firmware requires of its UI pack (config.dat); others draw nothing. */
    public static final String UI_BUILD = "0.0.1_20240330_172129";

    private static final String API = "https://api.iot-solution.net/kotlinweb/ble_extra_pack_version/latest";

    /** A pack the maker publishes for this watch. */
    public static final class Published {
        public final int key;
        public final String version, url;
        public final long size;

        Published(int key, String version, String url, long size) {
            this.key = key;
            this.version = version;
            this.url = url;
            this.size = size;
        }
    }

    private WatchPack() {
    }

    /** Size of the flash region for a key; 0 if it is not one of these. */
    public static int capacity(int key) {
        switch (key) {
            case FONT: return 3633152;
            case UI:   return 10928128;
            case GPS:  return 352256;
            default:   return 0;
        }
    }

    public enum Problem { TOO_BIG, NOT_A_PACK, OTHER_BUILD }

    /** Why the watch could not use this file, or null when it could. */
    public static Problem problem(int key, byte[] f) {
        if (f.length == 0 || f.length > capacity(key)) return Problem.TOO_BIG;
        switch (key) {
            case GPS: {
                // total, boot loader, version, 0; then the program, sent to the chip at every start
                if (f.length < 16) return Problem.NOT_A_PACK;
                ByteBuffer b = ByteBuffer.wrap(f).order(ByteOrder.LITTLE_ENDIAN);
                int total = b.getInt(0), boot = b.getInt(4);
                return total > 0 && boot > 0 && boot < total && total + 16 == f.length ? null : Problem.NOT_A_PACK;
            }
            case UI:
                if (f.length < 0x50 || f[0] != 'U' || f[1] != 'I' || f[2] != 0) return Problem.NOT_A_PACK;
                return UI_BUILD.equals(text(f, 0x13, 5) + "_" + text(f, 0x18, 15)) ? null : Problem.OTHER_BUILD;
            case FONT:
                return f.length > 4 && f[0] == 'U' && f[1] == 'F' && f[2] == 'L' ? null : Problem.NOT_A_PACK;
            default:
                return Problem.NOT_A_PACK;
        }
    }

    private static String text(byte[] f, int at, int n) {
        return new String(f, at, n, StandardCharsets.US_ASCII);
    }

    /** "0.0.8" for the three bytes of GPS_FIRMWARE_VERSION (0x0264); "" when there is none. */
    public static String gpsVersion(byte[] body) {
        if (body == null || body.length < 3 || (body[0] & body[1] & body[2] & 0xFF) == 0xFF) return "";
        return (body[0] & 0xFF) + "." + (body[1] & 0xFF) + "." + (body[2] & 0xFF);
    }

    /** What the maker publishes; blocking. The server compares against the versions it is told. */
    public static List<Published> published(String bleName, String flag, String firmware) throws Exception {
        String form = "bleName=" + URLEncoder.encode(bleName, "UTF-8") + "&flag=" + URLEncoder.encode(flag, "UTF-8")
                + "&firmwareVersion=" + URLEncoder.encode(firmware, "UTF-8")
                + "&gpsPackVersion=0.0.0&languagePackVersion=0.0.0&languageCode=1&uiPackVersion=0.0.0&networkPackVersion=0.0.0";
        java.net.HttpURLConnection c = (java.net.HttpURLConnection) new java.net.URL(API).openConnection();
        c.setConnectTimeout(10000);
        c.setReadTimeout(10000);
        c.setDoOutput(true);
        c.setRequestProperty("Content-Type", "application/x-www-form-urlencoded");
        c.getOutputStream().write(form.getBytes(StandardCharsets.UTF_8));
        java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
        try (java.io.InputStream in = c.getInputStream()) {
            byte[] buf = new byte[4096];
            for (int n; (n = in.read(buf)) > 0; ) out.write(buf, 0, n);
        }
        return parse(out.toString("UTF-8"));
    }

    static List<Published> parse(String json) throws Exception {
        List<Published> l = new ArrayList<>();
        JSONObject data = new JSONObject(json).optJSONObject("data");
        if (data == null) return l;
        Object[][] kinds = { { "gpsFirmwareVersion", GPS }, { "fontPackVersion", FONT }, { "uiPackVersion", UI } };
        for (Object[] k : kinds) {
            JSONObject o = data.optJSONObject((String) k[0]);
            if (o != null && o.optString("fileUrl").startsWith("https://"))
                l.add(new Published((Integer) k[1], o.optString("version"), o.optString("fileUrl"), o.optLong("fileSize")));
        }
        return l;
    }
}
