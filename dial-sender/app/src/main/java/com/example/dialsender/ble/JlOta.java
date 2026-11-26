package com.example.dialsender.ble;

import java.security.SecureRandom;
import java.util.Arrays;

/**
 * A firmware update over RCSP (GATT AE01 → watch, AE02 ← watch), without Android: the
 * transport is {@link Link}. One instance per connection; the watch's loader is a second
 * connection (see {@link Link#reconnect}).
 *
 * <p>What it does is what the original app's JieLi library does (BluetoothOTAManager), and the
 * first half — the watch running its normal firmware — was run against that firmware in the
 * emulator ({@code jlufw-emu/tests/rcsp.rs}), whose transcript {@code JlOtaTest} replays:
 * <ol>
 *   <li>challenge both ways ({@link JlAuth});</li>
 *   <li>{@code 03} device information: this watch keeps one copy of the firmware and needs a
 *       loader (type 8 = {@code 00 01 01});</li>
 *   <li>{@code E1}: where its file marker is (here 0, 0), {@code E2} with it: 0 = may update
 *       (the firmware only checks battery ≥ 20 %);</li>
 *   <li>the watch then asks: {@code E8} total size, {@code E5} (offset, length) pieces of the
 *       .ufw until (0, 0); it writes the update loader (from {@code ota.bin}) and checks its CRC;</li>
 *   <li>{@code E6}: 0x80 = continue in the loader, so {@code 0B} (BLE, reconnect by
 *       advertisement); the watch restarts into the loader, which advertises "JLOTA" and the
 *       old address;</li>
 *   <li>in the loader, again 1–3 and then {@code E3}, pieces ({@code E5}) of the whole image,
 *       {@code E6} = 0 and {@code E7} restart. This half follows the library; the loader was not
 *       executed.</li>
 * </ol>
 */
public final class JlOta {

    public interface Link {
        void write(byte[] bytes);

        /** Bytes of the update the watch has asked for, of how many it announced. */
        void progress(int stage, long done, long total);

        /** The watch is restarting into its loader; connect to it and call {@link #start()} on a new instance. */
        void reconnect(boolean byAdvertisement, byte[] bleAddress);

        /** Accepted: the watch restarts with the new firmware. */
        void done();

        void failed(int reason, int code);
    }

    public static final int STAGE_AUTH = 0, STAGE_LOADER = 1, STAGE_FIRMWARE = 2;

    public static final int FAIL_AUTH = 1, FAIL_STATUS = 2, FAIL_REFUSED = 3, FAIL_RESULT = 4, FAIL_ENTER = 5,
            FAIL_RANGE = 6;

    static final int OP_INFO = 0x03, OP_WAY = 0x0B, OP_MTU = 0xD1, OP_OFFSET = 0xE1, OP_INQUIRE = 0xE2,
            OP_ENTER = 0xE3, OP_BLOCK = 0xE5, OP_RESULT = 0xE6, OP_REBOOT = 0xE7, OP_SIZE = 0xE8;

    private enum State { CHALLENGE, PASS, ANSWER, INFO, OFFSET, INQUIRE, ENTER, BLOCKS, RESULT, WAY, OVER }

    private final byte[] ufw;
    private final Link link;
    private final SecureRandom random;
    private final Rcsp.Reader reader = new Rcsp.Reader();
    private State state = State.CHALLENGE;
    private byte[] challenge;
    private int sn;
    private Info info;
    private long sent, total;

    public JlOta(byte[] ufw, Link link, SecureRandom random) {
        this.ufw = ufw;
        this.link = link;
        this.random = random;
    }

    /** What the watch said about itself (command 03). */
    public static final class Info {
        public int version = -1, sdkType = -1;
        public boolean doubleBackup, needLoader, mandatory;
        public int singleBackupWay;
        public byte[] bleAddress;

        static Info parse(byte[] d) {
            Info in = new Info();
            for (int i = 0; i + 2 <= d.length; ) {
                int len = d[i] & 0xFF;
                if (len == 0 || i + 1 + len > d.length) {
                    break;
                }
                int type = d[i + 1] & 0xFF;
                byte[] v = Arrays.copyOfRange(d, i + 2, i + 1 + len);
                switch (type) {
                    case 5:
                        if (v.length >= 2) in.version = ((v[0] & 0xFF) << 8) | (v[1] & 0xFF);
                        break;
                    case 6:
                        if (v.length >= 1) in.sdkType = v[0] & 0xFF;
                        break;
                    case 8:
                        if (v.length >= 1) in.doubleBackup = v[0] == 1;
                        if (v.length >= 2) in.needLoader = v[1] == 1;
                        if (v.length >= 3) in.singleBackupWay = v[2] & 0xFF;
                        break;
                    case 9:
                        if (v.length >= 1) in.mandatory = v[0] == 1;
                        break;
                    case 0x11:
                        if (v.length >= 7) in.bleAddress = Arrays.copyOfRange(v, 1, 7);
                        break;
                    default:
                        break;
                }
                i += 1 + len;
            }
            return in;
        }
    }

    public Info info() {
        return info;
    }

    public void start() {
        challenge = JlAuth.challenge(random);
        state = State.CHALLENGE;
        link.progress(STAGE_AUTH, 0, 0);
        link.write(challenge);
    }

    /** A notification from AE02. */
    public void received(byte[] chunk) {
        switch (state) {
            case CHALLENGE:
                if (!JlAuth.proves(challenge, chunk)) {
                    fail(FAIL_AUTH, 0);
                    return;
                }
                state = State.PASS;
                link.write(JlAuth.PASS);
                return;
            case PASS: {
                byte[] r = JlAuth.reply(chunk);
                if (r == null) {
                    fail(FAIL_AUTH, 1);
                    return;
                }
                state = State.ANSWER;
                link.write(r);
                return;
            }
            case ANSWER:
                if (!JlAuth.isPass(chunk)) {
                    fail(FAIL_AUTH, 2);
                    return;
                }
                state = State.INFO;
                command(OP_INFO, new byte[]{(byte) 0xFF, (byte) 0xFF, (byte) 0xFF, (byte) 0xFF});
                return;
            case OVER:
                return;
            default:
                for (Rcsp p : reader.feed(chunk)) {
                    if (state == State.OVER) {
                        return;
                    }
                    if (p.isCommand()) {
                        fromWatch(p);
                    } else {
                        answer(p);
                    }
                }
        }
    }

    private void answer(Rcsp p) {
        if (p.status != 0) {
            fail(FAIL_STATUS, p.op << 8 | p.status);
            return;
        }
        switch (p.op) {
            case OP_INFO:
                if (state != State.INFO) return;
                info = Info.parse(p.data);
                state = State.OFFSET;
                command(OP_OFFSET, new byte[0]);
                break;
            case OP_OFFSET: {
                if (state != State.OFFSET || p.data.length < 6) return;
                int off = (int) be(p.data, 0, 4), len = (int) be(p.data, 4, 2);
                byte[] marker;
                if (off == 0 && len == 0) {
                    marker = new byte[]{0}; // the link: 0 = BLE
                } else if (off < 0 || off + len > ufw.length) {
                    fail(FAIL_RANGE, off);
                    return;
                } else {
                    marker = Arrays.copyOfRange(ufw, off, off + len);
                }
                state = State.INQUIRE;
                command(OP_INQUIRE, marker);
                break;
            }
            case OP_INQUIRE:
                if (state != State.INQUIRE) return;
                int can = p.data.length > 0 ? p.data[0] & 0xFF : 0xFF;
                if (can != 0) {
                    fail(FAIL_REFUSED, can);
                    return;
                }
                if (info.doubleBackup || (!info.needLoader && info.mandatory)) {
                    state = State.ENTER;
                    command(OP_ENTER, new byte[0]);
                } else if (info.needLoader) {
                    state = State.BLOCKS; // the watch asks for the loader on its own
                } else {
                    way();
                }
                break;
            case OP_ENTER:
                if (state != State.ENTER) return;
                int ok = p.data.length > 0 ? p.data[0] & 0xFF : 0xFF;
                if (ok != 0) {
                    fail(FAIL_ENTER, ok);
                    return;
                }
                state = State.BLOCKS;
                break;
            case OP_RESULT: {
                if (state != State.RESULT) return;
                int r = p.data.length > 0 ? p.data[0] & 0xFF : 0xFF;
                if (r == 0) {
                    state = State.OVER;
                    command(OP_REBOOT, new byte[]{0});
                    link.done();
                } else if (r == 0x80) {
                    sent = 0;
                    total = 0;
                    if (info.doubleBackup) {
                        state = State.ENTER;
                        command(OP_ENTER, new byte[0]);
                    } else {
                        way();
                    }
                } else {
                    fail(FAIL_RESULT, r);
                }
                break;
            }
            case OP_WAY:
                if (state != State.WAY) return;
                state = State.OVER;
                link.reconnect(p.data.length > 0 && p.data[0] == 1, info.bleAddress);
                break;
            default:
                break;
        }
    }

    private void fromWatch(Rcsp p) {
        switch (p.op) {
            case OP_SIZE:
                if (p.data.length >= 4) {
                    total = be(p.data, 0, 4);
                    sent = p.data.length >= 8 ? be(p.data, 4, 4) : 0;
                    link.progress(stage(), sent, total);
                }
                if (p.wantsAnswer()) link.write(Rcsp.response(p.op, p.sn, 0, new byte[0]));
                break;
            case OP_BLOCK: {
                if (p.data.length < 6) {
                    link.write(Rcsp.response(p.op, p.sn, 1, new byte[0]));
                    return;
                }
                int off = (int) be(p.data, 0, 4), len = (int) be(p.data, 4, 2);
                if (off == 0 && len == 0) {
                    link.write(Rcsp.response(p.op, p.sn, 0, new byte[0]));
                    state = State.RESULT;
                    command(OP_RESULT, new byte[0]);
                    return;
                }
                if (off < 0 || off + len > ufw.length) {
                    link.write(Rcsp.response(p.op, p.sn, 1, new byte[0]));
                    fail(FAIL_RANGE, off);
                    return;
                }
                link.write(Rcsp.response(p.op, p.sn, 0, Arrays.copyOfRange(ufw, off, off + len)));
                sent += len;
                link.progress(stage(), sent, total);
                break;
            }
            default:
                // D1 (the watch's receive size) and the rest: nothing to do; answer if asked.
                if (p.wantsAnswer()) link.write(Rcsp.response(p.op, p.sn, 0, new byte[0]));
                break;
        }
    }

    private int stage() {
        return info != null && info.needLoader ? STAGE_LOADER : STAGE_FIRMWARE;
    }

    private void way() {
        state = State.WAY;
        command(OP_WAY, new byte[]{0, 1}); // BLE; find the loader by its advertisement
    }

    private void command(int op, byte[] params) {
        sn = (sn + 1) & 0xFF;
        link.write(Rcsp.command(op, sn, params));
    }

    private void fail(int reason, int code) {
        state = State.OVER;
        link.failed(reason, code);
    }

    private static long be(byte[] b, int at, int n) {
        long v = 0;
        for (int i = 0; i < n; i++) {
            v = (v << 8) | (b[at + i] & 0xFF);
        }
        return v;
    }
}
