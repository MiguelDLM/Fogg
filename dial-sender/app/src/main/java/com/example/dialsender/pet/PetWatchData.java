package com.example.dialsender.pet;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/**
 * The data the watch's Mascota app reads ({@code firmware/apps/mascota/main.c}): a 128-byte header with
 * the pet's state, then the sprite to show, RGBA5658-RLE, scaled for the watch
 * ({@code art/pack_species.py}). Little-endian; offsets as the app's {@code data_read} counts them.
 * <pre>
 *   0   u32 magic "MAG1"           4   u16 format 1, u16 sprites 1
 *   8   u8 stage, form, flags, mood
 *   12  u8 weight, strength, u16 streak
 *   16  u16 best streak, u16 age in days
 *   20  u32 xp                     24  u32 day (since 1970) of this state
 *   28  u16 name[12]               52  u16 label[20]  (UTF-16, 0-terminated when shorter)
 *   92  sprite[0] {u32 offset, u16 w, u16 h, u32 kind_size}, 104 sprite[1] (unused, 0)
 *   116 12 bytes 0                 128 the sprite
 * </pre>
 * Pure Java: what goes into it is decided by the caller (labels come from resources).
 */
public final class PetWatchData {

    public static final int MAGIC = 0x3147414D;
    public static final int FORMAT = 1;
    public static final int HEADER = 128;
    static final int NAME_UNITS = 12, LABEL_UNITS = 20;
    static final int FLAG_CHUBBY = 1;
    /** RGBA5658-RLE: the firmware descriptor's kind (bit 5 alpha, bit 4 RLE). */
    static final int KIND_RGBA5658_RLE = 0x31;

    private PetWatchData() { }

    /**
     * The sprite that shows the pet as it is now. Baby and child have a chubby version; teen and adult show
     * the form they grew into, or the chubby one whenever they are chubby now, so that a lean adult who
     * stops walking visibly gains weight.
     */
    public static String spriteFor(PetEngine.State s) {
        switch (s.stage) {
            case EGG: return "egg";
            case BABY: return s.isChubby() ? "baby_chubby" : "baby";
            case CHILD: return s.isChubby() ? "child_chubby" : "child";
            default: {
                String stage = s.stage == PetEngine.Stage.TEEN ? "teen" : "adult";
                String form = s.isChubby() || s.form == PetEngine.Form.CHUBBY ? "chubby"
                        : s.form == PetEngine.Form.ATHLETIC ? "athletic" : "balanced";
                return stage + "_" + form;
            }
        }
    }

    /** The variant word of {@link #spriteFor}: null for the plain baby/child and the egg. */
    public static String variantOf(String sprite) {
        int i = sprite.indexOf('_');
        return i < 0 ? null : sprite.substring(i + 1);
    }

    public static byte[] encode(PetEngine.State s, long day, String name, String label,
                                int spriteW, int spriteH, byte[] sprite) {
        ByteBuffer b = ByteBuffer.allocate(HEADER + sprite.length).order(ByteOrder.LITTLE_ENDIAN);
        b.putInt(MAGIC);
        b.putShort((short) FORMAT);
        b.putShort((short) 1);
        b.put((byte) s.stage.ordinal());
        b.put((byte) s.form.ordinal());
        b.put((byte) (s.isChubby() ? FLAG_CHUBBY : 0));
        b.put((byte) clamp(s.mood));
        b.put((byte) clamp(s.weight));
        b.put((byte) clamp(s.strength));
        b.putShort((short) Math.min(0xFFFF, s.streak));
        b.putShort((short) Math.min(0xFFFF, s.bestStreak));
        b.putShort((short) Math.min(0xFFFF, s.ageDays));
        b.putInt(s.xp);
        b.putInt((int) day);
        putUtf16(b, name, NAME_UNITS);
        putUtf16(b, label, LABEL_UNITS);
        b.putInt(HEADER);
        b.putShort((short) spriteW);
        b.putShort((short) spriteH);
        b.putInt(sprite.length << 8 | KIND_RGBA5658_RLE);
        b.position(HEADER);
        b.put(sprite);
        return b.array();
    }

    /** At most {@code units - 1} UTF-16 units (never half a surrogate pair), then zeros. */
    static void putUtf16(ByteBuffer b, String s, int units) {
        String t = s == null ? "" : s;
        int n = Math.min(t.length(), units - 1);
        if (n > 0 && Character.isHighSurrogate(t.charAt(n - 1)))
            n--;
        for (int i = 0; i < units; i++)
            b.putShort((short) (i < n ? t.charAt(i) : 0));
    }

    private static int clamp(int v) {
        return Math.max(0, Math.min(100, v));
    }
}
