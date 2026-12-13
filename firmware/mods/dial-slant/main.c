// Inclined numbers on the custom (.bin) watch face.
//
// The firmware lays every number out left to right on one row (sub_600b294: x += glyph width, y fixed)
// [L]. A dial marks a number element for this mod with a per-digit step in its descriptor bytes +18
// (ctx) and +19 (cty), as signed pixels: those bytes mean nothing to number elements (only animations
// and hands read them) [L]. A dial for a stock watch leaves them 0 and is drawn as before.
//
// For each marked element the mod hides it from the firmware's pass (type byte set to one the switch
// in dial_bin_draw skips, then restored) and draws it itself with the firmware's own glyph draw
// (fw_draw_image = sub_600b27a, as dial_bin_draw does) at
//     top-left of glyph i = anchor - (fx, fy) + (i - k) * (ctx, cty)
// where k is the glyph the anchor belongs to (first / middle / last for left / centre / right, the
// element's alnx) and (fx, fy) the anchor's place in that glyph. The glyphs themselves are pre-rotated
// in the dial's frames, so the number reads along the line. Values come from where dial_bin_draw reads
// them (fw_decomp: fw_6060000.c, dial_bin_draw cases 12, 13, 14, 36).
#include "fogg.h"

#define GUI 0x15BBF0u
#define CFG 0x158058u
#define RB(a) (*(volatile u8 *)(a))
#define RH(a) (*(volatile u16 *)(a))
#define RW(a) (*(volatile u32 *)(a))

#define DESC 0x1616C0u        // the loaded elements, 20 B each (docs/03 §2)
#define GLYPHS 0x161018u      // dial_bin_draw's per-element glyph table, 16 B per frame
#define SLOT_BASE 0x4A4000u   // the custom dial slot in external flash
#define HIDDEN 0x7Fu          // a type past the switch (type - 2 > 40): drawn by nobody
// The face is drawn at boot, so this hook runs then. For its first minute and a half it does
// nothing but hand over to the firmware: a fault in the drawing below can then never stop a boot,
// and the phone can always connect and send another dial.
#define QUIET_MS 90000u

enum { T_STEPS = 0x0E, T_PULSE = 0x0F, T_CALOR = 0x10, T_BATTP = 0x26 };

extern void orig_on_dial_draw(fw_widget_t *w);

static int number_type(u32 t)
{
    return t == T_STEPS || t == T_PULSE || t == T_CALOR || t == T_BATTP;
}

static int marked(u32 e)
{
    u32 d = DESC + e * 20;
    return number_type(RB(d + 15) & 0x7F) && (RB(d + 18) | RB(d + 19)) != 0;
}

// The custom dial is the current one and factory_dial_draw will draw it (its case 6) [L].
static int custom_dial_drawn(void)
{
    return RW(CFG + 1336) == 7 && RB(GUI + 2448) == 0 && RW(GUI + 1292) == 0;
}

// Decimal text of v into s (no sign), returns its length.
static int itoa10(u32 v, char *s)
{
    char t[12];
    int n = 0;
    do {
        t[n++] = (char)('0' + v % 10);
        v /= 10;
    } while (v != 0 && n < 11);
    for (int i = 0; i < n; i++) {
        s[i] = t[n - 1 - i];
    }
    return n;
}

static void draw_marked(u32 e)
{
    u32 d = DESC + e * 20;
    u32 type = RB(d + 15);
    u32 frames = RB(d + 14);
    // Only frames inside the dial's own size table (its header, read at load into GUI+1528).
    if (frames == 0 || frames > 24 || RH(d + 4) + frames > RH(GUI + 1528)) {
        return;
    }
    // The glyph table, built as dial_bin_draw builds it (fw_6060000.c, the loop before its switch).
    u32 sizes[24];
    fw_ext_flash_read(sizes, SLOT_BASE + 4 + RB(GUI + 1530) * 20 + (RH(d + 4) << 2), frames << 2);
    u32 kind = (type >> 2 & 32) | (RB(d + 17) << 2 & 24);
    u32 off = RW(d);
    int w = RH(d + 6), h = RH(d + 8);
    for (u32 i = 0; i < frames; i++) {
        u32 g = GLYPHS + i * 16;
        RW(g) = 0xFFFFFFFFu;
        RW(g + 4) = off;
        RH(g + 8) = (u16)w;
        RH(g + 10) = (u16)h;
        RW(g + 12) = (RW(g + 12) & ~56u) | kind;
        off += sizes[i];
    }

    // The value, as dial_bin_draw reads it.
    char s[12];
    int n;
    u32 t = type & 0x7F;
    if (t == T_STEPS) {
        n = itoa10(RW(CFG + 1416), s);
    } else if (t == T_PULSE) {
        n = itoa10(RB(CFG + 1429), s);
    } else if (t == T_CALOR) {
        n = itoa10(RW(CFG + 1424) / 1000, s);
    } else {
        n = itoa10(fw_battery_percent() & 0xFF, s);
        if (frames >= 11) {
            s[n++] = '%';
        }
    }

    int dx = (signed char)RB(d + 18), dy = (signed char)RB(d + 19);
    u32 aln = RB(d + 16);
    // k2 = twice the index of the anchor glyph; (fx, fy) = the anchor inside it.
    int k2 = (aln & FW_HCENTER) ? n - 1 : (aln & FW_RIGHT) ? 2 * (n - 1) : 0;
    int fx = (aln & FW_HCENTER) ? w / 2 : (aln & FW_RIGHT) ? w : 0;
    int fy = (aln & FW_VCENTER) ? h / 2 : (aln & FW_BOTTOM) ? h : 0;
    int x0 = (int)RH(d + 10) - fx, y0 = (int)RH(d + 12) - fy;
    for (int i = 0; i < n; i++) {
        u32 f = s[i] == '%' ? 10 : (u32)(s[i] - '0');
        if (f >= frames) {
            continue;
        }
        int m = 2 * i - k2;   // twice (i - k)
        fw_draw_image(x0 + (m * dx) / 2, y0 + (m * dy) / 2, (const fw_image_t *)(GLYPHS + f * 16), SLOT_BASE);
    }
}

void on_dial_draw(fw_widget_t *w)
{
    u32 (*volatile ticks)(void) = fw_ticks_ms;   // RAM code: called through a register
    if (ticks() < QUIET_MS || !custom_dial_drawn()) {
        orig_on_dial_draw(w);
        return;
    }
    u32 count = RB(GUI + 1530);
    if (count > 24) {
        count = 24;
    }
    u8 saved[24];
    u32 hidden = 0;   // bit per element hidden from the firmware's pass
    for (u32 e = 0; e < count; e++) {
        if (marked(e)) {
            u32 d = DESC + e * 20 + 15;
            saved[e] = RB(d);
            RB(d) = (u8)((saved[e] & 0x80) | HIDDEN);
            hidden |= 1u << e;
        }
    }
    orig_on_dial_draw(w);
    // Types back first, so nothing else ever sees the placeholder; then the marked numbers, on top.
    for (u32 e = 0; e < count; e++) {
        if (hidden & (1u << e)) {
            RB(DESC + e * 20 + 15) = saved[e];
        }
    }
    for (u32 e = 0; e < count; e++) {
        if (hidden & (1u << e)) {
            draw_marked(e);
        }
    }
}
