package com.example.dialsender.ble;

import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * The watch's original firmware, from the manufacturer's own update server, as the official app gets it
 * for "Repair firmware" ({@code FirmwareRepairJActivity.checkFirmware} in {@code com.szabh.smable3}):
 * a form POST to {@code /ble_firmware_version/latest} answers the newest {@code .ufw} for a model, and the
 * file is a plain HTTPS download. Verified on 2026-11-30 for the Kronos Thunder (the file is byte-for-byte
 * the {@code ..._ota_release_2406261037.ufw} the project uses; docs/protocols/06-OTA-FIRMWARE.md §13).
 *
 * <p>Privacy: the official app also sends the watch's MAC address; this sends it empty (the server
 * answers the same). What goes out is the model ({@code bleName}, {@code flag}) and nothing about the
 * user. No account, no token.
 *
 * <p>Network calls block: run them off the main thread.
 */
public final class VendorFirmware {
    public static final String API = "https://api.iot-solution.net/kotlinweb/ble_firmware_version/latest";
    /** Where the server keeps the files; any other host is refused. */
    public static final String FILE_HOST = "api-oss.iot-solution.net";
    /** Bigger than any firmware of these watches (the Thunder's is 2,003,744 B). */
    public static final int MAX_SIZE = 8 * 1024 * 1024;

    private VendorFirmware() {}

    /** What the server says the latest firmware is. */
    public static final class Info {
        public final String fileName;
        public final int fileSize;
        public final String fileUrl;
        public final String version;

        Info(String fileName, int fileSize, String fileUrl, String version) {
            this.fileName = fileName;
            this.fileSize = fileSize;
            this.fileUrl = fileUrl;
            this.version = version;
        }
    }

    /** The server's answer could not be used: {@code code} is the server's, or -1. */
    public static final class Failure extends IOException {
        public final int code;
        /** The server answered, and it has no firmware for this model (e.g. the AuraFit Explorer). */
        public final boolean noFirmware;

        public Failure(int code, String message) {
            this(code, message, false);
        }

        public Failure(int code, String message, boolean noFirmware) {
            super(message);
            this.code = code;
            this.noFirmware = noFirmware;
        }
    }

    /** The form the official app sends, minus the MAC. {@code version} 0 asks for the latest. */
    public static Map<String, String> form(String bleName, String flag) {
        Map<String, String> m = new LinkedHashMap<>();
        m.put("bleName", bleName);
        m.put("flag", flag);
        m.put("version", "0");
        m.put("androidVersion", "1.0");
        m.put("appPlatform", "0");
        m.put("macAddress", "");
        m.put("projectId", "2");
        m.put("uiPackVersion", "0.0.1");
        m.put("valid", "N");
        return m;
    }

    static String encode(Map<String, String> form) {
        StringBuilder sb = new StringBuilder();
        try {
            for (Map.Entry<String, String> e : form.entrySet()) {
                if (sb.length() > 0) sb.append('&');
                sb.append(URLEncoder.encode(e.getKey(), "UTF-8")).append('=')
                        .append(URLEncoder.encode(e.getValue(), "UTF-8"));
            }
        } catch (java.io.UnsupportedEncodingException ignored) {
        }
        return sb.toString();
    }

    /** Only an HTTPS file on the manufacturer's file host, named like a firmware. */
    public static boolean allowedUrl(String url) {
        try {
            URL u = new URL(url);
            return "https".equals(u.getProtocol()) && FILE_HOST.equalsIgnoreCase(u.getHost())
                    && u.getPath().toLowerCase(java.util.Locale.ROOT).endsWith(".ufw");
        } catch (Exception e) {
            return false;
        }
    }

    /** The server's JSON: {"code":0,"data":{fileName,fileSize,fileUrl,version,…}} or an error code. */
    public static Info parse(String json) throws Failure {
        JSONObject o;
        try {
            o = new JSONObject(json);
        } catch (Exception e) {
            throw new Failure(-1, "unexpected answer");
        }
        int code = o.optInt("code", -1);
        JSONObject d = o.optJSONObject("data");
        if (code != 0 || d == null) {
            String m = o.optString("mesg", "");
            throw new Failure(code, m.isEmpty() ? "no firmware for this model" : m, true);
        }
        Info i = new Info(d.optString("fileName", ""), d.optInt("fileSize", 0), d.optString("fileUrl", ""),
                d.optString("version", ""));
        if (!allowedUrl(i.fileUrl) || i.fileSize <= 0 || i.fileSize > MAX_SIZE) {
            throw new Failure(-1, "the server pointed to an unexpected file");
        }
        return i;
    }

    /** Asks the manufacturer's server for the latest firmware of this model. */
    public static Info latest(String bleName, String flag) throws IOException {
        HttpURLConnection c = (HttpURLConnection) new URL(API).openConnection();
        try {
            c.setRequestMethod("POST");
            c.setConnectTimeout(15000);
            c.setReadTimeout(20000);
            c.setDoOutput(true);
            c.setRequestProperty("Content-Type", "application/x-www-form-urlencoded; charset=UTF-8");
            byte[] body = encode(form(bleName, flag)).getBytes(StandardCharsets.UTF_8);
            try (OutputStream out = c.getOutputStream()) {
                out.write(body);
            }
            if (c.getResponseCode() != 200) throw new Failure(-1, "HTTP " + c.getResponseCode());
            try (InputStream in = c.getInputStream()) {
                return parse(new String(readAll(in, 64 * 1024), StandardCharsets.UTF_8));
            }
        } finally {
            c.disconnect();
        }
    }

    public interface Progress {
        void onProgress(long done, long total);
    }

    /** Downloads the file: exactly {@code info.fileSize} bytes or a failure. */
    public static byte[] download(Info info, Progress progress) throws IOException {
        if (!allowedUrl(info.fileUrl)) throw new Failure(-1, "the server pointed to an unexpected file");
        HttpURLConnection c = (HttpURLConnection) new URL(info.fileUrl).openConnection();
        try {
            c.setInstanceFollowRedirects(false);
            c.setConnectTimeout(15000);
            c.setReadTimeout(30000);
            if (c.getResponseCode() != 200) throw new Failure(-1, "HTTP " + c.getResponseCode());
            ByteArrayOutputStream out = new ByteArrayOutputStream(info.fileSize);
            byte[] buf = new byte[16 * 1024];
            try (InputStream in = c.getInputStream()) {
                int n;
                while ((n = in.read(buf)) > 0) {
                    out.write(buf, 0, n);
                    if (out.size() > info.fileSize) throw new Failure(-1, "the file is bigger than announced");
                    if (progress != null) progress.onProgress(out.size(), info.fileSize);
                }
            }
            if (out.size() != info.fileSize) throw new Failure(-1, "incomplete download");
            return out.toByteArray();
        } finally {
            c.disconnect();
        }
    }

    private static byte[] readAll(InputStream in, int max) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[4096];
        int n;
        while ((n = in.read(buf)) > 0) {
            out.write(buf, 0, n);
            if (out.size() > max) throw new Failure(-1, "answer too long");
        }
        return out.toByteArray();
    }
}
