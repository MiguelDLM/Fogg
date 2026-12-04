// Mascota (ABI 4): la mascota virtual que cría la app Fogg del teléfono con los pasos del usuario.
//
// El reloj solo la muestra. Todo lo demás (reglas, historia, dificultad) vive en el teléfono
// (dial-sender, paquete `pet`), que manda aquí, en los datos de la app, una cabecera con el estado y los
// sprites de la etapa actual. El teléfono vuelve a mandarlos solo cuando algo cambia (como mucho una vez
// al día, al cerrar el día), porque cada envío borra y escribe la flash.
//
// Datos (little-endian, offsets como los cuenta data_read):
//   0    pet_hdr_t (128 B)
//   128  sprites RGBA5658-RLE (0x31), cada uno alineado a 4; la cabecera dice dónde (sprite[]).
// Los sprites se dibujan con data_image: la GPU los lee de la flash, sin copiarlos a RAM. El host no
// dibuja nada que no quepa entero dentro de los datos.
//
// Animación por código, sin frames extra: un salto o una respiración según el ánimo, quieta de noche
// (dormida), y el huevo se tambalea. Tocar la pantalla la hace saltar. Atrás sale.
//
// Dos páginas, que cambia la corona: la mascota (nombre, etapa, sprite y racha) y sus estadísticas.
// Con la fuente del reloj una línea ocupa ~50 px (34 de glifo), así que toda caja de texto tiene al
// menos 50 de alto: con menos se cortan las tildes y las letras con cola [H] (2026-12-03).
#include "fapp.h"
#include "gen_images.h"

#define PET_MAGIC 0x3147414Du   // "MAG1"
#define PET_FORMAT 1u
#define PET_SPRITES 2u

enum { ST_EGG, ST_BABY, ST_CHILD, ST_TEEN, ST_ADULT };
enum { FLAG_CHUBBY = 1 };

typedef struct {
    u32 off;            // dentro de los datos
    u16 w, h;
    u32 kind_size;      // como fapp_image_t
} pet_sprite_t;

typedef struct {
    u32 magic;          // 0   PET_MAGIC
    u16 format;         // 4   PET_FORMAT
    u16 sprites;        // 6   cuántos de sprite[] son válidos; se dibuja el 0
    u8 stage, form, flags, mood;     // 8   mood 0..100
    u8 weight, strength;             // 12  0..100; weight 50 es sano, 70 o más es gordita
    u16 streak;                      // 14
    u16 best_streak, age_days;       // 16
    u32 xp;                          // 20
    u32 day;                         // 24  día (desde 1970) del estado que se manda
    u16 name[12];                    // 28  UTF-16, terminado en 0 si es más corto
    u16 label[20];                   // 52  etapa y forma ya traducidas por el teléfono ("Niño · gordito")
    pet_sprite_t sprite[PET_SPRITES];// 92
    u8 reserved[12];                 // 116
} pet_hdr_t;
_Static_assert(sizeof(pet_hdr_t) == 128, "pet_hdr_t");

#define BG 0x323232             // el gris de la lámina: el contorno negro no se pierde sobre negro
#define FRAME_MS 100
#define HOP_MS 600              // salto al tocar
#define GROUND_Y 330            // pies del sprite
#define LINE 50                 // alto de una línea de texto
#define BAR_X0 113
#define BAR_X1 353

static const u16 T_NONE[] = u"Abre Fogg en el teléfono para traer a tu mascota";
static const u16 T_MOOD[] = u"Ánimo";
static const u16 T_WEIGHT[] = u"Peso";
static const u16 T_STRENGTH[] = u"Fuerza";
static const u16 T_STREAK[] = u"Racha ";
static const u16 T_BEST[] = u"Mejor racha ";
static const u16 T_AGE[] = u"Edad ";
static const u16 T_DAYS[] = u" días";
static const u16 T_ZZZ[] = u"Zzz";

typedef struct {
    pet_hdr_t hdr;
    u32 ok;             // la cabecera es válida
    u32 hop_t0;         // ticks del último toque (0: ninguno)
    u32 page;           // 0: la mascota, 1: estadísticas
    u16 line[32];       // una línea compuesta ("Racha N")
} state_t;

static int valid(const pet_hdr_t *p, u32 size)
{
    if (size < sizeof *p || p->magic != PET_MAGIC || p->format != PET_FORMAT || !p->sprites || p->sprites > PET_SPRITES) {
        return 0;
    }
    for (u32 i = 0; i < p->sprites; i++) {
        const pet_sprite_t *s = &p->sprite[i];
        if ((s->off & 3) || s->off < sizeof *p || s->off >= size || (s->kind_size >> 8) > size - s->off) {
            return 0;
        }
    }
    return p->stage <= ST_ADULT;
}

static u32 open(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    if (h->abi < 4) {
        return 1;
    }
    u32 size = h->data_size();
    if (size >= sizeof s->hdr && h->data_read(0, &s->hdr, sizeof s->hdr) == sizeof s->hdr) {
        s->ok = valid(&s->hdr, size);
    }
    if (s->ok) {
        h->timer(FRAME_MS);
    }
    return 0;
}

static void close(const fapp_host_t *h, void *ram)
{
    (void)ram;
    h->timer(0);
}

// Onda triangular 0..amp..0 en `period` ms.
static int tri(u32 t, u32 period, int amp)
{
    u32 p = t % period, half = period / 2;
    return (int)((p < half ? p : period - p) * (u32)amp / half);
}

static int asleep(const fapp_host_t *h)
{
    fapp_time_t t;
    h->now(&t);
    return t.hour >= 22 || t.hour < 7;
}

// Una estadística: su nombre centrado y debajo la barra.
static void bar(const fapp_host_t *h, int y, const u16 *label, u32 value, u32 rgb)
{
    if (value > 100) {
        value = 100;
    }
    h->text(80, y, 386, y + LINE, FAPP_TEXT_CENTER, label, 0xC8C8C8);
    h->fill_rect(BAR_X0, y + LINE - 2, BAR_X1, y + LINE + 10, 0x4A4A4A);
    if (value) {
        h->fill_rect(BAR_X0, y + LINE - 2, BAR_X0 + (int)((BAR_X1 - BAR_X0) * value / 100), y + LINE + 10, rgb);
    }
}

static u16 *put_s(u16 *p, const u16 *s)
{
    while (*s) {
        *p++ = *s++;
    }
    *p = 0;
    return p;
}

static u16 *put_u(u16 *p, u32 v)
{
    u16 tmp[10];
    int n = 0;
    do {
        tmp[n++] = (u16)('0' + v % 10);
        v /= 10;
    } while (v && n < 10);
    while (n) {
        *p++ = tmp[--n];
    }
    *p = 0;
    return p;
}

static void draw(const fapp_host_t *h, void *ram)
{
    state_t *s = ram;
    const pet_hdr_t *p = &s->hdr;
    h->fill_rect(0, 0, 465, 465, BG);
    if (!s->ok) {
        h->text(70, 150, 395, 150 + 3 * LINE + 20, FAPP_TEXT_CENTER, T_NONE, 0xFFFFFF);
        return;
    }
    h->text(60, 20, 405, 20 + LINE, FAPP_TEXT_CENTER, p->name, 0xFFD060);
    if (s->page == 1) {
        bar(h, 96, T_MOOD, p->mood, p->mood >= 30 ? 0x5AD25A : 0xE05050);
        bar(h, 166, T_WEIGHT, p->weight, p->flags & FLAG_CHUBBY ? 0xF0A030 : 0x5AB4F0);
        bar(h, 236, T_STRENGTH, p->strength, 0xF0D040);
        put_u(put_s(s->line, T_BEST), p->best_streak);
        h->text(80, 320, 386, 320 + LINE, FAPP_TEXT_CENTER, s->line, 0xFFFFFF);
        put_s(put_u(put_s(s->line, T_AGE), p->age_days), T_DAYS);
        h->text(100, 370, 366, 370 + LINE, FAPP_TEXT_CENTER, s->line, 0xFFFFFF);
        return;
    }
    h->text(60, 66, 405, 66 + LINE, FAPP_TEXT_CENTER, p->label, 0xC8C8C8);

    // Cómo se mueve: salto al tocar; dormida, quieta; si no, según el ánimo.
    u32 now = h->ticks_ms();
    int sleeping = asleep(h), dx = 0, dy = 0;
    if (s->hop_t0 && now - s->hop_t0 < HOP_MS) {
        dy = -tri(now - s->hop_t0, HOP_MS, 28);
    } else if (sleeping) {
        dy = 0;
    } else if (p->stage == ST_EGG) {
        u32 t = now % 2000;                          // se tambalea un momento cada 2 s
        dx = t < 400 ? tri(t, 200, 6) - 3 : 0;
    } else if (p->mood >= 60) {
        dy = -tri(now, 900, 10);                     // contenta: brinca
    } else if (p->mood >= 30) {
        dy = -tri(now, 1600, 3);                     // normal: respira
    } else {
        dy = tri(now, 2400, 2);                      // triste: se hunde un poco
    }

    const pet_sprite_t *sp = &p->sprite[0];
    int half = sp->w / 3;
    h->fill_rect(233 - half, GROUND_Y + 1, 233 + half, GROUND_Y + 6, 0x262626);   // su sombra
    fapp_image_t img = { (const void *)sp->off, sp->w, sp->h, sp->kind_size };
    h->data_image(233 + dx, GROUND_Y + dy, FAPP_HCENTER | FAPP_BOTTOM, &img);
    if (sleeping) {
        h->text(300, GROUND_Y - sp->h - 40, 420, GROUND_Y - sp->h, FAPP_TEXT_LEFT, T_ZZZ, 0xA0C8FF);
    }

    put_u(put_s(s->line, T_STREAK), p->streak);
    h->text(100, 350, 366, 350 + LINE, FAPP_TEXT_CENTER, s->line, 0xFFFFFF);
}

static u32 input(const fapp_host_t *h, void *ram, u32 ev, int a, int b)
{
    state_t *s = ram;
    (void)a;
    (void)b;
    if (ev == FAPP_CROWN && s->ok) {
        s->page ^= 1;
        h->repaint();
        return 1;
    }
    if (ev == FAPP_TAP && s->ok && s->page == 0) {
        s->hop_t0 = h->ticks_ms();
        if (!s->hop_t0) {
            s->hop_t0 = 1;
        }
        return 1;
    }
    return 0;
}

static void timer(const fapp_host_t *h, void *ram)
{
    (void)ram;
    h->repaint();
    h->timer(FRAME_MS);
}

FAPP_DESCRIPTOR = { FAPP_MAGIC, FAPP_ABI, FAPP_FLAG_ICON, sizeof(state_t), open, close, draw, input, timer, &ICON };
