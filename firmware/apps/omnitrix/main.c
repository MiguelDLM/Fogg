// Omnitrix (ABI 3): siluetas verdes sobre negro que se eligen con la corona, con la transición del
// reloj de arena, y el destello de la transformación. Sin texto ni vibración.
//
// - Logo (reloj de arena) -> pulsar la corona (tecla 23), tocar la pantalla o girarla: se abre la
//   primera silueta.
// - Girar la corona: el reloj de arena se cierra sobre la silueta, cambia y se vuelve a abrir. Los pasos
//   que llegan mientras tanto se acumulan (girar rápido salta varias).
// - Pulsar la corona o tocar: transformación (el reloj de arena se llena de verde, destello, se apaga)
//   y vuelta al logo.
// - Atrás: de la silueta al logo; desde el logo, salir.
//
// Dibujo: cada silueta es UNA imagen RGBA5658-RLE (un trabajo de GPU). Cada fill_rect es otro trabajo
// que el firmware reserva con malloc, y si la reserva falla reinicia el reloj (imb_malloc 0x60091D8
// [L]): la máscara del reloj de arena usa franjas de varias filas para gastar pocas (MAX_JOBS).
#include "fapp.h"
#include "gen_images.h"

#define CX 233
#define CY 233
#define BW 240                    // caja de las siluetas (siluetas/*.svg)
#define BH 280
#define BX0 (CX - BW / 2)
#define BY0 (CY - BH / 2)
#define BX1 (BX0 + BW - 1)
#define BY1 (BY0 + BH - 1)

#define GREEN 0x46FF5A
#define EDGE 0xB4FFBE             // borde del reloj de arena durante la transición
#define WAIST 24                  // semiancho de la cintura del reloj de arena con apertura 1.0
#define AMAX (5 * 256)            // apertura (Q8) a la que el reloj de arena ya no tapa la caja
#define STEP_PX 8                 // escalón horizontal máximo del borde: decide la altura de franja
#define BAND_MAX 16

#define FRAME_MS 30
#define OPEN_MS 380
#define CLOSE_MS 200
#define FLASH_FILL_MS 320
#define FLASH_HOLD_MS 120
#define FLASH_FADE_MS 480
#define IDLE_MS 20000             // sin tocar nada: la silueta vuelve al logo

enum { M_LOGO, M_OPEN, M_SHOW, M_CLOSE, M_FLASH };

static const fapp_image_t *const SIL[] = { &S1, &S2, &S3, &S4, &S5, &S6 };
#define N_SIL ((int)(sizeof SIL / sizeof SIL[0]))

typedef struct {
    u32 mode;
    u32 t0;            // ticks_ms al empezar la animación en curso
    u32 a_from;        // apertura al empezar a cerrar (puede cerrarse a medio abrir)
    int cur;           // silueta mostrada
    int pending;       // pasos de corona aún no aplicados
    u32 to_logo;       // el cierre en curso termina en el logo
    u32 last_input;
    u32 frames;        // frames dibujados (diagnóstico, leído por la prueba del emulador)
    u32 max_jobs;      // máximo de fill_rect + image en un frame (ídem)
    u32 jobs;
} state_t;

static u32 elapsed(const fapp_host_t *h, const state_t *s) { return h->ticks_ms() - s->t0; }

// 0..256 en `dur` ms, lento al principio y al final: el reloj de arena se ve abrirse.
static u32 smooth(u32 t, u32 dur)
{
    if (t >= dur) {
        return 256;
    }
    u32 p = t * 256 / dur;
    return p * p * (768 - 2 * p) / 65536;
}

static u32 aperture(const fapp_host_t *h, const state_t *s)
{
    u32 t = elapsed(h, s);
    // Cuadráticas: el reloj de arena solo se distingue con apertura pequeña (< ~2), así que la
    // mayor parte del tiempo se pasa ahí.
    if (s->mode == M_OPEN) {
        u32 q = smooth(t, OPEN_MS);
        return q * q / 256 * AMAX / 256;
    }
    if (s->mode == M_CLOSE) {
        u32 q = 256 - (t >= CLOSE_MS ? 256 : t * 256 / CLOSE_MS);
        return s->a_from * (q * q / 256) / 256;
    }
    return AMAX;
}

static void rect(const fapp_host_t *h, state_t *s, int x0, int y0, int x1, int y1, u32 rgb)
{
    if (x0 < 0) {
        x0 = 0;
    }
    if (x1 > 465) {
        x1 = 465;
    }
    if (x1 >= x0 && y1 >= y0) {
        h->fill_rect(x0, y0, x1, y1, rgb);
        s->jobs++;
    }
}

// Semiancho del reloj de arena en la franja [y, y + b) con apertura `a` (Q8): el de su fila más cercana
// a la cintura.
static int half_width(int y, int b, u32 a)
{
    int dy = y > CY ? y - CY : (y + b - 1 < CY ? CY - (y + b - 1) : 0);
    return (int)(((u32)(WAIST + dy) * a) >> 8);
}

static int band_rows(u32 a)
{
    int b = a ? (int)((u32)STEP_PX * 256 / a) : BAND_MAX;
    return b < 2 ? 2 : (b > BAND_MAX ? BAND_MAX : b);
}

// Lo que queda fuera del reloj de arena, en negro sobre la silueta, y su borde.
static void hourglass_mask(const fapp_host_t *h, state_t *s, u32 a)
{
    int b = band_rows(a);
    for (int y = BY0; y <= BY1; y += b) {
        int y1 = y + b - 1 > BY1 ? BY1 : y + b - 1;
        int hw = half_width(y, b, a);
        if (hw >= BW / 2) {
            continue;
        }
        rect(h, s, BX0, y, CX - hw - 2, y1, 0x000000);
        rect(h, s, CX + hw + 2, y, BX1, y1, 0x000000);
        rect(h, s, CX - hw - 1, y, CX - hw, y1, EDGE);
        rect(h, s, CX + hw, y, CX + hw + 1, y1, EDGE);
    }
}

// La transformación, 1: el reloj de arena se llena de verde hasta cubrir la pantalla.
static void hourglass_fill(const fapp_host_t *h, state_t *s, u32 a)
{
    int b = 8;                    // 59 franjas: es un destello, el escalón no se llega a ver
    for (int y = 0; y <= 465; y += b) {
        int hw = half_width(y, b, a);
        rect(h, s, CX - hw, y, CX + hw, y + b - 1 > 465 ? 465 : y + b - 1, GREEN);
    }
}

static u32 scale_rgb(u32 rgb, u32 k)   // k: 0..256
{
    u32 r = (rgb >> 16 & 0xFF) * k >> 8, g = (rgb >> 8 & 0xFF) * k >> 8, bl = (rgb & 0xFF) * k >> 8;
    return r << 16 | g << 8 | bl;
}

static void start(const fapp_host_t *h, state_t *s, u32 mode)
{
    s->mode = mode;
    s->t0 = h->ticks_ms();
    h->timer(FRAME_MS);
    h->repaint();
}

static void close_to(const fapp_host_t *h, state_t *s, u32 logo)
{
    u32 a = aperture(h, s);
    s->to_logo = logo;
    s->a_from = a;
    start(h, s, M_CLOSE);
}

static void press(const fapp_host_t *h, state_t *s)
{
    if (s->mode == M_LOGO) {
        start(h, s, M_OPEN);
    } else if (s->mode == M_SHOW || s->mode == M_OPEN) {
        h->tone(FAPP_TONE_SINE(880, 140));
        start(h, s, M_FLASH);
    }
}

static void crown(const fapp_host_t *h, state_t *s, int d)
{
    if (s->mode == M_LOGO) {
        start(h, s, M_OPEN);
        return;
    }
    if (s->mode == M_FLASH) {
        return;
    }
    s->pending += d;
    if (s->mode != M_CLOSE) {
        close_to(h, s, 0);
    } else {
        s->to_logo = 0;
    }
}

static u32 open(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    if (h->abi < 3) {
        return 1;
    }
    s->mode = M_LOGO;
    s->last_input = h->ticks_ms();
    return 0;
}

static void draw(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    s->jobs = 0;
    u32 t = elapsed(h, s);
    switch (s->mode) {
    case M_LOGO:
        h->image(CX, CY, FAPP_HCENTER | FAPP_VCENTER, &LOGO);
        s->jobs++;
        break;
    case M_SHOW:
        h->image(CX, CY, FAPP_HCENTER | FAPP_VCENTER, SIL[s->cur]);
        s->jobs++;
        break;
    case M_OPEN:
    case M_CLOSE:
        h->image(CX, CY, FAPP_HCENTER | FAPP_VCENTER, SIL[s->cur]);
        s->jobs++;
        hourglass_mask(h, s, aperture(h, s));
        break;
    case M_FLASH:
        if (t < FLASH_FILL_MS) {
            h->image(CX, CY, FAPP_HCENTER | FAPP_VCENTER, SIL[s->cur]);
            s->jobs++;
            // Hasta 2 x AMAX: la cintura llega a los bordes de la pantalla.
            u32 q = smooth(t, FLASH_FILL_MS);
            hourglass_fill(h, s, q * q / 256 * 2 * AMAX / 256);
        } else if (t < FLASH_FILL_MS + FLASH_HOLD_MS) {
            rect(h, s, 0, 0, 465, 465, 0xDCFFE0);
        } else {
            u32 f = t - FLASH_FILL_MS - FLASH_HOLD_MS;
            u32 k = f >= FLASH_FADE_MS ? 0 : 256 - f * 256 / FLASH_FADE_MS;
            if (k) {
                rect(h, s, 0, 0, 465, 465, scale_rgb(GREEN, k * k / 256));
            }
        }
        break;
    }
    s->frames++;
    if (s->jobs > s->max_jobs) {
        s->max_jobs = s->jobs;
    }
}

static void timer(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    u32 t = elapsed(h, s);
    switch (s->mode) {
    case M_OPEN:
        if (t >= OPEN_MS) {
            s->mode = M_SHOW;
            if (s->pending) {               // giros llegados mientras se abría
                close_to(h, s, 0);
                return;
            }
            h->timer(IDLE_MS);
        } else {
            h->timer(FRAME_MS);
        }
        break;
    case M_CLOSE:
        if (t >= CLOSE_MS) {
            if (s->to_logo) {
                s->mode = M_LOGO;
                s->pending = 0;
                h->timer(0);
            } else {
                int n = (s->cur + s->pending) % N_SIL;
                s->cur = n < 0 ? n + N_SIL : n;
                s->pending = 0;
                h->tone(FAPP_TONE_SINE(2400, 20));
                s->mode = M_OPEN;
                s->t0 = h->ticks_ms();
                h->timer(FRAME_MS);
            }
        } else {
            h->timer(FRAME_MS);
        }
        break;
    case M_FLASH:
        if (t >= FLASH_FILL_MS && t < FLASH_FILL_MS + FRAME_MS) {
            h->tone(FAPP_TONE_SINE(1760, 260));
        }
        if (t >= FLASH_FILL_MS + FLASH_HOLD_MS + FLASH_FADE_MS) {
            s->mode = M_LOGO;
            h->timer(0);
        } else {
            h->timer(FRAME_MS);
        }
        break;
    case M_SHOW:
        if (h->ticks_ms() - s->last_input >= IDLE_MS) {
            close_to(h, s, 1);
            return;
        }
        h->timer(IDLE_MS - (h->ticks_ms() - s->last_input));
        return;
    default:
        return;
    }
    h->repaint();
}

static u32 input(const fapp_host_t *h, void *ram, u32 ev, int a, int b)
{
    state_t *s = ram;
    s->last_input = h->ticks_ms();
    switch (ev) {
    case FAPP_KEY:
        if (a == 23) {                     // la corona pulsada [H] (docs/05)
            if (b == 1) {
                press(h, s);
            }
            return 1;
        }
        // En el lanzador, la tecla 5 sigue a la 23 y cierra la ventana [H] (docs/05): aquí no.
        return a == 5;
    case FAPP_TAP:
        press(h, s);
        return 1;
    case FAPP_CROWN:
        crown(h, s, a > 0 ? 1 : -1);
        return 1;
    case FAPP_BACK:
        if (s->mode == M_LOGO) {
            return 0;
        }
        if (s->mode != M_FLASH && !(s->mode == M_CLOSE && s->to_logo)) {
            close_to(h, s, 1);
        }
        return 1;
    }
    return 0;
}

FAPP_DESCRIPTOR = { FAPP_MAGIC, FAPP_ABI_KEYS, FAPP_FLAG_ICON, sizeof(state_t), open, 0, draw, input, timer, &ICON };
