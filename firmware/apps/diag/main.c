// Diagnóstico (ABI 3): qué manda cada botón del reloj, qué dicen el magnetómetro y el acelerómetro, y si
// suena un tono del firmware. Es la prueba previa a cualquier app que use botones, brújula o sonido
// (el radar del dragón): lo que se vea aquí, en el reloj, es lo que hay que mapear en docs/05 con [H].
//
// El magnetómetro y los tonos son botones (MAG y TONO), apagados al abrir: así se prueba cada cosa por
// separado. Se consume todo botón: salir es tocar SALIR, o dejarlo 3 minutos sin tocar nada. Mantener el botón
// superior unos 8 s apaga el reloj igualmente (docs/05).
#include "fapp.h"

#define LOG 5
#define SHOWN 3                    // las que caben en pantalla
#define IDLE_MS 180000u
#define TICK_MS 250u

typedef struct {
    u32 key[LOG], ev[LOG], seq[LOG];   // los últimos botones, el más nuevo en [0]
    u32 total;
    int crown_up, crown_down;
    int tx, ty, taps;
    u32 tone, tone_rc, tone_played;    // el tono que se probará, y lo que devolvió el último
    u32 last_input;
    u32 has_mag;
    fapp_sensors_t s;
    u32 mag_on;                        // lo que pidió el botón MAG (empieza apagado)
    u32 tone_id;                       // el último tono pedido
    u16 buf[48];                       // el texto de cada línea: en `ram`, no en la pila (la pila de la tarea de UI es justa)
} state_t;

static const u16 T_TITLE[] = u"Diagnóstico";
static const u16 T_TONE[] = u"TONO";
static const u16 T_MAG_ON[] = u"MAG: SI";
static const u16 T_MAG_OFF[] = u"MAG: NO";
static const u16 T_EXIT[] = u"SALIR";
static const u16 T_NOKEY[] = u"Pulsa los botones del reloj";

static u16 *put_s(u16 *p, const char *s)
{
    while (*s) {
        *p++ = (u16)*s++;
    }
    return p;
}

static u16 *put_u(u16 *p, u32 v)
{
    char t[10];
    u32 n = 0;
    do {
        t[n++] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    while (n) {
        *p++ = (u16)t[--n];
    }
    return p;
}

static u16 *put_i(u16 *p, int v)
{
    if (v < 0) {
        *p++ = '-';
        return put_u(p, (u32)-v);
    }
    return put_u(p, (u32)v);
}

static u16 *put_hex(u16 *p, u32 v)
{
    for (int i = 28; i >= 0; i -= 4) {
        u32 d = (v >> i) & 15;
        *p++ = (u16)(d < 10 ? '0' + d : 'a' + d - 10);
    }
    return p;
}

// Un decimal con una cifra: 123 -> "12.3".
static u16 *put_d1(u16 *p, int v10)
{
    if (v10 < 0) {
        *p++ = '-';
        v10 = -v10;
    }
    p = put_u(p, (u32)v10 / 10);
    *p++ = '.';
    *p++ = (u16)('0' + (u32)v10 % 10);
    return p;
}

// IEEE-754 de 32 bits -> décimas, sin coma flotante: m * 2^(e-23) * 10 con m reducida a 16 bits.
static int f10(u32 b)
{
    int e = (int)((b >> 23) & 0xFF) - 127, neg = (int)(b >> 31);
    if ((b & 0x7FFFFFFFu) == 0 || e < -20) {
        return 0;
    }
    if (e > 16) {
        return neg ? -999999 : 999999;
    }
    u32 v = (((b & 0x7FFFFF) | 0x800000) >> 8) * 10;   // * 2^(e-15)
    int s = e - 15;
    v = s >= 0 ? v << s : (-s >= 32 ? 0 : v >> -s);
    return neg ? -(int)v : (int)v;
}

static void line(const fapp_host_t *h, int y, const u16 *s, u16 *end, u32 rgb)
{
    *end = 0;
    h->text(40, y, 425, y + 44, FAPP_TEXT_CENTER, s, rgb);
}

// Botones grandes: el relleno es la zona útil de toque (con margen) y el texto va centrado.
static void button(const fapp_host_t *h, int x0, int y0, int x1, int y1, const u16 *label, u32 rgb)
{
    h->fill_rect(x0, y0, x1, y1, rgb);
    h->text(x0, y0 + 6, x1, y1 + 6, FAPP_TEXT_CENTER, label, 0x000000);
}

static u32 open(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    if (h->abi < 3) {
        return 1;
    }
    h->keep_awake(1);
    h->sensors(&s->s);
    s->has_mag = s->s.mag_kind != 0;
    s->last_input = h->ticks_ms();
    h->timer(TICK_MS);
    return 0;
}

static void close(const fapp_host_t *h, void *ram)
{
    (void)ram;
    h->mag(0);
    h->keep_awake(0);
}

static void draw(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    u16 *b = s->buf, *p;
    h->text(60, 14, 405, 54, FAPP_TEXT_CENTER, T_TITLE, 0xFFD060);

    if (!s->total) {
        h->text(40, 50, 425, 94, FAPP_TEXT_CENTER, T_NOKEY, 0x808080);
    }
    for (u32 i = 0; i < SHOWN && i < s->total; i++) {
        p = put_s(b, "tecla ");
        p = put_u(p, s->key[i]);
        p = put_s(p, "  ev ");
        p = put_u(p, s->ev[i]);
        p = put_s(p, "  #");
        p = put_u(p, s->seq[i]);
        line(h, 50 + (int)i * 32, b, p, i ? 0xA0A0A0 : 0xFFFFFF);
    }

    p = put_s(b, "corona ");
    p = put_i(p, s->crown_up - s->crown_down);
    p = put_s(p, "  toque ");
    p = put_i(p, s->tx);
    *p++ = ',';
    p = put_i(p, s->ty);
    line(h, 146, b, p, 0x60C0FF);

    const fapp_sensors_t *m = &s->s;
    p = put_s(b, "mag ");
    p = put_u(p, m->mag_kind);
    *p++ = '/';
    p = put_u(p, m->mag_state);
    *p++ = '/';
    p = put_u(p, m->fusion);
    line(h, 178, b, p, m->mag_kind ? 0x80FF80 : 0xFF6060);

    p = put_s(b, "az ");
    p = put_d1(p, f10(m->out[0]));
    *p++ = ' ';
    p = put_d1(p, f10(m->out[1]));
    *p++ = ' ';
    p = put_d1(p, f10(m->out[2]));
    line(h, 210, b, p, 0xFFFFFF);

    p = put_s(b, "acel ");
    p = put_i(p, m->acc[0]);
    *p++ = ' ';
    p = put_i(p, m->acc[1]);
    *p++ = ' ';
    p = put_i(p, m->acc[2]);
    line(h, 242, b, p, 0xA0A0A0);

    if (s->tone_played) {
        p = put_s(b, "tono ");
        p = put_u(p, s->tone_id);
        p = put_s(p, " ret ");
        p = put_u(p, s->tone_rc == 0xFFFFFFFFu ? 999 : s->tone_rc);
        p = put_s(p, "  sig ");
    } else {
        p = put_s(b, "tono sin probar, sig ");
    }
    p = put_u(p, s->tone);
    line(h, 274, b, p, 0xFFB060);

    button(h, 70, 318, 230, 372, T_TONE, 0xFFD060);
    button(h, 236, 318, 396, 372, s->mag_on ? T_MAG_ON : T_MAG_OFF, s->mag_on ? 0x80FF80 : 0x808080);
    button(h, 126, 380, 340, 432, T_EXIT, 0xFF6060);
}

static u32 input(const fapp_host_t *h, void *ram, u32 ev, int a, int b)
{
    state_t *s = ram;
    s->last_input = h->ticks_ms();
    if (ev == FAPP_KEY) {
        for (u32 i = LOG - 1; i > 0; i--) {
            s->key[i] = s->key[i - 1];
            s->ev[i] = s->ev[i - 1];
            s->seq[i] = s->seq[i - 1];
        }
        s->key[0] = (u32)a;
        s->ev[0] = (u32)b;
        s->seq[0] = ++s->total;
        h->repaint();
        return 1;
    }
    if (ev == FAPP_CROWN) {
        // Si la corona llega como tecla, esto no se ve: las teclas se consumen antes.
        *(a > 0 ? &s->crown_up : &s->crown_down) += 1;
        h->repaint();
        return 1;
    }
    if (ev == FAPP_TAP) {
        s->tx = a;
        s->ty = b;
        s->taps++;
        if (b >= 300 && b <= 376) {                  // la fila de TONO y MAG, con margen
            if (a >= 40 && a < 233) {
                s->tone_id = s->tone;
                s->tone_rc = h->tone(s->tone);
                s->tone_played = 1;
                s->tone = (s->tone + 1) % 4;
            } else if (a >= 233 && a <= 426) {
                s->mag_on = !s->mag_on;
                h->mag(s->mag_on);
            }
        } else if (b > 376 && b <= 445 && a >= 100 && a <= 366) {
            h->exit();
        }
        h->repaint();
        return 1;
    }
    return ev == FAPP_BACK;   // se queda: salir es el botón de pantalla
}

static void timer(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    h->sensors(&s->s);
    if (h->ticks_ms() - s->last_input > IDLE_MS) {
        h->exit();
        return;
    }
    h->repaint();
    h->timer(TICK_MS);
}

FAPP_DESCRIPTOR = { FAPP_MAGIC, FAPP_ABI_KEYS, 0, sizeof(state_t), open, close, draw, input, timer };
