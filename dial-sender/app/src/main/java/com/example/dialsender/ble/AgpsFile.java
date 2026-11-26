package com.example.dialsender.ble;

import java.nio.ByteBuffer;

/**
 * The satellite forecast the watch takes over AGPS_FILE (0x0702).
 *
 * Which file depends on mAGpsType, the byte the watch reports in 0x0301. The
 * Kronos Thunder reports 9 and carries a decoder for one format only: 24 bytes
 * of header, then a block per constellation of {@code type u8, length u32 BE},
 * each opening with {@code 1, constellation, start u32 BE (GPS seconds), slots,
 * hours per slot}. Before a workout the watch picks the slot that covers the
 * current time, turns it into RTCM ephemerides and feeds them to the GPS chip.
 * Anything else it stores without complaint and then finds nothing in it.
 */
public final class AgpsFile {
    /** UC6228 / CC1165W, what the Kronos Thunder declares. */
    public static final int TYPE_6228 = 9;
    /** Size of the flash region the watch keeps it in. */
    public static final int MAX_SIZE = 0x80000;

    private static final long GPS_EPOCH = 315964800L;      // 1980-01-06
    private static final long BEIDOU_EPOCH = 1136073600L;  // 2006-01-01
    private static final int BEIDOU = 3;

    private AgpsFile() {
    }

    /** Where the original app gets the file for a type, or null if it is not a plain download. */
    public static String url(int type) {
        switch (type) {
            case 1:
                return "http://wepodownload.mediatek.com/EPO_GR_3_1.DAT";
            case 2:
                return "https://alp.u-blox.com/current_1d.alp";
            case 8:
                return "https://sma-product.oss-accelerate.aliyuncs.com/a-gps/file_info_7dv5_lto.brm";
            case TYPE_6228:
                return "https://api-oss.iot-solution.net/a-gps/f1e1G7C7J7.pgl";
            default:
                return null;
        }
    }

    /**
     * Unix time the file stops being useful, or 0 when the watch would find
     * nothing in it: wrong format, truncated, or not covering {@code now}.
     */
    public static long validUntil(byte[] file, long now) {
        long until = 0;
        int at = 24;
        ByteBuffer b = ByteBuffer.wrap(file);
        while (at + 5 <= file.length) {
            long length = b.getInt(at + 1) & 0xFFFFFFFFL;
            int body = at + 5;
            if (length < 10 || body + length > file.length || file[body] != 1) return 0;
            int constellation = file[body + 1];
            long start = (b.getInt(body + 2) & 0xFFFFFFFFL) + (constellation == BEIDOU ? BEIDOU_EPOCH : GPS_EPOCH);
            long end = start + (file[body + 6] & 0xFFL) * (file[body + 7] & 0xFFL) * 3600L;
            if (now < start || now >= end) return 0;
            until = until == 0 ? end : Math.min(until, end);
            at = (int) (body + length);
        }
        return at == file.length ? until : 0;
    }

    /** AGPS_PREREQUISITE (0x0220): longitude, latitude and metres, little endian. */
    public static byte[] position(float longitude, float latitude, int altitude) {
        return ByteBuffer.allocate(10).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                .putFloat(longitude).putFloat(latitude).putShort((short) altitude).array();
    }
}
