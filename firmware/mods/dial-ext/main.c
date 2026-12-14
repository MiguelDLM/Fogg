// Extensions of the custom (.bin) watch face, for dials made for them. A dial for a stock watch uses
// none of them and is drawn as before.
//
// 1. Inclined numbers. The firmware lays every number out left to right on one row (sub_600b294:
//    x += glyph width, y fixed) [L]. A dial marks a number element for this mod with a per-digit step
//    in its descriptor bytes +18 (ctx) and +19 (cty), as signed pixels: those bytes mean nothing to
//    number elements (only animations and hands read them) [L]. The mod hides each marked element
//    from the firmware's pass (type byte set to one the switch in dial_bin_draw skips, then restored)
//    and draws it itself, in its place in the dial's order (see on_dial_draw), with the firmware's own glyph draw (fw_draw_image = sub_600b27a, as
//    dial_bin_draw does) at
//        top-left of glyph i = anchor - (fx, fy) + (i - k) * (ctx, cty)
//    where k is the glyph the anchor belongs to (first / middle / last for left / centre / right, the
//    element's alnx) and (fx, fy) the anchor's place in that glyph. The glyphs are pre-rotated in the
//    dial's frames. Values come from where dial_bin_draw reads them (fw_decomp: fw_6060000.c,
//    dial_bin_draw cases 12, 13, 14, 36).
//
// 2. Second time zone. Element types ZONE_* (0x30..0x36; 0x35 / 0x36 are an hour / minute hand) are past dial_bin_draw's switch (type - 2 >
//    40), so the stock firmware draws nothing for them [L]. The mod draws them after the firmware,
//    with the time of the first city of the watch's world clock (0407 list at CFG+4338, 68 B each,
//    count at CFG+4882; the entry with bit 7 of byte 0 is the watch's own clock and is skipped). The
//    city's time is computed as the World Clock app does (sub_6071f56) [L]:
//        local minutes - (GUI+684) / 60000 + (signed) offset quarter-hours * 15
//    where GUI+684 is the watch's UTC offset in ms (CFG+83 quarter-hours * 900000, fw_603c000.c).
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
#define CLOCKS (CFG + 4338u)  // world clock list, 68 B per city
#define CLOCK_COUNT (CFG + 4882u)
// The face is drawn at boot, so this hook runs then. For its first minute and a half it does
// nothing but hand over to the firmware: a fault in the drawing below can then never stop a boot,
// and the phone can always connect and send another dial.
#define QUIET_MS 90000u

enum { T_STEPS = 0x0E, T_PULSE = 0x0F, T_CALOR = 0x10, T_BATTP = 0x26 };
enum { ZONE_HOUR = 0x30, ZONE_MIN = 0x31, ZONE_AMPM = 0x32, ZONE_DAY = 0x33, ZONE_NAME = 0x34,
       ZONE_ARMH = 0x35, ZONE_ARMM = 0x36 };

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

static int zone_type(u32 t)
{
    return t >= ZONE_HOUR && t <= ZONE_ARMM;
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

// The glyph table for element d, built as dial_bin_draw builds it (fw_6060000.c, the loop before its
// switch). Returns the frame count, or 0 when the element's frames are not inside the dial.
static u32 load_glyphs(u32 d)
{
    u32 frames = RB(d + 14);
    if (frames == 0 || frames > 24 || RH(d + 4) + frames > RH(GUI + 1528)) {
        return 0;
    }
    u32 sizes[24];
    fw_ext_flash_read(sizes, SLOT_BASE + 4 + RB(GUI + 1530) * 20 + (RH(d + 4) << 2), frames << 2);
    u32 kind = (RB(d + 15) >> 2 & 32) | (RB(d + 17) << 2 & 24);
    u32 off = RW(d);
    for (u32 i = 0; i < frames; i++) {
        u32 g = GLYPHS + i * 16;
        RW(g) = 0xFFFFFFFFu;
        RW(g + 4) = off;
        RH(g + 8) = RH(d + 6);
        RH(g + 10) = RH(d + 8);
        RW(g + 12) = (RW(g + 12) & ~56u) | kind;
        off += sizes[i];
    }
    return frames;
}

// Frames f[0..n) of element d along the step (dx, dy) from its anchor (see the top of the file).
static void draw_glyphs(u32 d, const u8 *f, int n, u32 frames, int dx, int dy)
{
    int w = RH(d + 6), h = RH(d + 8);
    u32 aln = RB(d + 16);
    // k2 = twice the index of the anchor glyph; (fx, fy) = the anchor inside it.
    int k2 = (aln & FW_HCENTER) ? n - 1 : (aln & FW_RIGHT) ? 2 * (n - 1) : 0;
    int fx = (aln & FW_HCENTER) ? w / 2 : (aln & FW_RIGHT) ? w : 0;
    int fy = (aln & FW_VCENTER) ? h / 2 : (aln & FW_BOTTOM) ? h : 0;
    int x0 = (int)RH(d + 10) - fx, y0 = (int)RH(d + 12) - fy;
    for (int i = 0; i < n; i++) {
        if (f[i] >= frames) {
            continue;
        }
        int m = 2 * i - k2;   // twice (i - k)
        fw_draw_image(x0 + (m * dx) / 2, y0 + (m * dy) / 2, (const fw_image_t *)(GLYPHS + f[i] * 16), SLOT_BASE);
    }
}

static void draw_marked(u32 e)
{
    u32 d = DESC + e * 20;
    u32 frames = load_glyphs(d);
    if (frames == 0) {
        return;
    }
    // The value, as dial_bin_draw reads it.
    char s[12];
    int n;
    u32 t = RB(d + 15) & 0x7F;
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
    u8 f[12];
    for (int i = 0; i < n; i++) {
        f[i] = s[i] == '%' ? 10 : (u8)(s[i] - '0');
    }
    draw_glyphs(d, f, n, frames, (signed char)RB(d + 18), (signed char)RB(d + 19));
}

// The first city of the world clock that is not the watch's own clock, or 0.
static u32 first_city(void)
{
    u32 n = RB(CLOCK_COUNT);
    if (n > 8) {
        n = 8;
    }
    for (u32 i = 0; i < n; i++) {
        u32 c = CLOCKS + i * 68;
        if ((RB(c) & 0x80) == 0) {
            return c;
        }
    }
    return 0;
}

// The bits of the float num / den (num < 2^20, den <= 16), without floating point: the hands' angle
// in degrees as sub_600b484 returns it.
static u32 fbits(u32 num, u32 den)
{
    if (num == 0) {
        return 0;
    }
    int k = 0;
    while ((num << k) / den < (1u << 23)) {
        k++;
    }
    u32 q = (num << k) / den;   // 2^23 <= q < 2^24
    return (u32)(127 + 23 - k) << 23 | (q & 0x7FFFFFu);
}

// A hand of the second zone (ZONE_ARMH / ZONE_ARMM), drawn as dial_bin_draw draws BLK_ARMH / ARMM
// (its cases 1 and 2): fw_draw_hand at the element's position, angle in degrees, pivot x = cty and
// pivot y = height - 1 - ctx in the image [L]. m = the zone's minutes of the day.
static void draw_zone_hand(u32 d, u32 t, int m)
{
    u32 frames = load_glyphs(d);
    if (frames == 0) {
        return;
    }
    u32 angle = t == ZONE_ARMH ? fbits((u32)((m / 60 % 12) * 60 + m % 60), 2)     // 0.5 deg a minute
                               : fbits((u32)((m % 60) * 60 + fw_now.sec), 10);     // 0.1 deg a second
    fw_draw_hand(RH(d + 10), RH(d + 12), (const fw_image_t *)GLYPHS, SLOT_BASE, angle, RB(d + 19),
                 (u32)(RH(d + 8) - 1 - RB(d + 18)));
}

static void draw_zone(u32 e, u32 city)
{
    u32 d = DESC + e * 20;
    u32 t = RB(d + 15) & 0x7F;
    if (t == ZONE_NAME) {
        // The city's name in the system font, in the element's box; colour RGB565 in ctx / cty.
        u16 name[33];
        for (u32 i = 0; i < 32; i++) {
            name[i] = RH(city + 4 + i * 2);
        }
        name[32] = 0;
        if (name[0] == 0) {
            return;
        }
        u32 c = RB(d + 18) | (RB(d + 19) << 8);
        u32 rgb = ((c >> 11 & 31) * 255 / 31) << 16 | ((c >> 5 & 63) * 255 / 63) << 8 | (c & 31) * 255 / 31;
        int w = RH(d + 6), h = RH(d + 8);
        u32 aln = RB(d + 16);
        int fx = (aln & FW_HCENTER) ? w / 2 : (aln & FW_RIGHT) ? w : 0;
        int fy = (aln & FW_VCENTER) ? h / 2 : (aln & FW_BOTTOM) ? h : 0;
        int x0 = (int)RH(d + 10) - fx, y0 = (int)RH(d + 12) - fy;
        int ta = (aln & FW_HCENTER) ? FW_TEXT_CENTER : (aln & FW_RIGHT) ? FW_TEXT_RIGHT : FW_TEXT_LEFT;
        fw_draw_text(x0, y0, x0 + w - 1, y0 + h - 1, ta, 0, name, rgb, 0);
        return;
    }
    int m = fw_now.hour * 60 + fw_now.min;
    if (city) {
        m += -(int)RW(GUI + 684) / 60000 + (signed char)RB(city + 1) * 15;
    }
    int day = 0;
    while (m < 0) {
        m += 24 * 60;
        day--;
    }
    while (m >= 24 * 60) {
        m -= 24 * 60;
        day++;
    }
    if (t == ZONE_ARMH || t == ZONE_ARMM) {
        draw_zone_hand(d, t, m);
        return;
    }
    int h24 = m / 60, h = h24;
    if (RB(CFG + 1062) != 0) {   // 12 h, as dial_bin_draw's hour: 0 -> 12
        h = h24 % 12;
        if (h == 0) {
            h = 12;
        }
    }
    u8 f[2];
    int n;
    if (t == ZONE_HOUR || t == ZONE_MIN) {
        int v = t == ZONE_HOUR ? h : m % 60;
        f[0] = (u8)(v / 10);
        f[1] = (u8)(v % 10);
        n = 2;
    } else if (t == ZONE_AMPM) {
        if (RB(CFG + 1062) == 0) {   // not drawn in 24 h mode, as BLK_AMPM
            return;
        }
        f[0] = (u8)(h24 / 12);
        n = 1;
    } else {   // ZONE_DAY: 0 = the day before yours, 1 = the same day, 2 = the day after
        f[0] = (u8)(day < 0 ? 0 : day > 0 ? 2 : 1);
        n = 1;
    }
    u32 frames = load_glyphs(d);
    if (frames == 0) {
        return;
    }
    draw_glyphs(d, f, n, frames, RH(d + 6), 0);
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
    u32 ours = 0;     // bit per element this mod draws (inclined number or second time zone)
    for (u32 e = 0; e < count; e++) {
        u32 t = RB(DESC + e * 20 + 15);
        saved[e] = (u8)t;
        if (marked(e) || zone_type(t & 0x7F)) {
            ours |= 1u << e;
        }
    }
    if (ours == 0) {
        orig_on_dial_draw(w);
        return;
    }
    // Dial order is drawing order: the firmware's elements are drawn in runs between ours, each run
    // by one firmware pass with every other element hidden, and ours in their place between the runs
    // (so hands after an inclined number stay on top of it). dial_bin_draw keeps no state between
    // passes but GUI+1524, which it recomputes from the visible elements [L].
    u32 city = 0, city_read = 0;
    u32 e = 0;
    while (e < count) {
        u32 a = e;
        while (e < count && !(ours & (1u << e))) {
            e++;
        }
        if (e > a) {
            for (u32 i = 0; i < count; i++) {
                if (i < a || i >= e) {
                    RB(DESC + i * 20 + 15) = (u8)((saved[i] & 0x80) | HIDDEN);
                }
            }
            orig_on_dial_draw(w);
            // Types back first, so nothing else ever sees the placeholder.
            for (u32 i = 0; i < count; i++) {
                RB(DESC + i * 20 + 15) = saved[i];
            }
        }
        if (e < count) {
            if (marked(e)) {
                draw_marked(e);
            } else {
                if (!city_read) {
                    city = first_city();
                    city_read = 1;
                }
                u32 t = RB(DESC + e * 20 + 15) & 0x7F;
                // Without a city the zone's hands show the watch's own time (a dial whose only hands
                // are these still tells the time); the digits and the name are not drawn.
                if (city || t == ZONE_ARMH || t == ZONE_ARMM) {
                    draw_zone(e, city);
                }
            }
            e++;
        }
    }
}

