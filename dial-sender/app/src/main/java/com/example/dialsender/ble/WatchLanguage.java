package com.example.dialsender.ble;

import java.util.Locale;

/** Language codes of the watch (LANGUAGE 0x020F), from the firmware's own table. */
public final class WatchLanguage {

    private static final int[] CODES = {
            0x00, 0x01, 0x04, 0x05, 0x10, 0x16, 0x17, 0x18, 0x1B, 0x1C, 0x1D, 0x1E,
            0x24, 0x25, 0x28, 0x29, 0x30, 0x31,
    };
    private static final String[] TAGS = {
            "zh", "en", "ru", "es", "ja", "de", "fr", "it", "pt", "pl", "tr", "nl",
            "el", "cs", "ar", "th", "vi", "id",
    };

    private WatchLanguage() {
    }

    /** The language's own name, or the raw code if it is not one we know. */
    public static String name(int code) {
        for (int i = 0; i < CODES.length; i++) {
            if (CODES[i] == code) {
                Locale l = new Locale(TAGS[i]);
                String n = l.getDisplayLanguage(l);
                return n.isEmpty() ? TAGS[i] : n.substring(0, 1).toUpperCase(l) + n.substring(1);
            }
        }
        return String.format(Locale.US, "0x%02X", code);
    }

    /** Code for a phone language, or -1. */
    public static int codeFor(String language) {
        // Java's historical aliases
        String tag = "in".equals(language) ? "id" : language;
        for (int i = 0; i < TAGS.length; i++) {
            if (TAGS[i].equals(tag))
                return CODES[i];
        }
        return -1;
    }

    /**
     * Codes the watch offers: DEVICE_LANGUAGES is the current code, four unused
     * bytes, a count and that many codes.
     */
    static int[] parseOffered(byte[] body) {
        if (body.length < 6)
            return new int[0];
        int n = Math.min(body[5] & 0xFF, body.length - 6);
        int[] out = new int[n];
        for (int i = 0; i < n; i++)
            out[i] = body[6 + i] & 0xFF;
        return out;
    }
}
