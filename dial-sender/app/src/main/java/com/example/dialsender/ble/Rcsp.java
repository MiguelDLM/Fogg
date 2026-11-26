package com.example.dialsender.ble;

import java.io.ByteArrayOutputStream;
import java.util.ArrayList;
import java.util.List;

/**
 * JieLi's RCSP packets, as the firmware parses them ({@code 0x604E21A}) and builds them
 * ({@code JL_CMD_send}, {@code JL_CMD_response_send}):
 * <pre>
 *   FE DC BA | flag | op | length (BE, 2) | payload | EF
 *   flag bit 7: command (else response); bit 6: the command wants an answer
 *   command payload:  sn | parameters
 *   response payload: status | sn | data
 * </pre>
 * The watch ignores a command whose sn repeats the previous one. Packets arrive through a byte
 * stream (the firmware gathers BLE writes in a ring buffer), so one may span notifications.
 */
public final class Rcsp {

    public static final int FLAG_COMMAND = 0x80;
    public static final int FLAG_WANTS_ANSWER = 0x40;

    public final int flag;
    public final int op;
    /** Commands: the sn; responses: the sn they answer. */
    public final int sn;
    /** Responses only. */
    public final int status;
    public final byte[] data;

    private Rcsp(int flag, int op, int sn, int status, byte[] data) {
        this.flag = flag;
        this.op = op;
        this.sn = sn;
        this.status = status;
        this.data = data;
    }

    public boolean isCommand() {
        return (flag & FLAG_COMMAND) != 0;
    }

    public boolean wantsAnswer() {
        return (flag & FLAG_WANTS_ANSWER) != 0;
    }

    public static byte[] command(int op, int sn, byte[] params) {
        ByteArrayOutputStream p = new ByteArrayOutputStream();
        p.write(sn);
        p.write(params, 0, params.length);
        return frame(FLAG_COMMAND | FLAG_WANTS_ANSWER, op, p.toByteArray());
    }

    public static byte[] response(int op, int sn, int status, byte[] data) {
        ByteArrayOutputStream p = new ByteArrayOutputStream();
        p.write(status);
        p.write(sn);
        p.write(data, 0, data.length);
        return frame(0, op, p.toByteArray());
    }

    private static byte[] frame(int flag, int op, byte[] payload) {
        byte[] f = new byte[payload.length + 8];
        f[0] = (byte) 0xFE;
        f[1] = (byte) 0xDC;
        f[2] = (byte) 0xBA;
        f[3] = (byte) flag;
        f[4] = (byte) op;
        f[5] = (byte) (payload.length >> 8);
        f[6] = (byte) payload.length;
        System.arraycopy(payload, 0, f, 7, payload.length);
        f[f.length - 1] = (byte) 0xEF;
        return f;
    }

    /** Gathers notifications and cuts them into packets. */
    public static final class Reader {
        private final ByteArrayOutputStream buf = new ByteArrayOutputStream();

        public List<Rcsp> feed(byte[] chunk) {
            buf.write(chunk, 0, chunk.length);
            byte[] b = buf.toByteArray();
            List<Rcsp> out = new ArrayList<>();
            int i = 0;
            while (true) {
                // Resynchronise on the header, as the firmware does.
                while (i + 3 <= b.length && !((b[i] & 0xFF) == 0xFE && (b[i + 1] & 0xFF) == 0xDC && (b[i + 2] & 0xFF) == 0xBA)) {
                    i++;
                }
                if (i + 7 > b.length) {
                    break;
                }
                int len = ((b[i + 5] & 0xFF) << 8) | (b[i + 6] & 0xFF);
                if (i + 8 + len > b.length) {
                    break;
                }
                if ((b[i + 7 + len] & 0xFF) == 0xEF && len >= 1) {
                    out.add(parse(b, i, len));
                    i += 8 + len;
                } else {
                    i += 1;
                }
            }
            buf.reset();
            buf.write(b, i, b.length - i);
            return out;
        }

        public void clear() {
            buf.reset();
        }
    }

    private static Rcsp parse(byte[] b, int at, int len) {
        int flag = b[at + 3] & 0xFF, op = b[at + 4] & 0xFF;
        int p = at + 7;
        if ((flag & FLAG_COMMAND) != 0) {
            byte[] d = new byte[len - 1];
            System.arraycopy(b, p + 1, d, 0, d.length);
            return new Rcsp(flag, op, b[p] & 0xFF, 0, d);
        }
        int status = b[p] & 0xFF;
        int sn = len >= 2 ? b[p + 1] & 0xFF : -1;
        byte[] d = new byte[Math.max(0, len - 2)];
        if (d.length > 0) {
            System.arraycopy(b, p + 2, d, 0, d.length);
        }
        return new Rcsp(flag, op, sn, status, d);
    }
}
