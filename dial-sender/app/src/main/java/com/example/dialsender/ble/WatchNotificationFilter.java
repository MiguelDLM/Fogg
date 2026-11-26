package com.example.dialsender.ble;

/**
 * The watch's own notification filter (NOTIFICATION_REMINDER 0x0214).
 *
 * One bit per application of a table built into the firmware: entry n owns bit
 * n + 1. It only looks at categories 1 (calls) and 2; what this app forwards as
 * a message goes through with category 127, which is never filtered. So the
 * bits cannot replace the phone's own per-app list — but one that is off does
 * silence the calls of that application, whatever the phone thinks. The app
 * keeps every bit on and does the filtering itself.
 *
 * The four bytes are written most significant first and read back least
 * significant first.
 */
public final class WatchNotificationFilter {

    /** What the firmware ships: every listed application on. */
    static final int ALL_ON = 0x7FFFFFFE;

    /** Android identifiers of the table, as prefixes; first match wins. */
    private static final String[] ANDROID = {
            "com.android.mobilephone", "com.android.mms", "com.android.email", "com.skype.raider",
            "com.facebook.katana", "com.whatsapp", "jp.naver.line.android", "com.instagram.android",
            "com.kakao.talk", "com.google.android.gm", "com.twitter.android", "com.linkedin.android",
            "com.sina.weibo", "com.tencent.mobileqq", "com.tencent.mm", "com.facebook.orca",
            "org.telegram.messenger", "kr.co.vcnc.android.couple", "com.nhn.android.navercafe",
            "com.google.android.youtube", "com.netflix.mediaclient", "com.sm.tiktoktool",
            "com.snapchat.android", "com.amazon.mShop.android.shopping", "com.netflix.mediaclient",
            "com.ubercab", "com.google.android.apps.maps", "com.Slack", "com.discord",
            "com.sm.tiktoktool", "com.nhncorp.m2app",
    };

    private WatchNotificationFilter() {
    }

    /** Bit number for a package, or -1 when the watch does not know it. */
    static int bitFor(String packageName) {
        for (int i = 0; i < ANDROID.length; i++) {
            if (packageName.startsWith(ANDROID[i]))
                return i + 1;
        }
        return -1;
    }

    static int decode(byte[] body) {
        return (body[0] & 0xFF) | (body[1] & 0xFF) << 8 | (body[2] & 0xFF) << 16 | (body[3] & 0xFF) << 24;
    }

    static byte[] encode(int mask) {
        return new byte[] { (byte) (mask >> 24), (byte) (mask >> 16), (byte) (mask >> 8), (byte) mask };
    }

    /** Whether some application's calls would be dropped by the watch. */
    static boolean blocksSomething(int mask) {
        return (mask & ALL_ON) != ALL_ON;
    }
}
