// Fogg app host: an app store in the external flash, apps installed and removed over Bluetooth, and a
// launcher in Cycle tracking's slot (window 0x152704, app_id 35, main-menu row 20). Flashed once;
// every app after that comes over BLE (apps/sdk/fapp.h).
//
// Safety rules:
//   - Writes and erases go through store_erase / store_write, which refuse anything outside
//     [STORE_START, STORE_END): health records, steps, settings and the OEM resources cannot be touched.
//   - No state survives between BLE packets in RAM: the install in progress is the store's only header
//     in state PENDING. Its last block checks the CRC and only then writes VALID (bits cleared, no
//     erase). A cut transfer leaves a PENDING entry that counts as free space.
//   - Nothing runs at boot. An app runs only while open, inside xip() (PC limit opened per call, as in
//     doom), and its PSRAM is given back on close and as soon as the screen stops being on (docs/01 §5).
//   - Installs and removals are refused while an app is running, so the flash under it never changes.
//
// RAM: fw_bp_ram (Blood Pressure's 12 B; static-image does not use it, doom only while it is open).
//   [0] = HOST_TAG | top row << 8 | mode, 0 when the window is closed
//   [1] = PSRAM block while an app runs: scratch_t, then the app's state
//   [2] = the monitor timer while an app runs
#include "gen.h"
#include "../../apps/sdk/fapp.h"

extern void orig_on_io_read(u32 key, u32 op, fw_resp_t *r);
extern void orig_on_io_write(u32 key, const u8 *req, u8 *ack);
extern u32 orig_on_menu_open(void);
extern u32 orig_on_gesture(u32 dir, u32 *win, u32 *mode);

#define CPU_WINDOW 0x04000000u
#define GUI 0x0015BBF0u
#define DISPLAY_STATE (*(volatile u32 *)(0x001518B0u + 72))   // 2 = on [L] 0x60111DA
#define PSRAM_FREE (*(volatile u32 *)(GUI + 3140))            // docs/01 §5 [L/H]
#define PSRAM_MIN (*(volatile u32 *)(GUI + 3144))
#define SECTOR 0x1000u
#define MONITOR_MS 100u
#define ROWS 3

#define LIMITS(core) ((volatile u32 *)(0x00FFE218u + (core) * 0x800u))
#define LIMIT_MASK 0x07FFFFFFu
#define OEM_LOW0 0x06000120u
#define OEM_HIGH0 0x0616E63Cu

#define WIDGET ((volatile u8 *)&fw_cycle_widget)

// The store sits in the free tail of the external flash, after the OEM UI pack (ends 0xEFABDF) and
// static-image (0xF00000..0xF80000) and its icon (0xF80000), before xip-probe (0xFE0000) [H: 0xFF].
_Static_assert(STORE_START % SECTOR == 0 && STORE_END % SECTOR == 0, "store not sector-aligned");
_Static_assert(STORE_START >= 0xF81000u && STORE_END <= 0xFE0000u, "store outside the free tail");

enum { MODE_LAUNCHER = 1, MODE_RUNNING = 2, MODE_ERROR = 3 };
#define HOST_TAG 0xFA000000u
// Errors shown on screen (top byte of the row field in MODE_ERROR).
enum { ERR_MEMORY = 1, ERR_INVALID = 2, ERR_REFUSED = 3, ERR_LIMITS = 4, ERR_GONE = 5 };

// BLE answers (io_read status) and file-block codes (io_write ack).
enum { ST_OK = 0, ST_UNKNOWN = 1, ST_NO_SPACE = 3, ST_TOO_MUCH_RAM = 4, ST_NOT_FOUND = 5, ST_RUNNING = 6,
       ST_BAD = 7 };
enum { ACK_OK = 0, ACK_TOO_BIG = 0x12, ACK_ORDER = 0x13, ACK_RUNNING = 0x14, ACK_FLASH = 0x15, ACK_HEADER = 0x16 };
enum { CMD_MEM = 1, CMD_LIST = 2, CMD_ALLOC = 3, CMD_REMOVE = 4 };
#define LIST_MAX 6
#define REMOVE_CONFIRM 0xA5u

typedef struct {
    u32 app;        // store address of the running app's header
    u32 timer;      // the app's one-shot timer
    u32 flags;
    u32 pad;
} scratch_t;
enum { F_EXIT = 1, F_AWAKE = 2 };

static u32 mode(void) { return (fw_bp_ram[0] & 0xFF000000u) == HOST_TAG ? fw_bp_ram[0] & 0xFF : 0; }
static u32 top_row(void) { return (fw_bp_ram[0] & 0xFF000000u) == HOST_TAG ? (fw_bp_ram[0] >> 8) & 0xFFFF : 0; }
static void set_state(u32 m, u32 top) { fw_bp_ram[0] = HOST_TAG | (top & 0xFFFF) << 8 | m; }
static scratch_t *scratch(void) { return (scratch_t *)fw_bp_ram[1]; }
static void *app_ram(void) { return (u8 *)fw_bp_ram[1] + sizeof(scratch_t); }

static void zero(void *p, u32 n)
{
    volatile u8 *b = (volatile u8 *)p;
    for (u32 i = 0; i < n; i++) {
        b[i] = 0;
    }
}

// Copies without memcpy (mods link no libc).
static void copy(void *dst, const void *src, u32 n)
{
    volatile u8 *d = (volatile u8 *)dst;
    const volatile u8 *p = (const volatile u8 *)src;
    for (u32 i = 0; i < n; i++) {
        d[i] = p[i];
    }
}

// --- CRC-32 (IEEE, as zlib), bit by bit: no table in the cave ---
static u32 crc32_update(u32 crc, const u8 *p, u32 n)
{
    crc = ~crc;
    for (u32 i = 0; i < n; i++) {
        crc ^= p[i];
        for (u32 k = 0; k < 8; k++) {
            crc = crc & 1 ? (crc >> 1) ^ 0xEDB88320u : crc >> 1;
        }
    }
    return ~crc;
}

static u32 crc32_flash(u32 addr, u32 n)
{
    u8 buf[256];
    u32 crc = 0;
    for (u32 o = 0; o < n; o += sizeof buf) {
        u32 k = n - o < sizeof buf ? n - o : sizeof buf;
        fw_ext_flash_read(buf, addr + o, k);
        crc = crc32_update(crc, buf, k);
    }
    return crc;
}

// --- The store ---
static int in_store(u32 addr, u32 n)
{
    return addr >= STORE_START && addr <= STORE_END && n <= STORE_END - addr;
}

static u32 round_sector(u32 n) { return (n + SECTOR - 1) & ~(SECTOR - 1); }

// The only ways this mod changes the flash. Callers hold fw_ext_flash_open(), and never read the flash
// while they hold it: on the watch, an install that read headers between open and close stopped the
// watch before its first write (2026-12-01, the store left all 0xFF) [H]; the emulator does not model
// that state (GUI+148). Every read happens with the flash closed.
static int store_erase(u32 addr)
{
    if ((addr & (SECTOR - 1)) || !in_store(addr, SECTOR)) {
        return 0;
    }
    fw_ext_flash_erase(0, addr);
    return 1;
}

static int store_write(u32 addr, const void *p, u32 n)
{
    if (!in_store(addr, n)) {
        return 0;
    }
    return n == 0 || fw_ext_flash_write(p, addr, n) != 0;
}

// A header that belongs where it is (whatever its state), or 0.
static int read_hdr(u32 addr, fapp_store_hdr_t *h)
{
    fw_ext_flash_read(h, addr, sizeof *h);
    return h->magic == FAPP_HDR_MAGIC && h->addr == addr && h->total >= FAPP_HDR_SIZE + sizeof(fapp_t) &&
           in_store(addr, h->total) && h->hdr_crc == crc32_update(0, (const u8 *)h + 4, FAPP_HDR_SIZE - 8);
}

// Walks the store: every header that belongs where it is, in address order. Sectors without one are
// free. Returns how many entries `f` saw.
typedef int (*walk_fn)(u32 addr, const fapp_store_hdr_t *h, void *ctx); // non-zero: stop
static u32 walk(walk_fn f, void *ctx)
{
    fapp_store_hdr_t h;
    u32 n = 0;
    for (u32 a = STORE_START; a < STORE_END;) {
        if (read_hdr(a, &h)) {
            n++;
            if (f && f(a, &h, ctx)) {
                break;
            }
            a += round_sector(h.total);
        } else {
            a += SECTOR;
        }
    }
    return n;
}

typedef struct {
    u32 used, apps, largest, first_fit, need, pending;
    u32 gap_start;
} mem_t;

static int mem_step(u32 addr, const fapp_store_hdr_t *h, void *ctx)
{
    mem_t *m = ctx;
    if (h->state == FAPP_STATE_PENDING) {
        m->pending = addr;
    }
    if (h->state != FAPP_STATE_VALID) {
        return 0;                          // PENDING and DELETED are free space
    }
    u32 gap = addr - m->gap_start;
    if (gap > m->largest) {
        m->largest = gap;
    }
    if (!m->first_fit && m->need && gap >= m->need) {
        m->first_fit = m->gap_start;
    }
    m->used += round_sector(h->total);
    m->apps++;
    m->gap_start = addr + round_sector(h->total);
    return 0;
}

// Space accounting; with need != 0, also the first gap that holds `need` bytes (0: none).
static void memory(mem_t *m, u32 need)
{
    zero(m, sizeof *m);
    m->need = round_sector(need);
    m->gap_start = STORE_START;
    walk(mem_step, m);
    u32 gap = STORE_END - m->gap_start;
    if (gap > m->largest) {
        m->largest = gap;
    }
    if (!m->first_fit && m->need && gap >= m->need) {
        m->first_fit = m->gap_start;
    }
}

typedef struct {
    u32 index, want, found;
    fapp_store_hdr_t h;
} nth_t;

static int nth_step(u32 addr, const fapp_store_hdr_t *h, void *ctx)
{
    nth_t *n = ctx;
    if (h->state != FAPP_STATE_VALID) {
        return 0;
    }
    if (n->index++ == n->want) {
        n->found = addr;
        copy(&n->h, h, sizeof *h);
        return 1;
    }
    return 0;
}

// The i-th installed app (0 = none).
static u32 nth_app(u32 i, fapp_store_hdr_t *h)
{
    nth_t n;
    zero(&n, sizeof n);
    n.want = i;
    walk(nth_step, &n);
    if (n.found && h) {
        copy(h, &n.h, sizeof *h);
    }
    return n.found;
}

static int overlaps_valid_step(u32 addr, const fapp_store_hdr_t *h, void *ctx)
{
    const u32 *r = ctx;                     // [start, end, hit]
    if (h->state == FAPP_STATE_VALID && addr < r[1] && r[0] < addr + round_sector(h->total)) {
        ((u32 *)ctx)[2] = 1;
        return 1;
    }
    return 0;
}

// An install in progress lives in fw_bp_ram[0] (no RAM of its own; [1] and [2] belong to a running
// app), under its own tag: mode() reads it as 0, so the launcher, if it is on screen, still lists the
// installed apps (from row 0) and the install is refused only while an app runs.
//   RESV_TAG: ALLOC reserved `sectors` sectors at sector `idx` of the store (bits 9..15, 16..22).
//   INST_TAG: blocks 0..next-1 (1018 B each, as phones send them) are written at sector `idx`.
#define RESV_TAG 0xFC000000u
#define INST_TAG 0xFB000000u
#define BLOCK 1018u
static u32 inst_tag(void) { return fw_bp_ram[0] & 0xFF000000u; }
static u32 inst_idx(void) { return (fw_bp_ram[0] >> 9) & 0x7F; }
static u32 inst_next(void) { return fw_bp_ram[0] & 0x1FF; }
static u32 resv_sectors(void) { return (fw_bp_ram[0] >> 16) & 0x7F; }
static void inst_set(u32 tag, u32 idx, u32 low) { fw_bp_ram[0] = tag | (idx & 0x7F) << 9 | (low & 0x1FF); }
static void resv_set(u32 idx, u32 sectors) { fw_bp_ram[0] = RESV_TAG | (sectors & 0x7F) << 16 | (idx & 0x7F) << 9; }

// A header's state word (from RAM, as every write source here).
static int set_state_word(u32 addr, u32 state)
{
    u32 v = state;
    return store_write(addr, &v, 4);
}

// --- The running app ---
static u32 core_id(void)
{
    u32 n;
    __asm__ volatile("%0 = cnum" : "=r"(n));
    return n;
}

typedef u32 (*fn5_t)(u32, u32, u32, u32, u32);

// A call into the app with range 0 of this core opened down to the CPU window, closed after. Nested
// calls find it open (as in doom). Unexpected limits: nothing is called.
static u32 xip(const void *f, u32 a, u32 b, u32 c, u32 d, u32 e)
{
    volatile u32 *l = LIMITS(core_id());
    u32 low = l[1], high = l[0];
    if ((high & LIMIT_MASK) == OEM_HIGH0 && (low & LIMIT_MASK) == CPU_WINDOW) {
        return ((fn5_t)f)(a, b, c, d, e);
    }
    if ((low & LIMIT_MASK) != OEM_LOW0 || (high & LIMIT_MASK) != OEM_HIGH0) {
        return 0xFFFFFFFFu;
    }
    l[1] = CPU_WINDOW;
    __asm__ volatile("csync");
    u32 r = ((fn5_t)f)(a, b, c, d, e);
    l[1] = low;
    __asm__ volatile("csync");
    return r;
}

static const fapp_t *running(void)
{
    if (mode() != MODE_RUNNING || !fw_bp_ram[1]) {
        return 0;
    }
    return (const fapp_t *)(CPU_WINDOW + scratch()->app + FAPP_HDR_SIZE);
}

static const fapp_host_t HOST;
static void close_app(u32 call_close);

// After every call into the app: an exit() it asked for.
static void after_call(void)
{
    if (running() && (scratch()->flags & F_EXIT)) {
        close_app(1);
        fw_repaint();
    }
}

static u32 call(const void *f, u32 c, u32 d, u32 e)
{
    if (!f) {
        return 0;
    }
    return xip(f, (u32)&HOST, (u32)app_ram(), c, d, e);
}

static void on_app_timer(void)
{
    const fapp_t *a = running();
    if (a) {
        call(a->timer, 0, 0, 0);
        after_call();
    }
}

// Every MONITOR_MS while an app runs: if the screen is no longer on, the app ends before the
// firmware frees its screen buffers (500 ms after screen off).
static void on_monitor(void)
{
    if (running() && DISPLAY_STATE != 2) {
        close_app(1);
    }
}

static void close_app(u32 call_close)
{
    const fapp_t *a = running();
    if (a && call_close) {
        call(a->close, 0, 0, 0);
    }
    if (fw_bp_ram[1]) {
        fw_timer_stop(&scratch()->timer);
    }
    fw_timer_stop((u32 *)&fw_bp_ram[2]);
    fw_bp_ram[2] = 0;
    u32 p = fw_bp_ram[1];
    fw_bp_ram[1] = 0;
    if (p) {
        fw_psram_free((void *)p);
    }
    if (mode() == MODE_RUNNING) {
        set_state(MODE_LAUNCHER, 0);
    }
}

static void fail(u32 err)
{
    set_state(MODE_ERROR, err);
}

// An installed app that is whole and of this ABI: its image's CRC, descriptor and callbacks.
static const fapp_t *check_app(u32 addr, const fapp_store_hdr_t *h)
{
    u32 img = addr + FAPP_HDR_SIZE, len = h->total - FAPP_HDR_SIZE;
    if (h->state != FAPP_STATE_VALID || h->abi != FAPP_ABI || h->ram_size > FAPP_RAM_MAX ||
        crc32_flash(img, len) != h->image_crc) {
        return 0;
    }
    const fapp_t *a = (const fapp_t *)(CPU_WINDOW + img);
    if (a->magic != FAPP_MAGIC || a->abi != FAPP_ABI || a->ram_size != h->ram_size || !a->draw) {
        return 0;
    }
    const u32 lo = CPU_WINDOW + img, hi = lo + len;
    const u32 fns[] = { (u32)a->open, (u32)a->close, (u32)a->draw, (u32)a->input, (u32)a->timer };
    for (u32 i = 0; i < sizeof fns / sizeof fns[0]; i++) {
        if (fns[i] && (fns[i] < lo || fns[i] >= hi)) {
            return 0;
        }
    }
    return a;
}

static void open_app(u32 index)
{
    fapp_store_hdr_t h;
    u32 addr = nth_app(index, &h);
    if (!addr) {
        fail(ERR_GONE);
        return;
    }
    const fapp_t *a = check_app(addr, &h);
    if (!a) {
        fail(ERR_INVALID);
        return;
    }
    u32 n = sizeof(scratch_t) + h.ram_size;
    u32 p = (u32)fw_psram_alloc(n);
    if (!p) {
        fail(ERR_MEMORY);
        return;
    }
    zero((void *)p, n);
    fw_bp_ram[1] = p;
    scratch()->app = addr;
    set_state(MODE_RUNNING, 0);
    fw_bp_ram[2] = 0;
    fw_timer_start((u32 *)&fw_bp_ram[2], "fapp_mon", 0, MONITOR_MS, 1, on_monitor);
    u32 r = call(a->open, 0, 0, 0);
    if (r == 0xFFFFFFFFu) {
        close_app(0);
        fail(ERR_LIMITS);
    } else if (r != 0) {
        close_app(1);
        fail(ERR_REFUSED);
    } else {
        after_call();
    }
}

// --- What the app may call (fapp_host_t) ---
static void h_fill_rect(int x0, int y0, int x1, int y1, u32 rgb) { fw_fill_rect(x0, y0, x1, y1, rgb); }

static void h_text(int x0, int y0, int x1, int y1, int align, const u16 *s, u32 rgb)
{
    if (s) {
        fw_draw_text(x0, y0, x1, y1, align, 0, s, rgb, 0);
    }
}

static void h_number(int x, int y, int anchor, int value, int digits)
{
    u32 kind = (u32)digits & 0xFF, min = ((u32)digits >> 8) & 0xFF;
    const fw_image_t *set = kind == FAPP_DIGITS_44x66 ? fw_digits_44x66
                          : kind == FAPP_DIGITS_12x24 ? fw_digits_12x24 : fw_digits_18x28;
    fw_draw_number(x, y, anchor, value, value < 0 ? -1 : 0, min ? (int)min : 1, set, FW_UI_BASE);
}

// An image of the running app: the GPU reads it from the external flash, relative to the image.
static void h_image(int x, int y, int anchor, const fapp_image_t *img)
{
    if (!running() || !img) {
        return;
    }
    fapp_store_hdr_t h;
    u32 base = scratch()->app + FAPP_HDR_SIZE;
    fw_ext_flash_read(&h, scratch()->app, sizeof h);
    u32 off = (u32)img->data - (CPU_WINDOW + base);
    if (off >= h.total - FAPP_HDR_SIZE || (off & 3)) {
        return;
    }
    fw_image_t f;
    f.loc = 0xFFFFFFFFu;
    f.off = off;
    f.w = img->w;
    f.h = img->h;
    f.kind_size = img->kind_size;
    fw_draw_image_at(x, y, anchor, &f, base);
}

static void h_repaint(void) { fw_repaint(); }

static void h_timer(u32 ms)
{
    if (!running()) {
        return;
    }
    u32 *t = &scratch()->timer;
    if (ms == 0) {
        fw_timer_stop(t);
        *t = 0;
    } else if (*t == 0) {
        fw_timer_start(t, "fapp", 0, ms, 0, on_app_timer);
    } else {
        fw_timer_restart(t, ms);
    }
}

static u32 h_ticks_ms(void)
{
    u32 (*volatile f)(void) = fw_ticks_ms;   // RAM code: by pointer (docs/06)
    return f();
}

static void h_now(fapp_time_t *t)
{
    t->year = fw_now.year;
    t->month = fw_now.month;
    t->day = fw_now.day;
    t->hour = fw_now.hour;
    t->min = fw_now.min;
    t->sec = fw_now.sec;
}

static u32 h_battery(void) { return fw_battery_percent(); }
static void h_vibrate(u32 ms, u32 strength) { fw_vibrate(ms, strength > 100 ? 100 : strength); }

static void h_keep_awake(u32 on)
{
    if (running()) {
        scratch()->flags = on ? scratch()->flags | F_AWAKE : scratch()->flags & ~F_AWAKE;
    }
}

static void h_exit(void)
{
    if (running()) {
        scratch()->flags |= F_EXIT;
    }
}

static const fapp_host_t HOST = {
    FAPP_ABI, h_fill_rect, h_text, h_number, h_image, h_repaint, h_timer, h_ticks_ms, h_now,
    h_battery, h_vibrate, h_keep_awake, h_exit,
};

// --- The launcher ---
static const u16 TXT_TITLE[] = u"Apps";
static const u16 TXT_EMPTY[] = u"Sin apps: instálalas desde Fogg";
static const u16 TXT_MEMORY[] = u"Sin memoria para abrir la app";
static const u16 TXT_INVALID[] = u"La app está dañada o no es compatible";
static const u16 TXT_REFUSED[] = u"La app no pudo empezar";
static const u16 TXT_LIMITS[] = u"Límites de CPU inesperados";
static const u16 TXT_GONE[] = u"La app ya no está";
static const u16 TXT_BACK[] = u"Toca para volver";

#define ROW_Y0 112
#define ROW_H 62

// "Libre: 372 KB · 2 apps"
static void footer(u16 *out, u32 free_kb, u32 apps)
{
    static const u16 A[] = u"Libre: ";
    static const u16 B[] = u" KB · ";
    static const u16 C[] = u" apps";
    u32 n = 0;
    for (u32 i = 0; A[i]; i++) out[n++] = A[i];
    u16 d[10];
    u32 k = 0;
    do { d[k++] = (u16)('0' + free_kb % 10); free_kb /= 10; } while (free_kb);
    while (k) out[n++] = d[--k];
    for (u32 i = 0; B[i]; i++) out[n++] = B[i];
    do { d[k++] = (u16)('0' + apps % 10); apps /= 10; } while (apps);
    while (k) out[n++] = d[--k];
    for (u32 i = 0; C[i]; i++) out[n++] = C[i];
    out[n] = 0;
}

static void draw_launcher(void)
{
    mem_t m;
    memory(&m, 0);
    fw_draw_text(40, 44, 426, 92, FW_TEXT_CENTER, 0, TXT_TITLE, 0xFFFFFF, 0);
    if (m.apps == 0) {
        fw_draw_text(50, 160, 416, 300, FW_TEXT_CENTER, 0, TXT_EMPTY, 0xC0C0C0, 0);
    }
    u32 top = top_row();
    for (u32 r = 0; r < ROWS && top + r < m.apps; r++) {
        fapp_store_hdr_t h;
        if (!nth_app(top + r, &h)) {
            break;
        }
        u16 name[FAPP_NAME_LEN + 1];
        for (u32 i = 0; i < FAPP_NAME_LEN; i++) {
            name[i] = h.name[i];
        }
        name[FAPP_NAME_LEN] = 0;
        int y = ROW_Y0 + (int)r * ROW_H;
        fw_fill_rect(70, y, 396, y + ROW_H - 8, 0x202830);
        fw_draw_text(86, y + 8, 380, y + ROW_H - 16, FW_TEXT_LEFT, 0, name, 0xFFFFFF, 0);
    }
    u16 f[48];
    footer(f, (STORE_END - STORE_START - m.used) / 1024, m.apps);
    fw_draw_text(36, 318, 430, 366, FW_TEXT_CENTER, 0, f, 0x80C0FF, 0);
}

static void draw_error(u32 err)
{
    const u16 *t = err == ERR_MEMORY ? TXT_MEMORY : err == ERR_INVALID ? TXT_INVALID
                 : err == ERR_REFUSED ? TXT_REFUSED : err == ERR_LIMITS ? TXT_LIMITS : TXT_GONE;
    fw_draw_text(50, 130, 416, 290, FW_TEXT_CENTER, 0, t, 0xFF6060, 0);
    fw_draw_text(50, 310, 416, 360, FW_TEXT_CENTER, 0, TXT_BACK, 0xFFFFFF, 0);
}

void on_draw_widget(fw_widget_t *w)
{
    (void)w;
    fw_fill_rect(0, 0, 465, 465, 0x000000);
    const fapp_t *a = running();
    if (a) {
        call(a->draw, 0, 0, 0);
        after_call();
    } else if (mode() == MODE_ERROR) {
        draw_error(top_row());
    } else {
        draw_launcher();
    }
}

u32 on_click(u32 ev, fw_widget_t *w)
{
    (void)w;
    if (ev != FW_TOUCH_CLICK) {
        return 0;
    }
    int x = fw_touch_last[0], y = fw_touch_last[1];
    const fapp_t *a = running();
    if (a) {
        call(a->input, FAPP_TAP, (u32)x, (u32)y);
        after_call();
    } else if (mode() == MODE_ERROR) {
        set_state(MODE_LAUNCHER, 0);
        fw_repaint();
    } else if (y >= ROW_Y0 && y < ROW_Y0 + ROWS * ROW_H && x >= 70 && x <= 396) {
        u32 r = (u32)(y - ROW_Y0) / ROW_H;
        mem_t m;
        memory(&m, 0);
        if (top_row() + r < m.apps) {
            open_app(top_row() + r);
            fw_repaint();
        }
    }
    return 1;
}

u32 on_open(void)
{
    // The window's only widget (in RAM, used by no other window): full screen, our draw and click.
    for (u32 i = 0; i < 32; i++) {
        WIDGET[i] = 0;
    }
    ((volatile u16 *)WIDGET)[2] = 465;
    ((volatile u16 *)WIDGET)[3] = 465;
    ((volatile u32 *)WIDGET)[5] = (u32)on_draw_widget;
    ((volatile u32 *)WIDGET)[6] = (u32)on_click;
    fw_bp_ram[1] = 0;
    fw_bp_ram[2] = 0;
    set_state(MODE_LAUNCHER, 0);
    return 0;
}

void on_close(void)
{
    close_app(1);
    fw_bp_ram[0] = 0;
}

// +32: keys. Crown 26 / 27, back 21.
u32 on_event(u32 key, u32 ev)
{
    const fapp_t *a = running();
    if (key == 26 || key == 27) {
        if (a) {
            call(a->input, FAPP_CROWN, key == 27 ? 1u : (u32)-1, 0);
            after_call();
        } else if (mode() == MODE_LAUNCHER) {
            mem_t m;
            memory(&m, 0);
            u32 top = top_row();
            if (key == 27 && top + ROWS < m.apps) {
                top++;
            } else if (key == 26 && top > 0) {
                top--;
            }
            set_state(MODE_LAUNCHER, top);
            fw_repaint();
        }
        return 1;
    }
    if (key == 21 && a) {
        if (ev == FW_KEY_CLICK) {
            if (!call(a->input, FAPP_BACK, 0, 0)) {
                close_app(1);
            } else {
                after_call();
            }
            fw_repaint();
        }
        return 1;
    }
    return 0;
}

// +44: an app may keep the screen on.
u32 on_awake(void)
{
    return running() && (scratch()->flags & F_AWAKE);
}

// +40: while an app runs, swipes do not leave (the back key does).
u32 on_gesture(u32 dir, u32 *win, u32 *md)
{
    if (running()) {
        return 0;
    }
    return orig_on_gesture(dir, win, md);
}

// +36: press, move and release (when not a tap).
void on_touch_raw(u32 win, u32 kind, int x, int y)
{
    (void)win;
    const fapp_t *a = running();
    if (a && kind >= FW_TOUCH_DOWN && kind <= FW_TOUCH_UP) {
        call(a->input, FAPP_DOWN + kind - FW_TOUCH_DOWN, (u32)x, (u32)y);
        after_call();
    }
}

// --- Menu icon in the external flash, copied once (avoids sub_605f48e's bug) ---
u32 on_menu_open(void)
{
    u8 head[8];
    fw_ext_flash_read(head, __fogg_icon_cycle_icon_ext, 8);
    int same = 1;
    for (u32 i = 0; i < 8 && i < __fogg_icon_cycle_icon_len; i++) {
        if (head[i] != __fogg_icon_cycle_icon_data[i]) {
            same = 0;
            break;
        }
    }
    if (!same) {
        fw_ext_flash_open();
        for (u32 s = 0; s < __fogg_icon_cycle_icon_len; s += SECTOR) {
            fw_ext_flash_erase(0, __fogg_icon_cycle_icon_ext + s);
        }
        fw_ext_flash_write(__fogg_icon_cycle_icon_data, __fogg_icon_cycle_icon_ext, __fogg_icon_cycle_icon_len);
        fw_ext_flash_close();
    }
    return orig_on_menu_open();
}

// --- BLE: queries (op 10) ---
static u32 be32(const u8 *p) { return (u32)p[0] << 24 | (u32)p[1] << 16 | (u32)p[2] << 8 | p[3]; }

static int list_step(u32 addr, const fapp_store_hdr_t *h, void *ctx)
{
    u32 *c = ctx;                           // [skip, sent, resp]
    if (h->state != FAPP_STATE_VALID) {
        return 0;
    }
    if (c[0]) {
        c[0]--;
        return 0;
    }
    fw_resp_t *r = (fw_resp_t *)c[2];
    fw_resp_u32(r, addr);
    fw_resp_u32(r, h->total);
    fw_resp_u32(r, h->ram_size);
    fw_resp_u32(r, h->app_id);
    fw_resp_u8(r, h->version >> 8);
    fw_resp_u8(r, h->version & 0xFF);
    fw_resp_bytes(r, h->name, sizeof h->name);
    return ++c[1] >= LIST_MAX;
}

void on_io_read(u32 key, u32 op, fw_resp_t *r)
{
    if (key != APPS_KEY) {
        orig_on_io_read(key, op, r);
        return;
    }
    const u8 *d = fw_rx_frame + 9;
    u32 n = (u32)fw_rx_frame[2] << 8 | fw_rx_frame[3];  // body length: key 2 + op 1 + data
    u32 len = n >= 3 ? n - 3 : 0;
    u32 cmd = len ? d[0] : 0;
    mem_t m;
    if (cmd == CMD_MEM) {
        memory(&m, 0);
        fw_resp_u8(r, ST_OK);
        fw_resp_u8(r, FAPP_ABI);
        fw_resp_u32(r, STORE_START);
        fw_resp_u32(r, STORE_END);
        fw_resp_u32(r, m.used);
        fw_resp_u32(r, m.largest);
        fw_resp_u32(r, m.apps);
        fw_resp_u32(r, PSRAM_FREE);
        fw_resp_u32(r, PSRAM_MIN);
        fw_resp_u32(r, FAPP_RAM_MAX);
        fw_resp_u8(r, mode() == MODE_RUNNING);
    } else if (cmd == CMD_LIST && len >= 2) {
        memory(&m, 0);
        fw_resp_u8(r, ST_OK);
        fw_resp_u8(r, m.apps);
        u32 c[3] = { d[1], 0, (u32)r };
        walk(list_step, c);
    } else if (cmd == CMD_ALLOC && len >= 9) {
        u32 size = be32(d + 1), ram = be32(d + 5);
        memory(&m, size);
        u32 st = mode() == MODE_RUNNING ? ST_RUNNING
               : ram > FAPP_RAM_MAX ? ST_TOO_MUCH_RAM
               : size < FAPP_HDR_SIZE + sizeof(fapp_t) ? ST_BAD
               : !m.first_fit ? ST_NO_SPACE : ST_OK;
        if (st == ST_OK) {
            // The place the next 07F4 file must land on (install() reads no flash to check it).
            resv_set((m.first_fit - STORE_START) / SECTOR, round_sector(size) / SECTOR);
        }
        fw_resp_u8(r, st);
        fw_resp_u32(r, st == ST_OK ? m.first_fit : 0);
        fw_resp_u32(r, m.largest);
    } else if (cmd == CMD_REMOVE && len >= 6) {
        u32 addr = be32(d + 1);
        fapp_store_hdr_t h;
        u32 st = d[5] != REMOVE_CONFIRM ? ST_BAD
               : !in_store(addr, SECTOR) || !read_hdr(addr, &h) || h.state != FAPP_STATE_VALID ? ST_NOT_FOUND
               : mode() == MODE_RUNNING ? ST_RUNNING : ST_OK;
        if (st == ST_OK) {
            fw_ext_flash_open();
            st = set_state_word(addr, FAPP_STATE_DELETED) ? ST_OK : ST_BAD;
            fw_ext_flash_close();
        }
        fw_resp_u8(r, st);
        fw_resp_u32(r, addr);
    } else {
        fw_resp_u8(r, ST_UNKNOWN);
    }
}

// --- BLE: install (07xx file blocks): [fapp_store_hdr_t, state PENDING][image] ---
static u32 rd_u32_le(const u8 *p)
{
    return (u32)p[0] | ((u32)p[1] << 8) | ((u32)p[2] << 16) | ((u32)p[3] << 24);
}

// First block, from its own bytes: a complete header for the reserved place, and an app image after it.
static u32 check_first(u32 total, const u8 *data, u32 len)
{
    fapp_store_hdr_t h;
    fapp_t f;
    if (len < FAPP_HDR_SIZE + sizeof f) {
        return ACK_HEADER;
    }
    copy(&h, data, FAPP_HDR_SIZE);
    copy(&f, data + FAPP_HDR_SIZE, sizeof f);
    if (h.state != FAPP_STATE_PENDING || h.magic != FAPP_HDR_MAGIC || h.abi != FAPP_ABI ||
        h.hdr_crc != crc32_update(0, (const u8 *)&h + 4, FAPP_HDR_SIZE - 8) || h.total != total ||
        total < FAPP_HDR_SIZE + sizeof f || f.magic != FAPP_MAGIC || f.abi != FAPP_ABI || f.ram_size != h.ram_size) {
        return ACK_HEADER;
    }
    if (h.ram_size > FAPP_RAM_MAX || h.addr != STORE_START + inst_idx() * SECTOR ||
        round_sector(total) > resv_sectors() * SECTOR || !in_store(h.addr, round_sector(total))) {
        return ACK_TOO_BIG;
    }
    return ACK_OK;
}

// A 07F4 file block. Nothing here reads the external flash: on the watch, reading it from this handler
// (BLE writes) stopped the watch before the first write, with the flash open or not (2026-12-01, 0706
// dumps: caller install(), a core spinning on a lock in the flash driver's RAM code) [H]. This does what
// static-image's 07F1 handler does, which works there: open, erase, write, close. The place was
// checked by ALLOC (a query, where reads work) and the image's CRC is checked before it ever runs.
static u32 install(u32 total, u32 offset, const u8 *data, u32 len)
{
    if (mode() == MODE_RUNNING) {
        return ACK_RUNNING;
    }
    if (offset > total || len > total - offset || len == 0) {
        inst_set(0, 0, 0);
        return ACK_ORDER;
    }
    if (offset == 0) {
        if (inst_tag() != RESV_TAG) {
            return ACK_ORDER;               // no ALLOC first
        }
        u32 st = check_first(total, data, len);
        if (st != ACK_OK) {
            fw_bp_ram[0] = 0;
            return st;
        }
        inst_set(INST_TAG, inst_idx(), 0);
    } else if (inst_tag() != INST_TAG || offset != inst_next() * BLOCK) {
        fw_bp_ram[0] = 0;
        return ACK_ORDER;
    }
    u32 base = STORE_START + inst_idx() * SECTOR;
    if (!in_store(base + offset, len)) {
        fw_bp_ram[0] = 0;
        return ACK_TOO_BIG;
    }
    // Each sector is erased when the transfer first reaches it.
    u32 ok = 1;
    fw_ext_flash_open();
    for (u32 s = offset & ~(SECTOR - 1); s < offset + len; s += SECTOR) {
        if (s >= offset) {
            ok &= store_erase(base + s);
        }
    }
    ok &= store_write(base + offset, data, len);
    if (ok && offset + len == total) {
        ok &= set_state_word(base, FAPP_STATE_VALID);
    }
    fw_ext_flash_close();
    if (!ok || offset + len == total) {
        fw_bp_ram[0] = 0;
    } else {
        inst_set(INST_TAG, inst_idx(), inst_next() + 1);
    }
    return ok ? ACK_OK : ACK_FLASH;
}

void on_io_write(u32 key, const u8 *req, u8 *ack)
{
    if (key != APPS_KEY) {
        orig_on_io_write(key, req, ack);
        return;
    }
    *ack = (u8)install(rd_u32_le(req + 1), rd_u32_le(req + 5), (const u8 *)rd_u32_le(req + 9), rd_u32_le(req + 13));
}
