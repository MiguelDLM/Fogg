package com.example.dialsender.ble;

import android.app.Notification;
import android.content.Context;
import android.content.SharedPreferences;
import android.os.Bundle;
import android.os.Parcelable;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/**
 * Quick replies to text messages, answered from the watch.
 *
 * Checked against the V006 firmware: the list goes with SMS_QUICK_REPLY_CONTENT
 * (0x0409) and op CREATE (RESET only empties it), 61 bytes per reply (id, then
 * 60 of UTF-8), five at most. The watch offers them under a notification that
 * carries a phone number, which only NOTIFICATION2 (0x040A) has room for. The
 * one chosen comes back as DEVICE_SMS_QUICK_REPLY (0x0607): id, then the number
 * in ASCII; sending the text is the phone's job.
 */
public final class SmsReplies {
    public static final String PREF = "sms_quick_replies";
    public static final int MAX = 5;
    static final int TEXT = 60;

    private SmsReplies() {
    }

    public static List<String> load(Context c) {
        List<String> l = new ArrayList<>();
        String s = c.getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE).getString(PREF, "");
        for (String x : s.split("\n")) {
            if (!x.trim().isEmpty() && l.size() < MAX) l.add(x.trim());
        }
        return l;
    }

    public static void save(Context c, List<String> l) {
        SharedPreferences p = c.getSharedPreferences("dial_sender_prefs", Context.MODE_PRIVATE);
        p.edit().putString(PREF, String.join("\n", l)).apply();
    }

    /** The payload of 0x0409: ids from 1. */
    public static byte[] encode(List<String> replies) {
        int n = Math.min(MAX, replies.size());
        byte[] out = new byte[n * (TEXT + 1)];
        for (int i = 0; i < n; i++) {
            out[i * (TEXT + 1)] = (byte) (i + 1);
            byte[] t = utf8(replies.get(i), TEXT);
            System.arraycopy(t, 0, out, i * (TEXT + 1) + 1, t.length);
        }
        return out;
    }

    /** At most {@code max} bytes, without cutting a character. */
    static byte[] utf8(String s, int max) {
        byte[] b = s.getBytes(StandardCharsets.UTF_8);
        if (b.length <= max) return b;
        int n = max;
        while (n > 0 && (b[n] & 0xC0) == 0x80) n--;
        byte[] o = new byte[n];
        System.arraycopy(b, 0, o, 0, n);
        return o;
    }

    /** 0x0607: which reply, and to whom. */
    public static final class Chosen {
        public final int id;
        public final String number;

        Chosen(int id, String number) {
            this.id = id;
            this.number = number;
        }
    }

    public static Chosen parse(byte[] body) {
        if (body == null || body.length < 2) return null;
        String number = new String(body, 1, body.length - 1, StandardCharsets.US_ASCII).trim();
        int z = number.indexOf('\0');
        if (z >= 0) number = number.substring(0, z);
        return number.isEmpty() ? null : new Chosen(body[0] & 0xFF, number);
    }

    /** A sender's number, when the notification names one. */
    public static String number(Notification n) {
        Bundle x = n.extras;
        List<String> uris = new ArrayList<>();
        Object people = x.get(Notification.EXTRA_PEOPLE_LIST);
        if (people instanceof ArrayList) {
            for (Object p : (ArrayList<?>) people) {
                if (android.os.Build.VERSION.SDK_INT >= 28 && p instanceof android.app.Person
                        && ((android.app.Person) p).getUri() != null)
                    uris.add(((android.app.Person) p).getUri());
            }
        }
        String[] legacy = x.getStringArray(Notification.EXTRA_PEOPLE);
        if (legacy != null) uris.addAll(java.util.Arrays.asList(legacy));
        for (String u : uris) {
            if (u != null && u.startsWith("tel:")) return clean(android.net.Uri.decode(u.substring(4)));
        }
        CharSequence title = x.getCharSequence(Notification.EXTRA_TITLE);
        return title != null && isNumber(title.toString()) ? clean(title.toString()) : "";
    }

    static boolean isNumber(String s) {
        String c = clean(s);
        return c.length() >= 3 && c.replace("+", "").chars().allMatch(Character::isDigit);
    }

    static String clean(String s) {
        return s.replaceAll("[\\s\\-().]", "");
    }

    @SuppressWarnings("unused")
    private static Parcelable unused;
}
