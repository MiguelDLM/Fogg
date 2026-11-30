// SPDX-License-Identifier: GPL-2.0-or-later
/* Doom on the Kronos Thunder: doomgeneric's platform (DG_*), the newlib syscalls, and the blob's entry table.
 *
 * The blob is position-dependent and lives in two places:
 *   - code, constants and the .data image in the external flash, executed and read in place through the
 *     sfc1 window (CPU address = 0x4000000 + flash offset; `sfc1_flash_addr2cpu_addr` [L]);
 *   - .data, .bss, the newlib heap and Doom's zone in a fixed PSRAM range (doom.ld).
 * The WAD image (vendor/fm1doom/tools/mkimage.py) is also read in place from the external flash.
 *
 * The watch side is a C mod (firmware/mods/doom): it owns the window, the timer and the input, and calls the
 * entry table below through function pointers (the blob is >8 MB away from app.bin, beyond a direct call).
 * Nothing here knows firmware addresses: the mod passes them in `doom_host`. */
#include <stdint.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/time.h>
#include "doomkeys.h"
#include "doom_api.h"

void doomgeneric_Create(int argc, char **argv);
void doomgeneric_Tick(void);
uint32_t DG_GetTicksMs(void);
extern unsigned char *I_VideoBuffer;             /* CMAP256: the 320 x 200 palette indices */
struct dg_color { uint32_t b:8, g:8, r:8, a:8; };
extern struct dg_color colors[256];

/* doom.ld */
extern uint8_t _data_load[], _data_start[], _data_end[], _bss_start[], _bss_end[];
extern uint8_t _heap_start[], _heap_end[], _zone_start[], _zone_end[], _ram_start[];

const unsigned int fm1_wad_len = DOOM_WAD_LEN;      /* w_file_fm1.c; the image itself is at fm1_wad_image */

static const doom_host_t *host;
typedef uint32_t doom_jmp_t[14];                    /* doom_jmp.S */
int doom_setjmp(doom_jmp_t b);
void doom_longjmp(doom_jmp_t b, int v) __attribute__((noreturn));
static doom_jmp_t bail;
static uint32_t state;              /* DOOM_STATE_* */
static char err_text[96];
static uint32_t err_len;

/* ---- the picture: 320 x 200 palette indices -> DOOM_PIC_W x DOOM_PIC_H on the 466 x 466 screen */
static uint16_t pal[256];
static uint32_t pal_sum = 0xFFFFFFFFu;
static uint16_t xmap[DOOM_PIC_W];
static uint8_t ymap[DOOM_PIC_H];

static void palette(void)
{
    uint32_t i, sum = 0;
    for (i = 0; i < 256u; i++)
        sum = sum * 31u + (colors[i].r << 16 | colors[i].g << 8 | colors[i].b);
    if (sum == pal_sum)
        return;
    pal_sum = sum;
    for (i = 0; i < 256u; i++)      /* the firmware's own RGB888 -> panel RGB565 (byte order included) */
        pal[i] = (uint16_t)host->rgb565(colors[i].r << 16 | colors[i].g << 8 | colors[i].b);
}

static doom_frame_t frame;

/* ---- the keys: a small queue the mod fills from touch and buttons */
#define KQ 32u
static uint8_t kq_key[KQ], kq_down[KQ];
static uint32_t kq_w, kq_r;

static void doom_key(uint32_t key, uint32_t down)
{
    if (kq_w - kq_r < KQ) {
        kq_key[kq_w % KQ] = (uint8_t)key;
        kq_down[kq_w % KQ] = (uint8_t)(down != 0);
        kq_w++;
    }
}

int DG_GetKey(int *pressed, unsigned char *key)
{
    if (kq_r == kq_w)
        return 0;
    *key = kq_key[kq_r % KQ];
    *pressed = kq_down[kq_r % KQ];
    kq_r++;
    return 1;
}

/* ---- touch controls (DOOM_TOUCH_*; see doom_api.h for how the firmware reports touch)
 *   anywhere on the 466 x 466 screen (including the black borders around the picture), held:
 *     left / right third turn, middle upper half walks forward, lower half back;
 *   tapped: middle band (picture + side edges) fires; bottom strip uses (doors, switches, respawn);
 *     top strip cycles weapon.
 * A press becomes movement only after HOLD_MS, so a tap does not also nudge the player. */
#define SCREEN_W 466
#define SCREEN_H 466
#define HOLD_MS 150u
#define PULSE_MS 120u
static uint8_t held;                /* the movement key down now, 0 = none */
static uint8_t pending;             /* the movement key a press will become, after HOLD_MS */
static uint32_t pending_at;
static uint8_t pulse;               /* a tapped key, released at pulse_until */
static uint32_t pulse_until;
static uint8_t weapon;              /* 0 fist, 1 pistol, 2 shotgun: what the top strip cycles */

static uint8_t zone_key(int32_t x, int32_t y)
{
    if (x < 0 || x >= SCREEN_W || y < 0 || y >= SCREEN_H)
        return 0;
    if (x < SCREEN_W / 3)
        return KEY_LEFTARROW;
    if (x >= SCREEN_W * 2 / 3)
        return KEY_RIGHTARROW;
    return y < SCREEN_H / 2 ? KEY_UPARROW : KEY_DOWNARROW;
}

static void hold(uint8_t k)
{
    if (k == held)
        return;
    if (held)
        doom_key(held, 0);
    held = k;
    if (held)
        doom_key(held, 1);
}

static void doom_touch(uint32_t kind, int32_t x, int32_t y)
{
    uint8_t k = zone_key(x, y);
    switch (kind) {
    case DOOM_TOUCH_DOWN:
        pending = k;
        pending_at = host->ticks_ms() + HOLD_MS;
        break;
    case DOOM_TOUCH_MOVE:
        if (held || !pending) {         /* already moving (or dragged in from outside): follow the finger */
            pending = 0;
            hold(k);
        } else {
            pending = k;
        }
        break;
    case DOOM_TOUCH_UP:
        pending = 0;
        hold(0);
        break;
    case DOOM_TOUCH_TAP:
        pending = 0;
        hold(0);
        if (pulse)
            doom_key(pulse, 0);
        if (y < DOOM_PIC_Y) {
            weapon = (uint8_t)((weapon + 1u) % 3u);
            pulse = (uint8_t)('1' + weapon);
        } else if (y >= DOOM_PIC_Y + DOOM_PIC_H) {
            pulse = KEY_USE;
        } else {
            pulse = KEY_FIRE;
        }
        doom_key(pulse, 1);
        pulse_until = host->ticks_ms() + PULSE_MS;
        break;
    }
}

/* Before each tick: a press held long enough starts moving; a tapped key is let go. */
static void touch_time(void)
{
    uint32_t now = host->ticks_ms();          /* touch timing is real time */
    if (pending && (int32_t)(now - pending_at) >= 0) {
        hold(pending);
        pending = 0;
    }
    if (pulse && (int32_t)(now - pulse_until) >= 0) {
        doom_key(pulse, 0);
        pulse = 0;
    }
}

/* ---- doomgeneric */
void DG_Init(void)
{
    uint32_t i;
    for (i = 0; i < DOOM_PIC_W; i++) xmap[i] = (uint16_t)(i * 320u / DOOM_PIC_W);
    for (i = 0; i < DOOM_PIC_H; i++) ymap[i] = (uint8_t)(i * 200u / DOOM_PIC_H);
}
void DG_DrawFrame(void) { host->frame(); }          /* the mod asks the firmware to repaint */
/* Game time is virtual: one tic per doom_tick call. On the watch a tick can take longer than a tic, and a
 * real-time clock made TryRunTics run several tics per call to catch up, starving the UI task (input lag,
 * slow exit) [H]. The game slows down instead. Sleeps move the clock on, so a wait ends at once. */
static uint32_t slept, vtics;
void DG_SleepMs(uint32_t ms) { slept += ms; }
uint32_t DG_GetTicksMs(void) { return vtics * 1000u / 35u + slept; }
void DG_SetWindowTitle(const char *t) { (void)t; }
void fm1_idle(void) {}                              /* w_wad.c, per inflated lump (a watchdog hook on the FM-1) */

/* ---- what newlib asks of an OS */
int _write(int fd, const char *p, int n)
{
    if (fd == 2 && err_len + 1 < sizeof err_text) {     /* stderr: kept for the error screen */
        uint32_t k = (uint32_t)n < sizeof err_text - 1 - err_len ? (uint32_t)n : sizeof err_text - 1 - err_len;
        memcpy(err_text + err_len, p, k);
        err_len += k;
        err_text[err_len] = 0;
    }
    if (host && host->log)
        host->log(p, (uint32_t)n);
    return n;
}
int _read(int fd, char *p, int n) { (void)fd; (void)p; (void)n; return 0; }
int _open(const char *path, int flags, int mode) { (void)path; (void)flags; (void)mode; return -1; }
int _close(int fd) { (void)fd; return -1; }
int _lseek(int fd, int off, int whence) { (void)fd; (void)off; (void)whence; return 0; }
int _isatty(int fd) { (void)fd; return 1; }
int _fstat(int fd, struct stat *st) { (void)fd; (void)st; return -1; }
int _getpid(void) { return 1; }
int _kill(int pid, int sig) { (void)pid; (void)sig; return -1; }
int mkdir(const char *p, mode_t m) { (void)p; (void)m; return -1; }
int _gettimeofday(struct timeval *tv, void *tz)
{
    uint32_t ms = DG_GetTicksMs();
    (void)tz;
    if (tv) { tv->tv_sec = (long)(ms / 1000u); tv->tv_usec = (long)(ms % 1000u) * 1000; }
    return 0;
}

static uint8_t *heap_top;
void *_sbrk(int incr)
{
    uint8_t *p = heap_top ? heap_top : _heap_start;
    if (p + incr > _heap_end)
        return (void *)-1;
    heap_top = p + incr;
    return p;
}

/* I_Error and exit(): back to the mod, which shows the message and closes the app */
void _exit(int code)
{
    (void)code;
    state = DOOM_STATE_STOPPED;
    doom_longjmp(bail, 1);
}

/* i_system.c: the zone is the PSRAM after the heap (doom.ld) */
uint8_t *fm1_zone(int *size)
{
    *size = (int)(_zone_end - _zone_start);
    return _zone_start;
}

/* ---- the entry table */
static uint32_t doom_init(const doom_host_t *h)
{
    static char *argv[] = {"doom", "-iwad", "freedm.wad", "-warp", "1", "-skill", "3", "-nomusic", "-nosound", 0};
    /* our own C startup: .data from the flash image, .bss cleared */
    memcpy(_data_start, _data_load, (size_t)(_data_end - _data_start));
    memset(_bss_start, 0, (size_t)(_bss_end - _bss_start));
    host = h;
    state = DOOM_STATE_RUNNING;
    frame.pal = pal;
    frame.xmap = xmap;
    frame.ymap = ymap;
    if (doom_setjmp(bail) == 0)
        doomgeneric_Create((int)(sizeof argv / sizeof argv[0]) - 1, argv);
    if (state == DOOM_STATE_RUNNING) {
        palette();
        frame.video = I_VideoBuffer;
    }
    return state;
}

static uint32_t diag_last_t0;
static uint8_t diag_have_last;

static uint32_t doom_tick(void)
{
    uint32_t t0 = host->ticks_ms();
    if (diag_have_last) {
        frame.cycle_ms = t0 - diag_last_t0;
    }
    diag_last_t0 = t0;
    diag_have_last = 1;
    if (state == DOOM_STATE_RUNNING && doom_setjmp(bail) == 0) {
        touch_time();
        vtics++;
        doomgeneric_Tick();
        palette();
        frame.video = I_VideoBuffer;
    }
    frame.step_ms = host->ticks_ms() - t0;
    return state;
}

static const char *doom_error(void) { return err_text; }

void fm1_hud(int *v, const char **msg, int *msg_gen);     /* fm1_stubs.c */
static void doom_hud(int32_t v[5])
{
    const char *msg;
    int gen;
    if (state != DOOM_STATE_RUNNING) {
        v[0] = v[1] = v[2] = v[3] = v[4] = -1;
        return;
    }
    fm1_hud((int *)v, &msg, &gen);
}

__attribute__((section(".text.api"), used))
const doom_api_t doom_api = {
    DOOM_API_MAGIC, DOOM_API_VERSION,
    doom_init, doom_tick, &frame, doom_key, doom_touch, doom_error,
    (uint32_t)_ram_start, (uint32_t)_zone_end,
    doom_hud,
};
