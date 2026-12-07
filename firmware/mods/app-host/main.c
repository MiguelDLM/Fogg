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
//   [0] = HOST_TAG | top row << 8 | mode, 0 when the window is closed; during a transfer, its state
//         (below), with bit 23 set while the launcher is on screen. The main menu (mods/menu) opens an
//         app directly: it writes HOST_TAG | store sector << 8 | MODE_LAUNCH (only while [0] is 0) and
//         opens this window; while that app runs the "top row" is FROM_MENU, and leaving the app goes
//         back to the menu instead of the launcher.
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
// The launcher: a list, one app per row (icon and name), scrolled one app at a time by the crown or
// a drag. A grid cannot hold the names: the system font draws one line of about 50 px with about
// 20 px per letter, so a 12-letter name needs some 250 px [E].
#define VISIBLE 3

#define LIMITS(core) ((volatile u32 *)(0x00FFE218u + (core) * 0x800u))
#define LIMIT_MASK 0x07FFFFFFu
#define OEM_LOW0 0x06000120u
#define OEM_HIGH0 0x0616E63Cu

#define WIDGET ((volatile u8 *)&fw_cycle_widget)

// The store sits in the free tail of the external flash, after the OEM UI pack (ends 0xEFABDF) and
// static-image (0xF00000..0xF80000) and its icon (0xF80000), before xip-probe (0xFE0000) [H: 0xFF].
_Static_assert(STORE_START % SECTOR == 0 && STORE_END % SECTOR == 0, "store not sector-aligned");
_Static_assert(STORE_START >= 0xF81000u && STORE_END <= 0xFE0000u, "store outside the free tail");

enum { MODE_LAUNCHER = 1, MODE_RUNNING = 2, MODE_ERROR = 3, MODE_LAUNCH = 4 };
#define FROM_MENU 1u                        // "top row" of MODE_RUNNING: opened from the main menu
#define HOST_TAG 0xFA000000u
// Errors shown on screen (top byte of the row field in MODE_ERROR).
enum { ERR_MEMORY = 1, ERR_INVALID = 2, ERR_REFUSED = 3, ERR_LIMITS = 4, ERR_GONE = 5 };

// BLE answers (io_read status) and file-block codes (io_write ack).
enum { ST_OK = 0, ST_UNKNOWN = 1, ST_NO_SPACE = 3, ST_TOO_MUCH_RAM = 4, ST_NOT_FOUND = 5, ST_RUNNING = 6,
       ST_BAD = 7 };
enum { ACK_OK = 0, ACK_TOO_BIG = 0x12, ACK_ORDER = 0x13, ACK_RUNNING = 0x14, ACK_FLASH = 0x15, ACK_HEADER = 0x16 };
enum { CMD_MEM = 1, CMD_LIST = 2, CMD_ALLOC = 3, CMD_REMOVE = 4, CMD_DATA = 5 };
#define LIST_MAX 6
#define REMOVE_CONFIRM 0xA5u

typedef struct {
    u32 app;        // store address of the running app's header
    u32 timer;      // the app's one-shot timer
    u32 flags;
    u32 pad;
    u32 sine_dec;
    u32 sine_param[12];
} scratch_t;
// F_TONE: a tone is playing; bits 8-15 and 16-23 keep the audio volumes (GUI+9600 / +9602) to give back.
enum { F_EXIT = 1, F_AWAKE = 2, F_MAG = 4, F_TONE = 8 };
// 16 of 16 is full scale (0 dB) on the DAC table (0x60F7DC0) [L], and no tone lasts longer than TONE_MAX_MS.
#define TONE_VOL 16u
#define TONE_MAX_MS 2000u


// --- Breadcrumbs (TRACE=1 only): where the UI task was, kept in the free sector 0xFE0000 so that they
// outlive a reset; read them with `jlufw ble mem ext 0xFE0000 4096 out.bin`. One word each: tag (8 bits),
// not-"app_core" flag (1), display state (3), time in 16 ms units (20); the first word is the magic. Flash
// closed when reading. Not written from BLE handlers (a read there hung the watch [H]).
#if TRACE
#define TRACE_BASE 0xFE0000u
#define TRACE_WORDS 1024u
#define TRACE_MAGIC 0x7ACE0001u
_Static_assert(TRACE_BASE >= STORE_END && TRACE_BASE + 4 * TRACE_WORDS <= 0xFE1000u, "trace sector");

static u32 trace_word(u32 i)
{
    u32 v;
    fw_ext_flash_read(&v, TRACE_BASE + 4 * i, 4);
    return v;
}

static void trace_put(u32 i, u32 v)
{
    fw_ext_flash_open();
    fw_ext_flash_write(&v, TRACE_BASE + 4 * i, 4);
    fw_ext_flash_close();
}

static void trace_put_next(u32 v);

static void trace(u32 tag)
{
    // Bit 23 of the word: the caller is not the task named "app_core" (the check failed on the watch
    // on its own, so it only marks the entry now) [H].
    const char *(*volatile cur)(void) = fw_os_current_task;
    const char *n = cur();
    static const char ui[] = "app_core";
    u32 other = 0;
    for (u32 i = 0; i < 8; i++) {
        if (!n || n[i] != ui[i]) {
            other = 1;
            break;
        }
    }
    if (trace_word(0) != TRACE_MAGIC) {
        fw_ext_flash_open();
        fw_ext_flash_erase(0, TRACE_BASE);
        fw_ext_flash_close();
        trace_put(0, TRACE_MAGIC);
    }
    u32 lo = 1, hi = TRACE_WORDS;                    // first free word, by bisection
    while (lo < hi) {
        u32 mid = (lo + hi) / 2;
        if (trace_word(mid) == 0xFFFFFFFFu) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    if (lo >= TRACE_WORDS) {                         // full: start again, the end is what matters
        fw_ext_flash_open();
        fw_ext_flash_erase(0, TRACE_BASE);
        fw_ext_flash_close();
        trace_put(0, TRACE_MAGIC);
        lo = 1;
    }
    u32 (*volatile t)(void) = fw_ticks_ms;
    trace_put(lo, (tag & 0xFF) << 24 | other << 23 | (DISPLAY_STATE & 7) << 20 | ((t() >> 4) & 0xFFFFF));
}

// A tag with a 24-bit value instead of the time (tags 0xE0..0xEF).
static void trace_val(u32 tag, u32 val)
{
    u32 lo = 1, hi = TRACE_WORDS;
    while (lo < hi) {
        u32 mid = (lo + hi) / 2;
        if (trace_word(mid) == 0xFFFFFFFFu) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    if (lo < TRACE_WORDS) {
        trace_put(lo, (tag & 0xFF) << 24 | (val & 0xFFFFFF));
    }
}

// The PSRAM heap (doc 01 §5): free now, minimum free, live blocks.
static void trace_heap(u32 tag)
{
    trace_val(tag, *(volatile u32 *)(GUI + 3140));
    trace_val(tag + 1, *(volatile u32 *)(GUI + 3144));
    trace_val(tag + 2, *(volatile u32 *)(GUI + 3152));
}
// Inside the host's drawing calls, only during the first two draws after an open (a reset hit the first one).
#define F_DRAWS 0x30u                                // flags bits 4-5: draws done, up to 2
#define dtrace(tag) do { if (running() && !(scratch()->flags & 0x20u)) trace(tag); } while (0)
#else
#define trace(tag) ((void)0)
#define trace_heap(tag) ((void)0)
#define trace_val(tag, val) ((void)0)
#define dtrace(tag) ((void)0)
#endif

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

// What an entry takes in the store: its image in whole sectors, then its data area.
static u32 span(const fapp_store_hdr_t *h) { return round_sector(h->total) + h->data_size; }
// Where its data area starts: a u32 length (0xFFFFFFFF: none), then the bytes.
static u32 data_at(u32 addr, const fapp_store_hdr_t *h) { return addr + round_sector(h->total); }
static int abi_ok(u32 abi) { return abi >= 1 && abi <= FAPP_ABI; }

// A header that belongs where it is (whatever its state), or 0.
static int read_hdr(u32 addr, fapp_store_hdr_t *h)
{
    fw_ext_flash_read(h, addr, sizeof *h);
    // FAPP_T_CORE_SIZE, not sizeof(fapp_t): an app built before the `icon` field existed must stay
    // valid at exactly the size it always had (fapp.h).
    return h->magic == FAPP_HDR_MAGIC && h->addr == addr && h->total >= FAPP_HDR_SIZE + FAPP_T_CORE_SIZE &&
           (h->data_size & (SECTOR - 1)) == 0 && h->data_size <= STORE_END - STORE_START &&
           in_store(addr, round_sector(h->total)) && in_store(addr, span(h)) &&
           h->hdr_crc == crc32_update(0, (const u8 *)h + 4, FAPP_HDR_SIZE - 8);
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
            a += span(&h);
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
    m->used += span(h);
    m->apps++;
    m->gap_start = addr + span(h);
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
    if (h->state == FAPP_STATE_VALID && addr < r[1] && r[0] < addr + span(h)) {
        ((u32 *)ctx)[2] = 1;
        return 1;
    }
    return 0;
}

// An install in progress lives in fw_bp_ram[0] (no RAM of its own; [1] and [2] belong to a running
// app), under its own tag: mode() reads it as 0, so the launcher, if it is on screen, still lists the
// installed apps (from row 0) and the install is refused only while an app runs.
// Bit 23 (W_OPEN) says the launcher is on screen: the transfer keeps it when the window opens or
// closes, and gives the launcher its state back when it ends (transfer_end). Before, the end wrote 0 and
// the open launcher lost its state (the crown stopped scrolling it), and opening or closing the window
// cut the transfer: the pet's phone side sends its data at any time [E].
//   RESV_TAG: ALLOC reserved `sectors` sectors at sector `idx` of the store (bits 9..15, 16..22).
//   INST_TAG: blocks 0..next-1 (1018 B each, as phones send them) are written at sector `idx`.
#define RESV_TAG 0xFC000000u
#define INST_TAG 0xFB000000u
// The same for an app's data (CMD_DATA, then a 07F4 file): `idx` is its data area's first sector.
#define DRSV_TAG 0xFD000000u
#define DATA_TAG 0xFE000000u
#define BLOCK 1018u
#define W_OPEN (1u << 23)
static u32 inst_tag(void) { return fw_bp_ram[0] & 0xFF000000u; }
static int in_transfer(void)
{
    u32 t = inst_tag();
    return t == RESV_TAG || t == INST_TAG || t == DRSV_TAG || t == DATA_TAG;
}
// Is the launcher window on screen (with or without a transfer)?
static int window_open(void)
{
    return in_transfer() ? (fw_bp_ram[0] & W_OPEN) != 0 : (fw_bp_ram[0] & 0xFF000000u) == HOST_TAG;
}
// The transfer is over (done, cut or refused): the launcher's state if it is on screen, else nothing.
static void transfer_end(void) { fw_bp_ram[0] = window_open() ? HOST_TAG | MODE_LAUNCHER : 0; }
static u32 inst_idx(void) { return (fw_bp_ram[0] >> 9) & 0x7F; }
static u32 inst_next(void) { return fw_bp_ram[0] & 0x1FF; }
static u32 resv_sectors(void) { return (fw_bp_ram[0] >> 16) & 0x7F; }
static void inst_set(u32 tag, u32 idx, u32 low)
{
    u32 open = window_open() ? W_OPEN : 0;
    fw_bp_ram[0] = tag | open | (idx & 0x7F) << 9 | (low & 0x1FF);
}
static void resv_set(u32 idx, u32 sectors)
{
    u32 open = window_open() ? W_OPEN : 0;
    fw_bp_ram[0] = RESV_TAG | open | (sectors & 0x7F) << 16 | (idx & 0x7F) << 9;
}
static void drsv_set(u32 idx, u32 sectors)
{
    u32 open = window_open() ? W_OPEN : 0;
    fw_bp_ram[0] = DRSV_TAG | open | (sectors & 0x7F) << 16 | (idx & 0x7F) << 9;
}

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
static u32 from_menu(void) { return mode() == MODE_RUNNING && top_row() == FROM_MENU; }

// An app opened from the main menu leaves to the menu, as the firmware's own apps do.
static void leave(u32 back)
{
    if (back) {
        fw_window_back();
    } else {
        fw_repaint();
    }
}

static void after_call(void)
{
    if (running() && (scratch()->flags & F_EXIT)) {
        u32 back = from_menu();
        close_app(1);
        leave(back);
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
        trace(0x62);
        call(a->timer, 0, 0, 0);
        trace(0x63);
        after_call();
    }
}

// Every MONITOR_MS while an app runs: if the screen is no longer on, the app ends before the
// firmware frees its screen buffers (500 ms after screen off).
static void on_monitor(void)
{
#if TRACE
    u32 (*volatile tk)(void) = fw_ticks_ms;
    if ((tk() & 0x3FFu) < MONITOR_MS) {              // a heartbeat about once a second
        trace(0x66);
    }
#endif
    if (running() && DISPLAY_STATE != 2) {
        trace(0x31);
        close_app(1);
    }
}

static const char *tone_path(u32 id)
{
    switch (id) {
    case FAPP_TONE_BT: return "mnt/sdfile/res/tone/bt.*";
    case FAPP_TONE_LOW_POWER: return "mnt/sdfile/res/tone/low_power.*";
    case FAPP_TONE_MUSIC: return "mnt/sdfile/res/tone/music.*";
    case FAPP_TONE_POWER_ON: return "mnt/sdfile/res/tone/power_on.*";
    default: return 0;
    }
}

// Ends the app's tone (if any) and gives the volumes back. The timer is kept for the next tone.
static void tone_end(u32 stop_timer)
{
    if (!fw_bp_ram[1]) {
        return;
    }
    scratch_t *s = scratch();
    if (stop_timer && s->pad) {
        fw_timer_stop(&s->pad);
        s->pad = 0;
    }
    if (s->flags & F_TONE) {
        u32 f = s->flags;
        s->flags = f & ~(F_TONE | 0xFFFF00u);
        if (s->sine_dec) {
            fw_sine_close(s->sine_dec);
            s->sine_dec = 0;
        } else {
            for (u32 i = 0; tone_path(i); i++) {
                fw_tone_stop(tone_path(i));
            }
        }
        fw_audio_volume(1, (f >> 8) & 0xFF);
        fw_audio_volume(3, (f >> 16) & 0xFF);
    }
}

static void on_tone_timer(void) { tone_end(0); }

static void close_app(u32 call_close)
{
    trace(0x20 | call_close);
    const fapp_t *a = running();
    if (a && call_close) {
        call(a->close, 0, 0, 0);
    }
    trace(0x22);
    if (fw_bp_ram[1]) {
        fw_timer_stop(&scratch()->timer);
        tone_end(1);
    }
    trace(0x23);
    if (fw_bp_ram[1] && (scratch()->flags & F_MAG)) {
        fw_mag_stop();
    }
    trace(0x24);
    fw_timer_stop((u32 *)&fw_bp_ram[2]);
    fw_bp_ram[2] = 0;
    u32 p = fw_bp_ram[1];
    fw_bp_ram[1] = 0;
    trace(0x25);
    if (p) {
        fw_psram_free((void *)p);
    }
    trace(0x26);
    if (mode() == MODE_RUNNING) {
        set_state(MODE_LAUNCHER, 0);
    }
    trace(0x27);
    trace_heap(0xE4);
}

static void fail(u32 err)
{
    set_state(MODE_ERROR, err);
}

// An installed app that is whole and of this ABI: its image's CRC, descriptor and callbacks.
static const fapp_t *check_app(u32 addr, const fapp_store_hdr_t *h)
{
    u32 img = addr + FAPP_HDR_SIZE, len = h->total - FAPP_HDR_SIZE;
    if (h->state != FAPP_STATE_VALID || !abi_ok(h->abi) || h->ram_size > FAPP_RAM_MAX ||
        crc32_flash(img, len) != h->image_crc) {
        return 0;
    }
    const fapp_t *a = (const fapp_t *)(CPU_WINDOW + img);
    if (a->magic != FAPP_MAGIC || a->abi != h->abi || a->ram_size != h->ram_size || !a->draw) {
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

static void open_at(u32 addr, const fapp_store_hdr_t *hp, u32 from_menu)
{
    fapp_store_hdr_t h;
    copy(&h, hp, sizeof h);
    const fapp_t *a = check_app(addr, &h);
    if (!a) {
        fail(ERR_INVALID);
        return;
    }
    trace(0x01);
    trace_heap(0xE0);
    u32 n = sizeof(scratch_t) + h.ram_size;
    u32 p = (u32)fw_psram_alloc(n);
    trace_val(0xE3, p);
    if (!p) {
        fail(ERR_MEMORY);
        return;
    }
    zero((void *)p, n);
    fw_bp_ram[1] = p;
    scratch()->app = addr;
    set_state(MODE_RUNNING, from_menu ? FROM_MENU : 0);
    fw_bp_ram[2] = 0;
    fw_timer_start((u32 *)&fw_bp_ram[2], "fapp_mon", 0, MONITOR_MS, 1, on_monitor);
    trace(0x02);
    u32 r = call(a->open, 0, 0, 0);
    trace(0x03);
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

static void open_app(u32 index)
{
    fapp_store_hdr_t h;
    u32 addr = nth_app(index, &h);
    if (!addr) {
        fail(ERR_GONE);
        return;
    }
    open_at(addr, &h, 0);
}

// --- What the app may call (fapp_host_t) ---
static void h_fill_rect(int x0, int y0, int x1, int y1, u32 rgb)
{
    dtrace(0xA2);
    fw_fill_rect(x0, y0, x1, y1, rgb);
    dtrace(0xA3);
}

static void h_text(int x0, int y0, int x1, int y1, int align, const u16 *s, u32 rgb)
{
    if (s) {
        dtrace(0xA0);
#if TRACE
        if (running() && !(scratch()->flags & 0x20u)) {
            volatile u32 here;                       // its address: how deep the stack is
            trace_val(0xE9, (u32)&here);
        }
#endif
        fw_draw_text(x0, y0, x1, y1, align, 0, s, rgb, 0);
        dtrace(0xA1);
    }
}

static void h_number(int x, int y, int anchor, int value, int digits)
{
    u32 kind = (u32)digits & 0xFF, min = ((u32)digits >> 8) & 0xFF;
    const fw_image_t *set = kind == FAPP_DIGITS_44x66 ? fw_digits_44x66
                          : kind == FAPP_DIGITS_12x24 ? fw_digits_12x24 : fw_digits_18x28;
    dtrace(0xA4);
    fw_draw_number(x, y, anchor, value, value < 0 ? -1 : 0, min ? (int)min : 1, set, FW_UI_BASE);
    dtrace(0xA5);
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

static u32 h_data_size(void);

// Bytes an image takes: RLE ones say it (kind_size >> 8), raw rows are padded to 4 bytes. 0: a kind the
// firmware draws differently, or a size that cannot be right.
static u32 image_bytes(const fapp_image_t *img)
{
    u32 kind = img->kind_size & 0xFFu;
    if (kind == 0x11u || kind == 0x31u) {
        return img->kind_size >> 8;
    }
    u32 bpp = kind == 0x01u ? 2 : kind == 0x21u ? 3 : 0;
    if (!bpp || !img->w || !img->h || img->w > 466u || img->h > 466u) {
        return 0;
    }
    return ((img->w * bpp + 3u) & ~3u) * img->h;
}

// ABI 4: an image inside the running app's data; `img->data` is its offset there. Drawn only if all of it
// lies in the data the phone sent, so the GPU never reads past it into the next app.
static void h_data_image(int x, int y, int anchor, const fapp_image_t *img)
{
    if (!running() || !img || !img->w || !img->h) {
        return;
    }
    u32 off = (u32)img->data, size = image_bytes(img), n = h_data_size();
    if (!size || (off & 3) || off >= n || size > n - off) {
        return;
    }
    fapp_store_hdr_t h;
    read_hdr(scratch()->app, &h);
    u32 base = scratch()->app + FAPP_HDR_SIZE;
    fw_image_t f;
    f.loc = 0xFFFFFFFFu;
    f.off = data_at(scratch()->app, &h) + 4 + off - base;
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
    trace(0x60);
    if (running()) {
        scratch()->flags |= F_EXIT;
    }
}

// The running app's data (ABI 2), read in the UI task, where flash reads work [H].
static u32 h_data_size(void)
{
    fapp_store_hdr_t h;
    if (!running() || !read_hdr(scratch()->app, &h) || h.data_size < 4) {
        return 0;
    }
    u32 n;
    fw_ext_flash_read(&n, data_at(scratch()->app, &h), 4);
    return n == 0xFFFFFFFFu || n > h.data_size - 4 ? 0 : n;
}

static u32 h_data_read(u32 offset, void *dst, u32 n)
{
    u32 size = h_data_size();
    if (!size || offset >= size || !dst) {
        return 0;
    }
    if (n > size - offset) {
        n = size - offset;
    }
    fapp_store_hdr_t h;
    read_hdr(scratch()->app, &h);
    fw_ext_flash_read(dst, data_at(scratch()->app, &h) + 4 + offset, n);
    return n;
}

// ABI 3. The magnetometer is started and stopped as the compass window does (0x605F1F6 / 0x605F278) [L];
// it stays under this app's flag so that closing the app always stops it.
static void h_mag(u32 on)
{
    if (!running()) {
        return;
    }
    u32 f = scratch()->flags;
    trace(0x78 | (on ? 1 : 0));
    if (on && !(f & F_MAG)) {
        scratch()->flags = f | F_MAG;
        fw_mag_start();
    } else if (!on && (f & F_MAG)) {
        scratch()->flags = f & ~F_MAG;
        fw_mag_stop();
    }
}

#define GUI_U8(o) (*(volatile u8 *)(GUI + (o)))
#define GUI_U32(o) (*(volatile u32 *)(GUI + (o)))
#define GUI_S16(o) (*(volatile short *)(GUI + (o)))

static void h_sensors(fapp_sensors_t *s)
{
    if (!s) {
        return;
    }
    trace(0x90);
    s->mag_kind = GUI_U8(151);
    s->mag_state = GUI_U8(60);
    s->fusion = GUI_U8(5444);
    for (u32 i = 0; i < 3; i++) {
        s->out[i] = GUI_U32(5432 + 4 * i);
        s->field[i] = GUI_U32(5196 + 4 * i);
        s->acc[i] = GUI_S16(426 + 2 * i);
    }
}

// The firmware's own tones or sine beeps; one at a time, at TONE_VOL, for at most TONE_MAX_MS:
// the host stops it and gives the volumes back (also when the app closes).
static u32 h_tone(u32 id)
{
    if (!running()) {
        return 0xFFFFFFFFu;
    }
    u32 is_sine = (id & 0x80000000u) != 0;
    const char *path = is_sine ? 0 : tone_path(id);
    if (!is_sine && !path) {
        return 0xFFFFFFFFu;
    }
    scratch_t *s = scratch();
    trace(0x70 | (is_sine ? 0x0Fu : id));
    tone_end(0);
    u32 vol = TONE_VOL;
    if ((id & 0xFFFF0000u) == 0xC0000000u) {
        u32 req_vol = (id >> 8) & 0xFFu;
        if (req_vol >= 1u && req_vol <= 16u) {
            vol = req_vol;
        }
    }
    u32 v1 = GUI_U8(9600), v3 = GUI_U8(9602);
    fw_audio_volume(1, vol);
    fw_audio_volume(3, vol);
    u32 dur = TONE_MAX_MS;
    if (is_sine) {
        u32 cnt = 1;
        u32 radar_op = id & 0xFFFF00FFu;
        if (radar_op == 0xC0000001u) {
            // Radar button chirp (2875 Hz 60 ms -> 2050 Hz 120 ms -> 2975 Hz until timer stops at 380 ms; freq in Hz * 512 [L]).
            // Last segment uses pts=0x7FFFFFFF so audio_dec_sine_app_close is only called once by tone_end().
            cnt = 3;
            s->sine_param[0]  = 2875u * 512u; s->sine_param[1]  = 60u * 16u;   s->sine_param[2]  = 0; s->sine_param[3]  = 80u;
            s->sine_param[4]  = 2050u * 512u; s->sine_param[5]  = 120u * 16u;  s->sine_param[6]  = 0; s->sine_param[7]  = 100u;
            s->sine_param[8]  = 2975u * 512u; s->sine_param[9]  = 0x7FFFFFFFu; s->sine_param[10] = 0; s->sine_param[11] = 90u;
            dur = 380u;
        } else if (radar_op == 0xC0000002u) {
            // Radar constant ping (2125 Hz 150 ms -> 4275 Hz until timer stops at 420 ms; freq in Hz * 512 [L]).
            cnt = 2;
            s->sine_param[0] = 2125u * 512u; s->sine_param[1] = 150u * 16u; s->sine_param[2] = 0; s->sine_param[3] = 100u;
            s->sine_param[4] = 4275u * 512u; s->sine_param[5] = 0x7FFFFFFFu; s->sine_param[6] = 0; s->sine_param[7] = 100u;
            dur = 420u;
        } else {
            u32 freq = (id >> 12) & 0x3FFFu;
            u32 ms = id & 0xFFFu;
            if (freq < 200u) freq = 200u;
            if (freq > 6000u) freq = 6000u;
            if (ms < 20u) ms = 20u;
            if (ms > TONE_MAX_MS) ms = TONE_MAX_MS;
            s->sine_param[0] = freq * 512u;
            s->sine_param[1] = 0x7FFFFFFFu;
            s->sine_param[2] = 0;
            s->sine_param[3] = 100u;
            dur = ms + 150u;
            if (dur > TONE_MAX_MS) dur = TONE_MAX_MS;
        }
        u32 dec = fw_sine_create(s->sine_param, cnt, 1);
        if (!dec) {
            fw_audio_volume(1, v1);
            fw_audio_volume(3, v3);
            return 1;
        }
        s->sine_dec = dec;
        fw_sine_open(dec);
    } else {
        u32 rc = fw_tone_play(path, 0, 0);
        if (rc) {
            fw_audio_volume(1, v1);
            fw_audio_volume(3, v3);
            return rc;
        }
    }
    s->flags = (s->flags & ~0xFFFF00u) | F_TONE | (v1 << 8) | (v3 << 16);
    if (!s->pad) {
        fw_timer_start(&s->pad, "fapptone", 0, dur, 0, on_tone_timer);
    } else {
        fw_timer_restart(&s->pad, dur);
    }
    return 0;
}

static const fapp_host_t HOST = {
    FAPP_ABI, h_fill_rect, h_text, h_number, h_image, h_repaint, h_timer, h_ticks_ms, h_now,
    h_battery, h_vibrate, h_keep_awake, h_exit, h_data_size, h_data_read, h_mag, h_sensors, h_tone,
    h_data_image,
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

#define LIST_Y0 104
#define ROW_H 96
#define ICON_CX 97
#define NAME_X0 148
#define NAME_X1 436
#define NAME_H 52
#define ICON_SIZE 74

// Enough to safely read an app's `flags`/`icon` from the launcher list, without check_app's
// whole-image CRC (too costly to repeat for every visible row on every redraw — that check is
// for safety before *running* the app's code, not for reading one data pointer). The header is
// already read_hdr-valid by construction (nth_app only returns entries walk() found that way).
static const fapp_t *peek_app(u32 addr, const fapp_store_hdr_t *h)
{
    const fapp_t *a = (const fapp_t *)(CPU_WINDOW + addr + FAPP_HDR_SIZE);
    if (a->magic != FAPP_MAGIC || a->abi != h->abi || a->ram_size != h->ram_size) {
        return 0;
    }
    return a;
}

// An app's own icon (FAPP_FLAG_ICON), validated the same way h_image validates a running app's
// image — bounded to lie inside this app's own image — except by (addr, h) since no app has to
// be running to list the launcher. Returns 0 (draw the generic tile instead) for any app that
// predates this field: its `flags` is always the literal 0 it was compiled with (fapp.h), so this
// never reads past the original, guaranteed-present 32 bytes of its fapp_t for such an app.
static int draw_app_icon(u32 addr, const fapp_store_hdr_t *h, const fapp_t *a, int cx, int cy)
{
    if (!(a->flags & FAPP_FLAG_ICON) || !a->icon) {
        return 0;
    }
    const fapp_image_t *img = a->icon;
    u32 base = addr + FAPP_HDR_SIZE;
    u32 off = (u32)img->data - (CPU_WINDOW + base);
    if (off >= h->total - FAPP_HDR_SIZE || (off & 3)) {
        return 0;
    }
    fw_image_t f;
    f.loc = 0xFFFFFFFFu;
    f.off = off;
    f.w = img->w;
    f.h = img->h;
    f.kind_size = img->kind_size;
    fw_draw_image_at(cx, cy, FAPP_HCENTER | FAPP_VCENTER, &f, base);
    return 1;
}

// A generic tile for an app with no icon: a flat colour square (picked from the app id, so
// neighbours in the list are not all identical) and its name's first letter.
static void draw_generic_icon(u32 app_id, u16 first, int cx, int cy)
{
    static const u32 COLORS[] = { 0x3A5A8C, 0x5A3A8C, 0x3A8C5A, 0x8C5A3A, 0x8C3A5A, 0x3A8C8C };
    u32 color = COLORS[app_id % (sizeof COLORS / sizeof COLORS[0])];
    int h = ICON_SIZE / 2;
    fw_fill_rect(cx - h, cy - h, cx + h, cy + h, color);
    u16 s[2] = { first, 0 };
    fw_draw_text(cx - h, cy - h, cx + h, cy + h, FW_TEXT_CENTER, 0, s, 0xFFFFFF, 0);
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
    for (u32 i = 0; i < VISIBLE && top + i < m.apps; i++) {
        fapp_store_hdr_t h;
        u32 addr = nth_app(top + i, &h);
        if (!addr) {
            break;
        }
        int cx = ICON_CX, cy = LIST_Y0 + (int)i * ROW_H + ROW_H / 2;
        const fapp_t *a = peek_app(addr, &h);
        u16 name[FAPP_NAME_LEN + 1];
        for (u32 k = 0; k < FAPP_NAME_LEN; k++) {
            name[k] = h.name[k];
        }
        name[FAPP_NAME_LEN] = 0;
        if (!a || !draw_app_icon(addr, &h, a, cx, cy)) {
            draw_generic_icon(h.app_id, name[0], cx, cy);
        }
        fw_draw_text(NAME_X0, cy - NAME_H / 2, NAME_X1, cy + NAME_H / 2, FW_TEXT_LEFT, 0, name, 0xFFFFFF, 0);
    }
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
        trace(0x53);
#if TRACE
        volatile u32 here;
        trace_val(0xE8, (u32)&here);
#endif
        call(a->draw, 0, 0, 0);
        trace(0x54);
#if TRACE
        if (!(scratch()->flags & 0x20u)) {           // count the draws: 0 -> 1 -> 2 (flags bits 4-5)
            scratch()->flags += 0x10u;
        }
#endif
        after_call();
    } else if (mode() == MODE_ERROR) {
        trace(0x52);
        draw_error(top_row());
    } else {
        trace(0x51);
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
    trace(0x10);
    if (a) {
        call(a->input, FAPP_TAP, (u32)x, (u32)y);
        trace(0x11);
        after_call();
    } else if (mode() == MODE_ERROR) {
        set_state(MODE_LAUNCHER, 0);
        fw_repaint();
    } else if (y >= LIST_Y0 && y < LIST_Y0 + VISIBLE * ROW_H) {
        u32 i = (u32)(y - LIST_Y0) / ROW_H;
        mem_t m;
        memory(&m, 0);
        if (top_row() + i < m.apps) {
            open_app(top_row() + i);
            fw_repaint();
        }
    }
    return 1;
}

u32 on_open(void)
{
    trace(0x40);
    // The window's only widget (in RAM, used by no other window): full screen, our draw and click.
    for (u32 i = 0; i < 32; i++) {
        WIDGET[i] = 0;
    }
    ((volatile u16 *)WIDGET)[2] = 465;
    ((volatile u16 *)WIDGET)[3] = 465;
    ((volatile u32 *)WIDGET)[5] = (u32)on_draw_widget;
    ((volatile u32 *)WIDGET)[6] = (u32)on_click;
    u32 launch = mode() == MODE_LAUNCH ? STORE_START + top_row() * SECTOR : 0;
    fw_bp_ram[1] = 0;
    fw_bp_ram[2] = 0;
    if (in_transfer()) {
        fw_bp_ram[0] |= W_OPEN;          // a transfer goes on; the launcher comes back when it ends
    } else {
        set_state(MODE_LAUNCHER, 0);
        fapp_store_hdr_t h;
        if (launch && launch < STORE_END && read_hdr(launch, &h) && h.state == FAPP_STATE_VALID) {
            open_at(launch, &h, 1);      // opened from the main menu (mods/menu)
        } else if (launch) {
            fail(ERR_GONE);
        }
    }
    return 0;
}

void on_close(void)
{
    trace(0x30);
    close_app(1);
    if (in_transfer()) {
        fw_bp_ram[0] &= ~W_OPEN;         // the transfer goes on, with no window to give back
    } else {
        fw_bp_ram[0] = 0;
    }
}

// +32: keys. Crown 26 / 27, back 21.
u32 on_event(u32 key, u32 ev)
{
    const fapp_t *a = running();
    trace(0x80 | (key & 0x1F));
    // ABI 3 apps see every key the window gets, before the crown and back are translated for them.
    if (a && a->abi >= 3) {
        u32 used = call(a->input, FAPP_KEY, key, ev);
        after_call();
        if (used || !running()) {
            fw_repaint();
            return 1;
        }
        a = running();
    }
    if (key == 26 || key == 27) {
        if (a) {
            call(a->input, FAPP_CROWN, key == 27 ? 1u : (u32)-1, 0);
            after_call();
        } else if (mode() == MODE_LAUNCHER) {
            mem_t m;
            memory(&m, 0);
            u32 top = top_row();
            if (key == 27 && top + VISIBLE < m.apps) {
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
                u32 back = from_menu();
                close_app(1);
                leave(back);
            } else {
                after_call();
                fw_repaint();
            }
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
//
// In the launcher (no app running), fw_bp_ram[1]/[2] are free (on_open zeroes them and
// running() cannot return true outside MODE_RUNNING, so nothing else reads them as a
// scratch pointer while here): reused to track a vertical drag, one app per ROW_H of travel, the same step the crown already takes (key 26/27 in on_event).
// Dragging down (finger moves down, y increases) steps back, same direction as the crown's key 26.
void on_touch_raw(u32 win, u32 kind, int x, int y)
{
    (void)win;
    const fapp_t *a = running();
    if (a && kind >= FW_TOUCH_DOWN && kind <= FW_TOUCH_UP) {
        call(a->input, FAPP_DOWN + kind - FW_TOUCH_DOWN, (u32)x, (u32)y);
        after_call();
        return;
    }
    if (a || mode() != MODE_LAUNCHER) {
        return;
    }
    if (kind == FW_TOUCH_DOWN) {
        fw_bp_ram[1] = (u32)y;
        fw_bp_ram[2] = 0;
        return;
    }
    if (kind == FW_TOUCH_UP) {
        fw_bp_ram[1] = 0;
        fw_bp_ram[2] = 0;
        return;
    }
    if (kind != FW_TOUCH_MOVE || !fw_bp_ram[1]) {
        return;
    }
    int acc = (int)fw_bp_ram[2] + (y - (int)fw_bp_ram[1]);
    fw_bp_ram[1] = (u32)y;
    u32 top = top_row();
    u32 moved = 0;
    while (acc >= ROW_H || acc <= -ROW_H) {
        mem_t m;
        memory(&m, 0);
        if (acc >= ROW_H && top > 0) {
            top--;
            acc -= ROW_H;
        } else if (acc <= -ROW_H && top + VISIBLE < m.apps) {
            top++;
            acc += ROW_H;
        } else {
            acc = 0;
            break;
        }
        moved = 1;
    }
    fw_bp_ram[2] = (u32)acc;
    if (moved) {
        set_state(MODE_LAUNCHER, top);
        fw_repaint();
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
    } else if (cmd == CMD_DATA && len >= 9) {
        // An app's data comes next as a 07F4 file of `size` bytes (u32 length + content): check the
        // app and its data area here, where reads work, and reserve it for the file.
        u32 addr = be32(d + 1), size = be32(d + 5);
        fapp_store_hdr_t h;
        u32 st = !in_store(addr, SECTOR) || !read_hdr(addr, &h) || h.state != FAPP_STATE_VALID ? ST_NOT_FOUND
               : mode() == MODE_RUNNING ? ST_RUNNING
               : size < 4 || size > h.data_size ? ST_NO_SPACE : ST_OK;
        if (st == ST_OK) {
            drsv_set((data_at(addr, &h) - STORE_START) / SECTOR, round_sector(size) / SECTOR);
        }
        fw_resp_u8(r, st);
        fw_resp_u32(r, st == ST_OK || st == ST_NO_SPACE ? h.data_size : 0);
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
    if (h.state != FAPP_STATE_PENDING || h.magic != FAPP_HDR_MAGIC || !abi_ok(h.abi) ||
        h.hdr_crc != crc32_update(0, (const u8 *)&h + 4, FAPP_HDR_SIZE - 8) || h.total != total ||
        total < FAPP_HDR_SIZE + sizeof f || f.magic != FAPP_MAGIC || f.abi != h.abi || f.ram_size != h.ram_size ||
        (h.data_size & (SECTOR - 1))) {
        return ACK_HEADER;
    }
    if (h.ram_size > FAPP_RAM_MAX || h.addr != STORE_START + inst_idx() * SECTOR ||
        h.data_size > resv_sectors() * SECTOR || span(&h) > resv_sectors() * SECTOR || !in_store(h.addr, span(&h))) {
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
        transfer_end();
        return ACK_ORDER;
    }
    if (offset == 0 && inst_tag() == DRSV_TAG) {
        // An app's data: its length first, and it must fit the area CMD_DATA checked.
        if (len < 4 || total > resv_sectors() * SECTOR || rd_u32_le(data) != total - 4) {
            transfer_end();
            return ACK_TOO_BIG;
        }
        inst_set(DATA_TAG, inst_idx(), 0);
    } else if (offset == 0) {
        if (inst_tag() != RESV_TAG) {
            return ACK_ORDER;               // no ALLOC (or CMD_DATA) first
        }
        u32 st = check_first(total, data, len);
        if (st != ACK_OK) {
            transfer_end();
            return st;
        }
        inst_set(INST_TAG, inst_idx(), 0);
    } else if ((inst_tag() != INST_TAG && inst_tag() != DATA_TAG) || offset != inst_next() * BLOCK) {
        transfer_end();
        return ACK_ORDER;
    }
    u32 tag = inst_tag();
    u32 base = STORE_START + inst_idx() * SECTOR;
    if (!in_store(base + offset, len)) {
        transfer_end();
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
    if (ok && offset + len == total && tag == INST_TAG) {
        ok &= set_state_word(base, FAPP_STATE_VALID);
    }
    fw_ext_flash_close();
    if (!ok || offset + len == total) {
        transfer_end();
    } else {
        inst_set(tag, inst_idx(), inst_next() + 1);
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
