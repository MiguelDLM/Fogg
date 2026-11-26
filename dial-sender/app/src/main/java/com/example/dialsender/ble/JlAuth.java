package com.example.dialsender.ble;

import java.security.SecureRandom;
import java.util.Arrays;

/**
 * The challenge the watch asks before it takes any RCSP command (firmware updates).
 *
 * <p>Until it passes, every write to AE01 goes to the firmware's authentication code
 * ({@code 0x6080998}) instead of the protocol: a command is silently dropped. The exchange,
 * run against the firmware in the emulator ({@code jlufw-emu/tests/rcsp.rs}):
 * <pre>
 *   phone [00 + 16 random]       watch [01 + E1(random)]     the watch proves itself
 *   phone [02 'p' 'a' 's' 's']   watch [00 + 16 random]
 *   phone [01 + E1(random)]      watch [02 'p' 'a' 's' 's']  the phone proved itself
 * </pre>
 * E1 is Bluetooth's authentication function (SAFER+, Core spec Vol 2 Part H §6.3), written
 * here from the specification. The firmware calls it as {@code function_E1(SYS+150, rand,
 * SYS+436, out)} with fixed values: the key {@link #KEY} (copied from {@code 0x610D550}) and the
 * six-byte "address" {@link #ADDRESS} ({@code .data}). The update loader inside {@code ota.bin}
 * holds the same two values. Checked against the firmware's own results: {@code JlAuthTest}.
 */
public final class JlAuth {

    static final byte[] KEY = hex("06775f87918dd423005df1d8cf0c142b");
    static final byte[] ADDRESS = hex("112233332211");
    static final byte[] PASS = {2, 'p', 'a', 's', 's'};

    private JlAuth() {
    }

    /** The answer to a challenge: E1(KEY, challenge, ADDRESS). */
    public static byte[] answer(byte[] challenge) {
        return e1(KEY, challenge, ADDRESS);
    }

    /** [00 + 16 random bytes]: our challenge. */
    public static byte[] challenge(SecureRandom random) {
        byte[] r = new byte[17];
        random.nextBytes(r);
        r[0] = 0;
        return r;
    }

    /** Whether {@code reply} ([01 + 16]) answers {@code challenge} ([00 + 16]). */
    public static boolean proves(byte[] challenge, byte[] reply) {
        if (reply == null || reply.length != 17 || reply[0] != 1) {
            return false;
        }
        byte[] want = answer(Arrays.copyOfRange(challenge, 1, 17));
        return Arrays.equals(want, Arrays.copyOfRange(reply, 1, 17));
    }

    /** What to send for a packet of the exchange, or null when nothing is due. */
    public static byte[] reply(byte[] fromWatch) {
        if (fromWatch != null && fromWatch.length == 17 && fromWatch[0] == 0) {
            byte[] out = new byte[17];
            out[0] = 1;
            System.arraycopy(answer(Arrays.copyOfRange(fromWatch, 1, 17)), 0, out, 1, 16);
            return out;
        }
        return null;
    }

    public static boolean isPass(byte[] d) {
        return Arrays.equals(d, PASS);
    }

    // ------------------------------------------------------------------ E1 / SAFER+

    private static final int[] EXP = new int[256];
    private static final int[] LOG = new int[256];
    /** Bytes combined by XOR (the others by addition) in SAFER+'s key layers. */
    private static final boolean[] XOR = new boolean[16];
    private static final int[] SHUFFLE = {8, 11, 12, 15, 2, 1, 6, 5, 10, 9, 14, 13, 0, 7, 4, 3};
    /** E1's key offset: K~[i] = K[i] + OFF[i] or K[i] ^ OFF[i]. */
    private static final int[] OFF = {233, 229, 223, 193, 179, 167, 149, 131, 233, 229, 223, 193, 179, 167, 149, 131};
    private static final boolean[] OFF_ADD = new boolean[16];

    static {
        int v = 1;
        for (int i = 0; i < 256; i++) {
            EXP[i] = v == 256 ? 0 : v;
            v = (v * 45) % 257;
        }
        for (int i = 0; i < 256; i++) {
            LOG[EXP[i]] = i;
        }
        for (int i : new int[]{0, 3, 4, 7, 8, 11, 12, 15}) {
            XOR[i] = true;
        }
        for (int i : new int[]{0, 2, 4, 6, 9, 11, 13, 15}) {
            OFF_ADD[i] = true;
        }
    }

    static byte[] e1(byte[] key, byte[] rand, byte[] address) {
        int[] k = u(key);
        int[] r = u(rand);
        int[] kt = new int[16];
        for (int i = 0; i < 16; i++) {
            kt[i] = OFF_ADD[i] ? (k[i] + OFF[i]) & 0xFF : k[i] ^ OFF[i];
        }
        int[] a = ar(k, r, false);
        int[] t = new int[16];
        for (int i = 0; i < 16; i++) {
            t[i] = ((a[i] ^ r[i]) + (address[i % address.length] & 0xFF)) & 0xFF;
        }
        int[] out = ar(kt, t, true);
        byte[] b = new byte[16];
        for (int i = 0; i < 16; i++) {
            b[i] = (byte) out[i];
        }
        return b;
    }

    /** SAFER+ encryption, 8 rounds; Ar' (prime) adds the input again before round 3. */
    private static int[] ar(int[] key, int[] in, boolean prime) {
        int[][] ks = schedule(key);
        int[] x = in.clone();
        for (int round = 0; round < 8; round++) {
            if (prime && round == 2) {
                for (int i = 0; i < 16; i++) {
                    x[i] = XOR[i] ? x[i] ^ in[i] : (x[i] + in[i]) & 0xFF;
                }
            }
            x = mix(x, ks[2 * round], true);
            for (int i = 0; i < 16; i++) {
                x[i] = XOR[i] ? EXP[x[i]] : LOG[x[i]];
            }
            x = mix(x, ks[2 * round + 1], false);
            x = pht(x);
        }
        return mix(x, ks[16], true);
    }

    private static int[] mix(int[] x, int[] k, boolean xorFirst) {
        int[] y = new int[16];
        for (int i = 0; i < 16; i++) {
            y[i] = XOR[i] == xorFirst ? x[i] ^ k[i] : (x[i] + k[i]) & 0xFF;
        }
        return y;
    }

    /** Four levels of pseudo-Hadamard transforms with the "Armenian shuffle" between them. */
    private static int[] pht(int[] x) {
        int[] y = x.clone();
        for (int level = 0; level < 4; level++) {
            int[] z = new int[16];
            for (int i = 0; i < 8; i++) {
                int a = y[2 * i], b = y[2 * i + 1];
                z[2 * i] = (2 * a + b) & 0xFF;
                z[2 * i + 1] = (a + b) & 0xFF;
            }
            y = z;
            if (level < 3) {
                int[] s = new int[16];
                for (int i = 0; i < 16; i++) {
                    s[i] = y[SHUFFLE[i]];
                }
                y = s;
            }
        }
        return y;
    }

    /** 17 round keys: the key plus a parity byte, rotated 3 bits per round, plus a bias. */
    private static int[][] schedule(int[] key) {
        int[] k = new int[17];
        System.arraycopy(key, 0, k, 0, 16);
        for (int i = 0; i < 16; i++) {
            k[16] ^= k[i];
        }
        int[][] out = new int[17][];
        out[0] = Arrays.copyOf(k, 16);
        for (int p = 2; p <= 17; p++) {
            for (int i = 0; i < 17; i++) {
                k[i] = ((k[i] << 3) | (k[i] >> 5)) & 0xFF;
            }
            int[] sub = new int[16];
            for (int i = 0; i < 16; i++) {
                int bias = EXP[EXP[(17 * p + i + 1) & 0xFF]];
                sub[i] = (k[(p - 1 + i) % 17] + bias) & 0xFF;
            }
            out[p - 1] = sub;
        }
        return out;
    }

    private static int[] u(byte[] b) {
        int[] r = new int[b.length];
        for (int i = 0; i < b.length; i++) {
            r[i] = b[i] & 0xFF;
        }
        return r;
    }

    static byte[] hex(String s) {
        byte[] b = new byte[s.length() / 2];
        for (int i = 0; i < b.length; i++) {
            b[i] = (byte) Integer.parseInt(s.substring(2 * i, 2 * i + 2), 16);
        }
        return b;
    }
}
