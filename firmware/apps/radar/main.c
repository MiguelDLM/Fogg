// Radar del Dragón (ABI 3 + data ABI 2): radar estático configurable desde Android.
// Lee su configuración (velocidad, volumen, niveles de zoom y esferas por nivel) mediante data_read();
// si no hay datos enviados, usa valores por defecto. Salir con gesto atrás (FAPP_BACK).
#include "fapp.h"
#include "gen_images.h"

#define CX 233
#define CY 233
#define RADAR_R 204
#define MAX_BALLS 3
#define IDLE_AWAKE_MS 60000u
#define CFG_MAGIC 0x52444331u   // "RDC1"

typedef struct {
    u32 magic;
    u16 blink_ms;
    u8 volume;               // 0 = silencio, 1..16 = DAC
    u8 zoom_levels;          // 1..3
    u8 balls_per_zoom[3];    // 1..3 por nivel
    u8 reserved;
} radar_cfg_t;

typedef struct {
    int wx, wy;              // coordenadas fijas en el mundo del radar (zoom 0 = 1x)
} ball_t;

typedef struct {
    u32 rng;
    u32 zoom;
    u32 blink;
    u32 pulse;
    u32 blink_ms;
    u32 last_input;
    u8 volume;
    u8 zoom_levels;
    u8 balls_per_zoom[3];
    ball_t balls[MAX_BALLS];
} state_t;

static u32 next_rng(state_t *s)
{
    u32 x = s->rng ? s->rng : 0x13579BDFu;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    s->rng = x;
    return x;
}

static int isqrt_i(int n)
{
    if (n <= 0) {
        return 0;
    }
    int x = n;
    int y = (x + 1) / 2;
    while (y < x) {
        x = y;
        y = (x + n / x) / 2;
    }
    return x;
}

static void load_cfg(const fapp_host_t *h, state_t *s)
{
    s->blink_ms = 566u;
    s->volume = 16u;
    s->zoom_levels = 3u;
    s->balls_per_zoom[0] = 3u;
    s->balls_per_zoom[1] = 2u;
    s->balls_per_zoom[2] = 1u;

    radar_cfg_t cfg;
    if (h->abi >= 2 && h->data_size() >= sizeof(cfg)
        && h->data_read(0, &cfg, sizeof(cfg)) == sizeof(cfg)
        && cfg.magic == CFG_MAGIC) {
        if (cfg.blink_ms >= 250u && cfg.blink_ms <= 1500u) {
            s->blink_ms = cfg.blink_ms;
        }
        if (cfg.volume <= 16u) {
            s->volume = cfg.volume;
        }
        if (cfg.zoom_levels >= 1u && cfg.zoom_levels <= 3u) {
            s->zoom_levels = cfg.zoom_levels;
        }
        for (u32 i = 0; i < 3; i++) {
            if (cfg.balls_per_zoom[i] >= 1u && cfg.balls_per_zoom[i] <= 3u) {
                s->balls_per_zoom[i] = cfg.balls_per_zoom[i];
            }
        }
    }
}

static void init_balls(state_t *s)
{
    static const int r_min[MAX_BALLS] = { 34, 68, 100 };
    static const int r_max[MAX_BALLS] = { 62, 94, 126 };

    for (u32 i = 0; i < MAX_BALLS; i++) {
        int lo = r_min[i], hi = r_max[i];
        int x = lo, y = 0;
        for (int tries = 0; tries < 24; tries++) {
            int rx = (int)(next_rng(s) % (u32)(2 * hi + 1)) - hi;
            int ry = (int)(next_rng(s) % (u32)(2 * hi + 1)) - hi;
            int r2 = rx * rx + ry * ry;
            if (r2 >= lo * lo && r2 <= hi * hi) {
                x = rx;
                y = ry;
                break;
            }
        }
        s->balls[i].wx = x;
        s->balls[i].wy = y;
    }
}

static void play_snd(const fapp_host_t *h, const state_t *s, u32 op_base)
{
    if (s->volume == 0u) {
        return;
    }
    h->tone(op_base | (((u32)s->volume & 0x1Fu) << 8));
}

static void draw_center_arrow(const fapp_host_t *h)
{
    for (int row = -12; row <= 10; row++) {
        int half = (row + 12) / 2;
        if (half < 1) {
            half = 1;
        }
        h->fill_rect(CX - half - 1, CY + row, CX + half + 1, CY + row, 0x400808);
        h->fill_rect(CX - half, CY + row, CX + half, CY + row, 0xFF2828);
    }
}

static void draw_ball_circle(const fapp_host_t *h, int cx, int cy, u32 bright)
{
    u32 border = bright ? 0xB86000 : 0x482800;
    u32 body   = bright ? 0xFFD820 : 0x7A580C;
    u32 glow   = bright ? 0xFFFFB8 : 0xA88018;

    for (int dy = -8; dy <= 8; dy++) {
        int r_out = isqrt_i(8 * 8 - dy * dy);
        h->fill_rect(cx - r_out, cy + dy, cx + r_out, cy + dy, border);
        if (dy >= -7 && dy <= 7) {
            int r_in = isqrt_i(7 * 7 - dy * dy);
            h->fill_rect(cx - r_in, cy + dy, cx + r_in, cy + dy, body);
        }
    }
    if (bright) {
        for (int dy = -2; dy <= 2; dy++) {
            int r_hi = isqrt_i(2 * 2 - dy * dy);
            h->fill_rect((cx - 2) - r_hi, (cy - 2) + dy, (cx - 2) + r_hi, (cy - 2) + dy, glow);
        }
    }
}

static u32 open(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    if (h->abi < 3) {
        return 1;
    }
    load_cfg(h, s);
    h->keep_awake(1);
    s->last_input = h->ticks_ms();
    s->rng = s->last_input ^ 0xA55A3C19u;
    s->zoom = 0;
    s->blink = 1;
    init_balls(s);
    play_snd(h, s, FAPP_TONE_RADAR_PING);
    h->timer(s->blink_ms);
    return 0;
}

static void close(const fapp_host_t *h, void *ram)
{
    (void)ram;
    h->keep_awake(0);
}

static void draw(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    static const int grid_step[3] = { 46, 68, 96 };
    static const int scale_num[3] = { 10, 13, 16 };
    static const int scale_den[3] = { 10, 10, 10 };
    u32 lvls = s->zoom_levels ? s->zoom_levels : 1u;
    u32 z = s->zoom % lvls;
    int step = grid_step[z];

    h->fill_rect(0, 0, 465, 465, 0x0A3414);

    u32 line_rgb = s->pulse ? 0x30A048 : 0x1B622B;
    for (int d = step; d < 230; d += step) {
        h->fill_rect(CX + d, 16, CX + d, 449, line_rgb);
        h->fill_rect(CX - d, 16, CX - d, 449, line_rgb);
        h->fill_rect(16, CY + d, 449, CY + d, line_rgb);
        h->fill_rect(16, CY - d, 449, CY - d, line_rgb);
    }
    h->fill_rect(CX, 16, CX, 449, 0x2A883E);
    h->fill_rect(16, CY, 449, CY, 0x2A883E);

    u32 vis = s->balls_per_zoom[z];
    if (vis > MAX_BALLS) {
        vis = MAX_BALLS;
    }
    for (u32 i = 0; i < vis; i++) {
        int dx = (s->balls[i].wx * scale_num[z]) / scale_den[z];
        int dy = (s->balls[i].wy * scale_num[z]) / scale_den[z];
        if (dx * dx + dy * dy <= RADAR_R * RADAR_R) {
            draw_ball_circle(h, CX + dx, CY + dy, s->blink);
        }
    }

    draw_center_arrow(h);
    (void)ICON;
}

static u32 input(const fapp_host_t *h, void *ram, u32 ev, int a, int b)
{
    state_t *s = ram;
    (void)b;
    s->last_input = h->ticks_ms();
    h->keep_awake(1);
    if (ev == FAPP_TAP || ev == FAPP_CROWN) {
        u32 lvls = s->zoom_levels ? s->zoom_levels : 1u;
        if (ev == FAPP_CROWN && a < 0) {
            s->zoom = (s->zoom + lvls - 1u) % lvls;
        } else {
            s->zoom = (s->zoom + 1u) % lvls;
        }
        s->pulse = 1;
        s->blink = 1;
        play_snd(h, s, FAPP_TONE_RADAR_BTN);
        h->repaint();
        return 1;
    }
    return 0;   // FAPP_BACK: volver al lanzador
}

static void timer(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    if (h->ticks_ms() - s->last_input > IDLE_AWAKE_MS) {
        h->keep_awake(0);
    }
    s->blink = !s->blink;
    if (s->pulse) {
        s->pulse = 0;
    }
    if (s->blink) {
        play_snd(h, s, FAPP_TONE_RADAR_PING);
    }
    h->repaint();
    h->timer(s->blink_ms);
}

FAPP_DESCRIPTOR = { FAPP_MAGIC, FAPP_ABI_KEYS, FAPP_FLAG_ICON, sizeof(state_t), open, close, draw, input, timer, &ICON };
