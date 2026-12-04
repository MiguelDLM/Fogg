// Notas: las notas que se escriben en la app Fogg del teléfono (Apps del reloj → Notas → Gestionar),
// una por página; la perilla o un toque en los lados las pasa; la hora arriba, al segundo.
// Ejemplo de app de la tienda Fogg con contraparte en el teléfono (apps/sdk/fapp.h, ABI 2: sus datos).
//
// Datos (los escribe el teléfono, little-endian, UTF-16):
//   u16 versión = 1, u16 número de notas, y por nota: u16 n + n unidades de título, u16 m + m de texto.
#include "gen_images.h"

#define TITLE_MAX 64
#define BODY_MAX 480

typedef struct {
    u32 page;
    u32 count;
    u32 loaded;               // página cuyo texto está en title/body (+1; 0: ninguna)
    u16 title[TITLE_MAX + 1];
    u16 body[BODY_MAX + 1];
} state_t;

static const u16 EMPTY[] = u"Sin notas. Escríbelas en la app Fogg: Apps del reloj, Notas, Gestionar.";
static const u16 DAMAGED[] = u"Las notas no se pueden leer. Vuelve a sincronizarlas desde el teléfono.";

static u16 rd16(const fapp_host_t *h, u32 at, u32 *ok)
{
    u16 v = 0;
    if (h->data_read(at, &v, 2) != 2) {
        *ok = 0;
    }
    return v;
}

// Copia hasta `max` unidades de un texto de `n` en `dst` (terminado en 0).
static void rd_text(const fapp_host_t *h, u32 at, u32 n, u16 *dst, u32 max, u32 *ok)
{
    u32 k = n < max ? n : max;
    if (k && h->data_read(at, dst, 2 * k) != 2 * k) {
        *ok = 0;
        k = 0;
    }
    dst[k] = 0;
}

// Lee la nota `page` a title/body; 0 si los datos están rotos.
static u32 load(const fapp_host_t *h, state_t *s)
{
    u32 ok = 1, at = 4;
    for (u32 i = 0; ok && i < s->page; i++) {
        at += 2 + 2 * rd16(h, at, &ok);
        at += 2 + 2 * rd16(h, at, &ok);
    }
    u32 n = rd16(h, at, &ok);
    rd_text(h, at + 2, n, s->title, TITLE_MAX, &ok);
    at += 2 + 2 * n;
    u32 m = rd16(h, at, &ok);
    rd_text(h, at + 2, m, s->body, BODY_MAX, &ok);
    s->loaded = ok ? s->page + 1 : 0;
    return ok;
}

static u32 open(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    u32 ok = 1;
    // Un reloj con el anfitrión de ABI 1 no tiene data_size: sin notas.
    if (h->abi >= 2 && h->data_size() >= 4 && rd16(h, 0, &ok) == 1) {
        s->count = rd16(h, 2, &ok);
    }
    if (!ok) {
        s->count = 0;
    }
    if (s->count) {
        load(h, s);
    }
    h->timer(1000);
    return 0;
}

static void draw(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    fapp_time_t t;
    h->now(&t);
    h->image(233, 60, FAPP_HCENTER | FAPP_VCENTER, &ICON);
    h->number(203, 118, FAPP_HCENTER | FAPP_VCENTER, t.hour, FAPP_DIGITS_18x28);
    h->number(263, 118, FAPP_HCENTER | FAPP_VCENTER, t.min, FAPP_DIGITS_18x28 | FAPP_MIN_DIGITS(2));
    h->fill_rect(231, 112, 234, 115, 0xFFFFFF);
    h->fill_rect(231, 121, 234, 124, 0xFFFFFF);
    if (!s->count) {
        h->text(50, 170, 416, 360, FAPP_TEXT_CENTER, EMPTY, 0xFFFFFF);
        return;
    }
    if (!s->loaded) {
        h->text(50, 170, 416, 360, FAPP_TEXT_CENTER, DAMAGED, 0xFFFFFF);
        return;
    }
    h->text(50, 150, 416, 190, FAPP_TEXT_CENTER, s->title, 0xFFD060);
    h->text(40, 200, 426, 380, FAPP_TEXT_CENTER, s->body, 0xFFFFFF);
    h->number(233, 410, FAPP_HCENTER | FAPP_VCENTER, (int)(s->page + 1), FAPP_DIGITS_12x24);
}

static void turn(const fapp_host_t *h, state_t *s, int d)
{
    if (s->count) {
        s->page = (s->page + s->count + (u32)d) % s->count;
        load(h, s);
    }
    h->repaint();
}

static u32 input(const fapp_host_t *h, void *ram, u32 ev, int a, int b)
{
    (void)b;
    state_t *s = ram;
    if (ev == FAPP_CROWN) {
        turn(h, s, a);
        return 1;
    }
    if (ev == FAPP_TAP) {
        turn(h, s, a < 233 ? -1 : 1);
        return 1;
    }
    return 0;                              // FAPP_BACK: volver a la lista
}

static void timer(const fapp_host_t *h, void *ram)
{
    (void)ram;
    h->repaint();
    h->timer(1000);
}

FAPP_DESCRIPTOR = { FAPP_MAGIC, FAPP_ABI_DATA, FAPP_FLAG_ICON, sizeof(state_t), open, 0, draw, input, timer, &ICON };
