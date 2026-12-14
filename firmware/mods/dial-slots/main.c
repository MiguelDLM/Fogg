// Several watch faces of the user's own instead of the 7 factory ones.
//
// The firmware has one custom dial slot (0x4A4000, docs/03 §5); its drawing code has that address
// as an immediate ~50 times, so it cannot move. This mod keeps a store of .bin dials elsewhere in the
// external flash and copies the chosen one into the slot. The firmware's current-dial index
// (CFG+1336) is kept at 7, the custom dial, so the firmware itself never draws a factory dial again,
// not even at boot before any mod runs: their images can be reused for the store.
//
// The store:
//   - a table in one 4 KB sector (TABLE): magic "DSL1", count, the active entry, which regions may
//     be used, and per dial its place, size and fingerprint (CRC-32 of its first 4 KB and size);
//   - regions: R1 = the factory dials' images (UI pack, docs/03 §4), R2 = the CJK glyphs of the
//     font (docs/01 §2), each only once the table says it may be used (the phone app sets that,
//     after a backup; R2 also needs the font's CJK section dropped, checked here).
// With no valid table the mod hands every call over to the firmware: a watch where the feature was
// never turned on works as before.
//
// Where the dial changes, all through hooks [L]:
//   - the dial picker (window 0x152120): open (count, focus), each item's preview, the pick;
//   - the home screen's events 26 / 27 (next / previous dial, sub_6062cf2 -> sub_6062c6c);
//   - anything that sets CFG+1336 to 0..6 (the phone's "choose dial" key writes it): taken at the
//     next draw as "stored dial n";
//   - a dial sent the stock way (0701) lands in the slot: the next picker open or cycle stores it
//     as one more dial (its fingerprint is not in the table).
// The phone (key DIALS_KEY = 07F7): queries and commands as reads (where flash reads work), a dial's
// bytes as a 07F7 file into the place ALLOC reserved (blocks only open, erase, write, close: AGENTS.md),
// then COMMIT, which checks it and adds it to the table. See "BLE" below and docs/04.
//
// Copying is done in the UI task (picker, home events, draw), never in a BLE handler: reading the
// external flash from a 07xx write handler hung the watch (AGENTS.md).
#include "fogg.h"

#define GUI 0x15BBF0u
#define CFG 0x158058u
#define SYS 0x1518B0u
#define RB(a) (*(volatile u8 *)(a))
#define RW(a) (*(volatile u32 *)(a))

#define SLOT 0x4A4000u
#define SLOT_SIZE 0xF0000u
#define SECTOR 0x1000u
#define CUR_DIAL (CFG + 1336u)
#define DIAL_COUNT (CFG + 1332u)
#define CUSTOM 7u

#define MAGIC 0x314C5344u   // "DSL1"
#define MAX 16u
#define R1_START 0x9F5000u  // factory dials 0..6: pack 0x460438..0x7271A8, whole sectors
#define R1_END 0xCBB000u
#define R2_START 0x1AD000u  // font CJK glyphs U+3000..U+9FA2 (font 0x7F63A..0x337C44)
#define R2_END 0x464000u
#define FONT 0x12D000u
#define QUIET_MS 90000u    // after boot, as dial-ext
#define PICK 100u          // CFG+1336 = PICK + n: show stored dial n at the next draw (SELECT)
#define F_R1 1u
#define F_R2 2u

typedef struct {
    u32 addr, size, fp;
    u8 name[20];
} entry_t;

typedef struct {
    u32 magic;
    u8 count, active, flags, pad;
    u32 seq;
    entry_t e[MAX];
    u32 ignore_fp;   // a removed dial still in the slot: not stored again (0: none)
} table_t;

extern void orig_on_dial_draw(fw_widget_t *w);
extern u32 orig_on_picker_open(void);
// The list passes its widget first (r0), then the item (sub_6064c66 / sub_6064d5e read r1..r3).
extern void orig_on_picker_item(u32 w, u32 i, u32 x0, u32 y0);
extern void orig_on_picker_click(u32 w, u32 i);
extern u32 orig_on_home_event(u32 ev, u32 arg);
extern void orig_on_io_read(u32 key, u32 op, fw_resp_t *r);
extern void orig_on_io_write(u32 key, const u8 *req, u8 *ack);

// --- the table ----------------------------------------------------------------------------------

// No C library in a mod, and a struct copy or a plain copy loop becomes a call to memcpy: volatile.
static void mcopy(void *dst, const void *src, u32 n)
{
    volatile u8 *d = dst;
    const volatile u8 *p = src;
    while (n--) {
        *d++ = *p++;
    }
}

static int load(table_t *t)
{
    fw_ext_flash_read(t, TABLE, sizeof(*t));
    return t->magic == MAGIC && t->flags != 0 && t->count <= MAX;
}

static void save(table_t *t)
{
    t->seq++;
    fw_ext_flash_open();
    fw_ext_flash_erase(0, TABLE);
    fw_ext_flash_write(t, TABLE, sizeof(*t));
    fw_ext_flash_close();
}

// No font the firmware has loaded has a section of CJK ideographs: its RAM copy of the section table
// (sub_603E29C: fonts at W(GUI+880), 60 B each, B(GUI+25) of them; per font, at +8 the 40-byte header
// (section count at +21), at +48 the table, 8 B per section, first code point first) [L]. The flash
// header alone is not enough: the firmware reads it at boot only, so until the watch restarts it
// still reads CJK glyphs from R2.
static int cjk_unused(void)
{
    u32 fonts = RW(GUI + 880), nf = RB(GUI + 25);
    if (fonts == 0 || nf > 8) {
        return 0;
    }
    for (u32 f = 0; f < nf; f++) {
        u32 v = fonts + f * 60;
        if (RB(v) == 0) {
            continue;
        }
        u32 n = RB(v + 21), tbl = RW(v + 48);
        if (tbl == 0 && n != 0) {
            return 0;
        }
        for (u32 i = 0; i < n; i++) {
            u32 first = *(volatile u16 *)(tbl + i * 8);
            if (first >= 0x3000 && first <= 0x9FA2) {
                return 0;
            }
        }
    }
    return 1;
}

// The font in flash has no section of CJK ideographs (docs/01: section table at +40, 8 B each).
static int cjk_dropped(void)
{
    u8 h[40 + 8 * 8];
    fw_ext_flash_read(h, FONT, sizeof(h));
    u32 n = h[13];
    if (n > 8) {
        return 0;
    }
    for (u32 i = 0; i < n; i++) {
        u32 first = h[40 + i * 8] | (u32)h[41 + i * 8] << 8;
        if (first >= 0x3000 && first <= 0x9FA2) {
            return 0;
        }
    }
    return 1;
}

// --- dials in flash -------------------------------------------------------------------------------

// The size of the .bin dial at `base` (header, elements, size table, images), or 0 if it is none:
// the same check as dial_bin_load_header (byte 3 <= 2, 1..24 elements) [L].
static u32 dial_size(u32 base)
{
    u8 h[4];
    fw_ext_flash_read(h, base, 4);
    u32 frames = h[0] | (u32)h[1] << 8, n = h[2];
    if (h[3] > 2 || n == 0 || n > 24 || frames == 0 || frames > 24 * 24) {
        return 0;
    }
    u32 size = 4 + n * 20 + frames * 4;
    u32 sizes[32];
    for (u32 i = 0; i < frames; i += 32) {
        u32 k = frames - i < 32 ? frames - i : 32;
        fw_ext_flash_read(sizes, base + 4 + n * 20 + i * 4, k * 4);
        for (u32 j = 0; j < k; j++) {
            size += sizes[j];
        }
    }
    return size <= SLOT_SIZE ? size : 0;
}

static u32 crc32(u32 c, const u8 *p, u32 n)
{
    c = ~c;
    while (n--) {
        c ^= *p++;
        for (int k = 0; k < 8; k++) {
            c = (c >> 1) ^ (0xEDB88320u & (0u - (c & 1)));
        }
    }
    return ~c;
}

// Identifies a dial: CRC-32 of its first 4 KB (header, element table, first images) and its size.
static u32 fingerprint(u32 base, u32 size)
{
    u8 b[256];
    u32 c = 0, n = size < SECTOR ? size : SECTOR;
    for (u32 o = 0; o < n; o += sizeof(b)) {
        u32 k = n - o < sizeof(b) ? n - o : sizeof(b);
        fw_ext_flash_read(b, base + o, k);
        c = crc32(c, b, k);
    }
    return c ^ size;
}

// Copy `size` bytes of flash from src to dst (whole sectors erased). The destination's first sector
// is written last: a dial in the slot is then never live half-written (its header reads 0xFF until
// the end, so the firmware loads no element, docs/03 §3).
static void copy(u32 src, u32 dst, u32 size)
{
    u32 end = dst + ((size + SECTOR - 1) & ~(SECTOR - 1));
    fw_ext_flash_open();
    for (u32 a = dst; a < end;) {
        if ((a & 0xFFFFu) == 0 && end - a >= 0x10000u) {
            fw_ext_flash_erase(1, a);
            a += 0x10000u;
        } else {
            fw_ext_flash_erase(0, a);
            a += SECTOR;
        }
    }
    fw_ext_flash_close();
    u8 b[256];
    for (u32 pass = 0; pass < 2; pass++) {
        u32 o = pass == 0 ? SECTOR : 0, stop = pass == 0 ? size : (size < SECTOR ? size : SECTOR);
        for (; o < stop; o += sizeof(b)) {
            u32 k = stop - o < sizeof(b) ? stop - o : sizeof(b);
            fw_ext_flash_read(b, src + o, k);
            fw_ext_flash_open();
            fw_ext_flash_write(b, dst + o, k);
            fw_ext_flash_close();
        }
    }
}

// --- the store ------------------------------------------------------------------------------------

static int region_ok(const table_t *t, u32 a, u32 size)
{
    u32 e = a + size;
    if ((t->flags & F_R1) && a >= R1_START && e <= R1_END) {
        return 1;
    }
    return (t->flags & F_R2) && a >= R2_START && e <= R2_END && cjk_dropped() && cjk_unused();
}

// First place where `size` bytes fit: a region's start or just after a stored dial, 4 KB aligned.
static u32 place(const table_t *t, u32 size)
{
    size = (size + SECTOR - 1) & ~(SECTOR - 1);
    for (u32 c = 0; c < t->count + 2; c++) {
        u32 a = c == 0 ? R1_START : c == 1 ? R2_START
                : (t->e[c - 2].addr + t->e[c - 2].size + SECTOR - 1) & ~(SECTOR - 1);
        if (!region_ok(t, a, size)) {
            continue;
        }
        int clash = 0;
        for (u32 i = 0; i < t->count; i++) {
            if (a < t->e[i].addr + t->e[i].size && t->e[i].addr < a + size) {
                clash = 1;
            }
        }
        if (!clash) {
            return a;
        }
    }
    return 0;
}

// A dial sent the stock way (0701) sits in the slot and is not in the table: store it as one more,
// and make it the active one. Returns 1 if the table changed.
static int import_slot(table_t *t)
{
    u32 size = dial_size(SLOT);
    if (size == 0) {
        return 0;
    }
    u32 fp = fingerprint(SLOT, size);
    if (fp == t->ignore_fp) {
        return 0;
    }
    for (u32 i = 0; i < t->count; i++) {
        if (t->e[i].fp == fp && t->e[i].size == size) {
            if (t->active != i) {
                t->active = (u8)i;
                return 1;
            }
            return 0;
        }
    }
    if (t->count >= MAX) {
        return 0;
    }
    u32 a = place(t, size);
    if (a == 0) {
        return 0;   // no room: the dial stays in the slot only, as on a stock watch
    }
    copy(SLOT, a, size);
    entry_t *e = &t->e[t->count];
    e->addr = a;
    e->size = size;
    e->fp = fp;
    for (u32 k = 0; k < sizeof(e->name); k++) {
        e->name[k] = 0;
    }
    t->active = t->count++;
    return 1;
}

// Shows stored dial i: into the slot (unless it is there already), then the firmware reloads it.
static void show(table_t *t, u32 i)
{
    if (i >= t->count) {
        return;
    }
    entry_t *e = &t->e[i];
    if (dial_size(SLOT) != e->size || fingerprint(SLOT, e->size) != e->fp) {
        copy(e->addr, SLOT, e->size);
    }
    t->ignore_fp = 0;
    t->active = (u8)i;
    save(t);
    fw_dial_load_header();
    fw_dial_select_period();
}

// The firmware's index stays at the custom dial (7, of 8).
static void keep_custom(void)
{
    if (RW(CUR_DIAL) != CUSTOM || RW(DIAL_COUNT) != CUSTOM + 1) {
        RW(CUR_DIAL) = CUSTOM;
        RW(DIAL_COUNT) = CUSTOM + 1;
        RB(GUI + 876) = 1;   // the firmware saves CFG
    }
}

// --- hooks ------------------------------------------------------------------------------------------

// Draws are where an index other than 7 shows up. In the first QUIET_MS after boot the hook only
// puts the index back (no copy: boot runs as little mod code as it can, like dial-ext); later,
// index n means "stored dial n" (the phone's "choose dial" key). The dial in the slot is stored
// first if it is unknown, so no dial is ever lost.
void on_dial_draw(fw_widget_t *w)
{
    u32 cur = RW(CUR_DIAL);
    if (cur != CUSTOM) {
        table_t t;
        if (load(&t)) {
            u32 (*volatile ticks)(void) = fw_ticks_ms;   // RAM code: called through a register
            if (ticks() >= QUIET_MS) {
                if (import_slot(&t)) {
                    save(&t);
                }
                // 0..6: the phone's "choose dial" key; PICK + n: our SELECT (any n)
                u32 i = cur >= PICK ? cur - PICK : cur;
                if (i < t.count) {
                    show(&t, i);
                }
            }
            keep_custom();
        }
    }
    orig_on_dial_draw(w);
}

u32 on_picker_open(void)
{
    table_t t;
    if (!load(&t)) {
        return orig_on_picker_open();
    }
    keep_custom();
    if (import_slot(&t)) {
        save(&t);
    }
    u32 n = t.count;
    RB(GUI + 162) = (u8)n;
    RB(GUI + 163) = n ? t.active : 0;
    RW(GUI + 2452) = 0;
    fw_list_create(SYS + 8460, n, 1, 1, 1, SYS + 600);
    fw_list_select(SYS + 8460, RB(GUI + 163));
    RB(GUI + 2456) = 0;
    return 0;
}

// Item i of the picker: the stored dial's own preview (its BLK_PREV element), placed as the
// firmware places the custom dial's (sub_6064c66: at (x0 + 87, y0 + 87), anchor 9).
void on_picker_item(u32 w, u32 i, u32 x0, u32 y0)
{
    table_t t;
    if (!load(&t)) {
        orig_on_picker_item(w, i, x0, y0);
        return;
    }
    if (i >= t.count) {
        return;
    }
    u32 base = t.e[i].addr;
    u8 h[4];
    fw_ext_flash_read(h, base, 4);
    for (u32 k = 0; k < h[2] && k < 24; k++) {
        u8 d[20];
        fw_ext_flash_read(d, base + 4 + k * 20, 20);
        if ((d[15] & 0x7F) == 1) {   // BLK_PREV
            fw_image_t img;
            img.loc = 0xFFFFFFFFu;
            img.off = d[0] | (u32)d[1] << 8 | (u32)d[2] << 16 | (u32)d[3] << 24;
            img.w = (u16)(d[6] | d[7] << 8);
            img.h = (u16)(d[8] | d[9] << 8);
            img.kind_size = ((u32)d[15] >> 2 & 32) | ((u32)d[17] << 2 & 24);
            fw_draw_image_at((int)x0 + 87, (int)y0 + 87, 9, &img, base);
            return;
        }
    }
}

void on_picker_click(u32 w, u32 i)
{
    table_t t;
    if (!load(&t)) {
        orig_on_picker_click(w, i);
        return;
    }
    if (i != t.active || RW(CUR_DIAL) != CUSTOM) {
        show(&t, i);
        keep_custom();
    }
    fw_picker_leave(150, 100, 0);
    fw_window_post(SYS + 2108, 0);
}

// Events 26 / 27 on the home screen go to the next / previous dial (sub_6062cf2, its cases 5 and 6,
// only in its states 2 and 3: SYS+72).
u32 on_home_event(u32 ev, u32 arg)
{
    if ((ev == 26 || ev == 27) && (RW(SYS + 72) & ~1u) == 2) {
        table_t t;
        if (load(&t)) {
            keep_custom();
            if (import_slot(&t)) {
                save(&t);
            }
            if (t.count > 1) {
                u32 i = ev == 26 ? (t.active + 1u) % t.count : (t.active + t.count - 1u) % t.count;
                show(&t, i);
                if (RW(GUI + 2432) != 0 && RB(GUI + 2436) == 0) {
                    fw_dial_anim_stop();
                    fw_dial_anim_reset();
                }
                fw_dial_timer();
                fw_window_refresh(SYS + 2108);
            }
            return 0;
        }
    }
    return orig_on_home_event(ev, arg);
}

// --- BLE (key DIALS_KEY) ----------------------------------------------------------------------------

enum { CMD_INFO = 1, CMD_LIST = 2, CMD_ALLOC = 3, CMD_COMMIT = 4, CMD_REMOVE = 5, CMD_ORDER = 6,
       CMD_SELECT = 7, CMD_ENABLE = 8, CMD_DROP_CJK = 9 };
enum { ST_OK = 0, ST_BAD = 1, ST_NO_SPACE = 2, ST_NOT_FOUND = 3, ST_FULL = 4, ST_NOT_READY = 5,
       ST_FLASH = 6 };
enum { ACK_OK = 0, ACK_TOO_BIG = 0x12, ACK_ORDER = 0x13, ACK_FLASH = 0x15 };
#define CONFIRM 0xA5u
#define VERSION 1u
#define LIST_PAGE 8u
#define RESV_TAG 0xD5000000u   // fw_bp_ram[2]: tag | sectors << 16 | first sector (addr >> 12)
#define SCRATCH (TABLE + SECTOR)

static u32 be32(const u8 *p) { return (u32)p[0] << 24 | (u32)p[1] << 16 | (u32)p[2] << 8 | p[3]; }
static u32 le32(const u8 *p) { return (u32)p[0] | (u32)p[1] << 8 | (u32)p[2] << 16 | (u32)p[3] << 24; }

static u32 resv_addr(void) { return (fw_bp_ram[2] & 0xFFFFu) << 12; }
static u32 resv_sectors(void) { return (fw_bp_ram[2] >> 16) & 0xFFu; }
static int resv_on(void) { return (fw_bp_ram[2] & 0xFF000000u) == RESV_TAG; }

// The largest free stretch of a region (for the phone to say how much still fits).
static u32 largest_free(const table_t *t, u32 start, u32 end)
{
    u32 best = 0;
    for (u32 c = 0; c < t->count + 1u; c++) {
        u32 a = c == 0 ? start : (t->e[c - 1].addr + t->e[c - 1].size + SECTOR - 1) & ~(SECTOR - 1);
        if (a < start || a >= end) {
            continue;
        }
        u32 stop = end;
        for (u32 i = 0; i < t->count; i++) {
            if (t->e[i].addr >= a && t->e[i].addr < stop) {
                stop = t->e[i].addr;
            }
            if (t->e[i].addr < a && t->e[i].addr + t->e[i].size > a) {
                stop = a;   // a is inside a dial
            }
        }
        if (stop - a > best) {
            best = stop - a;
        }
    }
    return best;
}

// Rewrite the font's header sector without its CJK section(s): through a scratch copy, so a header
// lost to a power cut can be put back by sending the command again.
static u32 drop_cjk(void)
{
    u8 b[256];
    u8 h[4];
    fw_ext_flash_read(h, FONT, 4);
    int font_ok = h[0] == 'U' && h[1] == 'F' && h[2] == 'L';
    if (font_ok && cjk_dropped()) {
        return ST_OK;
    }
    if (font_ok) {
        fw_ext_flash_open();
        fw_ext_flash_erase(0, SCRATCH);
        fw_ext_flash_close();
        for (u32 o = 0; o < SECTOR; o += sizeof(b)) {
            fw_ext_flash_read(b, FONT + o, sizeof(b));
            fw_ext_flash_open();
            fw_ext_flash_write(b, SCRATCH + o, sizeof(b));
            fw_ext_flash_close();
        }
    }
    fw_ext_flash_read(h, SCRATCH, 4);
    if (!(h[0] == 'U' && h[1] == 'F' && h[2] == 'L')) {
        return ST_NOT_FOUND;   // neither the font nor a scratch copy of its header
    }
    fw_ext_flash_open();
    fw_ext_flash_erase(0, FONT);
    fw_ext_flash_close();
    for (u32 o = 0; o < SECTOR; o += sizeof(b)) {
        fw_ext_flash_read(b, SCRATCH + o, sizeof(b));
        if (o == 0) {
            u32 n = b[13], k = 0;
            for (u32 i = 0; i < n && 40 + i * 8 + 8 <= sizeof(b); i++) {
                u32 first = b[40 + i * 8] | (u32)b[41 + i * 8] << 8;
                if (first >= 0x3000 && first <= 0x9FA2) {
                    continue;
                }
                for (u32 j = 0; j < 8; j++) {
                    b[40 + k * 8 + j] = b[40 + i * 8 + j];
                }
                k++;
            }
            for (u32 i = k; i < n; i++) {
                for (u32 j = 0; j < 8; j++) {
                    b[40 + i * 8 + j] = 0xFF;
                }
            }
            b[13] = (u8)k;
        }
        fw_ext_flash_open();
        fw_ext_flash_write(b, FONT + o, sizeof(b));
        fw_ext_flash_close();
    }
    return cjk_dropped() ? ST_OK : ST_FLASH;
}

static void list(fw_resp_t *r, const table_t *t, u32 start)
{
    fw_resp_u8(r, ST_OK);
    fw_resp_u8(r, t->count);
    fw_resp_u8(r, t->active);
    for (u32 i = start; i < t->count && i < start + LIST_PAGE; i++) {
        fw_resp_u8(r, i);
        fw_resp_u32(r, t->e[i].addr);
        fw_resp_u32(r, t->e[i].size);
        fw_resp_u32(r, t->e[i].fp);
        fw_resp_bytes(r, t->e[i].name, sizeof(t->e[i].name));
    }
}

void on_io_read(u32 key, u32 op, fw_resp_t *r)
{
    if (key != DIALS_KEY) {
        orig_on_io_read(key, op, r);
        return;
    }
    const u8 *d = fw_rx_frame + 9;
    u32 n = (u32)fw_rx_frame[2] << 8 | fw_rx_frame[3];   // body length: key 2 + op 1 + data
    u32 len = n >= 3 ? n - 3 : 0;
    u32 cmd = len ? d[0] : 0;
    table_t t;
    int on = load(&t);
    if (cmd == CMD_INFO) {
        fw_resp_u8(r, ST_OK);
        fw_resp_u8(r, VERSION);
        fw_resp_u8(r, on ? t.flags : 0);
        fw_resp_u8(r, on ? t.count : 0);
        fw_resp_u8(r, on ? t.active : 0);
        fw_resp_u8(r, MAX);
        fw_resp_u8(r, (u8)(cjk_dropped() | cjk_unused() << 1));
        fw_resp_u8(r, (u8)RW(CUR_DIAL));
        fw_resp_u32(r, on && (t.flags & F_R1) ? largest_free(&t, R1_START, R1_END) : 0);
        fw_resp_u32(r, on && (t.flags & F_R2) && cjk_unused() ? largest_free(&t, R2_START, R2_END) : 0);
        u32 size = dial_size(SLOT);
        fw_resp_u32(r, size);
        fw_resp_u32(r, size ? fingerprint(SLOT, size) : 0);
        return;
    }
    if (cmd == CMD_ENABLE && len >= 3) {
        // flags (R1 | R2), CONFIRM. Turning the store on keeps the firmware off its factory dials
        // first; R2 needs the CJK section gone from the font and from the RAM copy (a restart).
        u32 flags = d[1] & (F_R1 | F_R2);
        u32 st = d[2] != CONFIRM || flags == 0 ? ST_BAD
               : (flags & F_R2) && !(cjk_dropped() && cjk_unused()) ? ST_NOT_READY : ST_OK;
        if (st == ST_OK) {
            keep_custom();
            if (!on) {
                for (volatile u8 *z = (volatile u8 *)&t; z < (volatile u8 *)(&t + 1); z++) {
                    *z = 0;
                }
                t.magic = MAGIC;
            }
            t.flags = (u8)(t.flags | flags);
            save(&t);
        }
        fw_resp_u8(r, st);
        fw_resp_u8(r, st == ST_OK ? t.flags : 0);
        return;
    }
    if (cmd == CMD_DROP_CJK && len >= 2) {
        fw_resp_u8(r, d[1] != CONFIRM ? ST_BAD : drop_cjk());
        fw_resp_u8(r, (u8)(cjk_dropped() | cjk_unused() << 1));
        return;
    }
    if (!on) {
        fw_resp_u8(r, ST_NOT_READY);
        return;
    }
    if (cmd == CMD_LIST && len >= 2) {
        list(r, &t, d[1]);
    } else if (cmd == CMD_ALLOC && len >= 5) {
        u32 size = be32(d + 1), a = 0;
        u32 st = size < 64 || size > SLOT_SIZE ? ST_BAD : t.count >= MAX ? ST_FULL
               : (a = place(&t, size)) == 0 ? ST_NO_SPACE : ST_OK;
        if (st == ST_OK) {
            fw_bp_ram[2] = RESV_TAG | ((size + SECTOR - 1) / SECTOR) << 16 | a >> 12;
        }
        fw_resp_u8(r, st);
        fw_resp_u32(r, a);
    } else if (cmd == CMD_COMMIT && len >= 9) {
        // addr, size, name (up to 20 bytes, UTF-8): the dial just sent, checked and listed.
        u32 a = be32(d + 1), size = be32(d + 5), st = ST_OK, idx = 0;
        if (!resv_on() || a != resv_addr() || size > resv_sectors() * SECTOR || dial_size(a) != size) {
            st = ST_BAD;
        } else {
            u32 fp = fingerprint(a, size);
            for (u32 i = 0; i < t.count; i++) {
                if (t.e[i].fp == fp && t.e[i].size == size) {
                    st = ST_OK + 0x80;   // already stored (this copy is not listed)
                    idx = i;
                }
            }
            if (st == ST_OK) {
                if (t.count >= MAX) {
                    st = ST_FULL;
                } else {
                    entry_t *e = &t.e[t.count];
                    e->addr = a;
                    e->size = size;
                    e->fp = fp;
                    for (u32 k = 0; k < sizeof(e->name); k++) {
                        e->name[k] = 9 + k < len ? d[9 + k] : 0;
                    }
                    idx = t.count++;
                    save(&t);
                }
            }
            fw_bp_ram[2] = 0;
        }
        fw_resp_u8(r, st & 0x7F);
        fw_resp_u8(r, idx);
    } else if (cmd == CMD_REMOVE && len >= 3) {
        u32 i = d[1];
        u32 st = d[2] != CONFIRM ? ST_BAD : i >= t.count ? ST_NOT_FOUND : t.count == 1 ? ST_BAD : ST_OK;
        if (st == ST_OK) {
            if (i == t.active) {
                // The slot still shows it: not stored again, and another one shows at the next draw.
                t.ignore_fp = t.e[i].fp;
                RW(CUR_DIAL) = PICK + (i == 0 ? 0 : i - 1);
            }
            for (u32 k = i; k + 1 < t.count; k++) {
                mcopy(&t.e[k], &t.e[k + 1], sizeof(entry_t));
            }
            t.count--;
            if (t.active > i) {
                t.active--;
            } else if (t.active == i) {
                t.active = i == 0 ? 0 : (u8)(i - 1);
            }
            save(&t);
        }
        fw_resp_u8(r, st);
        fw_resp_u8(r, t.count);
    } else if (cmd == CMD_ORDER && len >= 2 && d[1] == t.count && len >= 2 + t.count) {
        // new order: entry k becomes old entry d[2 + k]; every old entry exactly once
        table_t u;
        mcopy(&u, &t, sizeof(u));
        u32 seen = 0, st = ST_OK;
        for (u32 k = 0; k < t.count; k++) {
            u32 o = d[2 + k];
            if (o >= t.count || (seen >> o & 1)) {
                st = ST_BAD;
                break;
            }
            seen |= 1u << o;
            mcopy(&u.e[k], &t.e[o], sizeof(entry_t));
            if (o == t.active) {
                u.active = (u8)k;
            }
        }
        if (st == ST_OK) {
            save(&u);
        }
        fw_resp_u8(r, st);
    } else if (cmd == CMD_SELECT && len >= 2) {
        // shown at the next draw (the copy runs in the UI task, never here)
        u32 st = d[1] >= t.count ? ST_NOT_FOUND : ST_OK;
        if (st == ST_OK) {
            RW(CUR_DIAL) = PICK + d[1];
        }
        fw_resp_u8(r, st);
    } else {
        fw_resp_u8(r, ST_BAD);
    }
}

// A 07F7 file block: the dial into the place ALLOC reserved. Nothing here reads the external flash
// (AGENTS.md): each sector is erased when the transfer first reaches it, then written.
void on_io_write(u32 key, const u8 *req, u8 *ack)
{
    if (key != DIALS_KEY) {
        orig_on_io_write(key, req, ack);
        return;
    }
    u32 total = le32(req + 1), offset = le32(req + 5), len = le32(req + 13);
    const u8 *data = (const u8 *)le32(req + 9);
    if (!resv_on()) {
        *ack = ACK_ORDER;
        return;
    }
    u32 base = resv_addr();
    if (total > resv_sectors() * SECTOR || offset > total || len > total - offset || len == 0) {
        fw_bp_ram[2] = 0;
        *ack = ACK_TOO_BIG;
        return;
    }
    int in_r1 = base >= R1_START && base + total <= R1_END, in_r2 = base >= R2_START && base + total <= R2_END;
    if (!in_r1 && !in_r2) {
        fw_bp_ram[2] = 0;
        *ack = ACK_TOO_BIG;
        return;
    }
    fw_ext_flash_open();
    for (u32 s = offset & ~(SECTOR - 1); s < offset + len; s += SECTOR) {
        if (s >= offset) {
            fw_ext_flash_erase(0, base + s);
        }
    }
    fw_ext_flash_write(data, base + offset, len);
    fw_ext_flash_close();
    *ack = ACK_OK;
}
