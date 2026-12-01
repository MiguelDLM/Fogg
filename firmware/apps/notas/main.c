// Notas: páginas de texto fijas, la perilla o un toque en los lados las pasa; la hora arriba,
// al segundo (temporizador del anfitrión). Ejemplo de app de la tienda Fogg (apps/sdk/fapp.h).
#include "gen_images.h"

typedef struct {
    u32 page;
    u32 ticks;      // veces que ha saltado el temporizador
} state_t;

static const u16 P0[] = u"Bienvenido a las apps de Fogg. Gira la perilla o toca los lados para pasar de página.";
static const u16 P1[] = u"Esta app vive en la flash externa y se instaló por Bluetooth, sin reflashear.";
static const u16 P2[] = u"El botón atrás vuelve a la lista de apps.";
static const u16 *const PAGES[] = { P0, P1, P2 };
#define NPAGES (sizeof PAGES / sizeof PAGES[0])

static u32 open(const fapp_host_t *h, void *ram)
{
    (void)ram;
    h->timer(1000);
    return 0;
}

static void draw(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    fapp_time_t t;
    h->now(&t);
    h->image(233, 70, FAPP_HCENTER | FAPP_VCENTER, &ICON);
    h->number(203, 128, FAPP_HCENTER | FAPP_VCENTER, t.hour, FAPP_DIGITS_18x28);
    h->number(263, 128, FAPP_HCENTER | FAPP_VCENTER, t.min, FAPP_DIGITS_18x28 | FAPP_MIN_DIGITS(2));
    h->fill_rect(231, 122, 234, 125, 0xFFFFFF);
    h->fill_rect(231, 131, 234, 134, 0xFFFFFF);
    h->text(40, 160, 426, 370, FAPP_TEXT_CENTER, PAGES[s->page], 0xFFFFFF);
    h->number(233, 400, FAPP_HCENTER | FAPP_VCENTER, (int)(s->page + 1), FAPP_DIGITS_12x24);
}

static void turn(const fapp_host_t *h, state_t *s, int d)
{
    s->page = (s->page + NPAGES + (u32)d) % NPAGES;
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
    state_t *s = ram;
    s->ticks++;
    h->repaint();
    h->timer(1000);
}

FAPP_DESCRIPTOR = { FAPP_MAGIC, FAPP_ABI, 0, sizeof(state_t), open, 0, draw, input, timer };
