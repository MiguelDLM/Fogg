// Menú principal unificado (docs/08 §2).
//
// Los 5 estilos del menú principal piden a su "adaptador" cuántas filas hay y, por fila, cómo se dibuja
// y qué hace al tocarla. El firmware toma la app de cada fila de una tabla fija en flash: Lista y
// Burbujas de una de 26 filas (con títulos), Panal, Cuadrícula y Rodillo de otra de 37 (solo iconos).
// Este mod sustituye esas funciones por las suyas, que leen una sola lista: así los 5 estilos muestran
// las mismas apps, y la lista podrá cambiar sin recompilar.
//
// Las funciones de fila reproducen las del firmware [L] (decomp/fw_605c000.c: 0x605F5EC, 0x605F9DE,
// 0x605FC08, 0x605FC56, 0x605FB04, 0x605FD28, 0x605FDB6 y las pulsaciones 0x605F9BC, 0x605FD04,
// 0x605FB36, 0x605FD84, 0x605FE16), con la app de la fila como argumento en vez de leída de la tabla.
// Con MENU_LIST 0 (las tablas del fabricante) dibujan exactamente lo mismo: tests/menu_mod.rs lo compara.
//
// Con MENU_LIST 1 la lista es la del sector MENU_EXT de la flash externa, si el móvil escribió una
// válida (clave MENU_KEY, abajo), o la de este fichero. Una fila puede ser una app del firmware o una
// app de la tienda (mods/app-host): su nombre sale de su cabecera y su icono del que trae para el
// lanzador, escalado por el firmware al hueco de 80 px (nada se copia: cero bytes de más). Tocarla
// abre la ventana de app-host pidiéndole esa app (fw_bp_ram[0] = MODE_LAUNCH, mods/app-host/main.c).
// Los mods no tienen RAM: cada dibujo lee de la flash lo que necesita (unas decenas de bytes, en la
// tarea de la interfaz, donde leer la flash es seguro).
#include "gen.h"
#include "../../apps/sdk/fapp.h"

#define GUI 0x0015BBF0u
#define TAB26 ((const u8 *)0x060F1E78u)     // fila -> app_id (Lista, Burbujas)
#define TAB37 ((const u8 *)0x060F4574u)     // fila -> app_id (Panal, Cuadrícula, Rodillo)
#define TITLES ((const u32 *)0x060FBD40u)   // fila de TAB26 -> tabla de 18 idiomas
#define ICONS 0x060AE220u                   // + app_id * 16: descriptor del icono (pack UI)
#define HC_XY ((const signed char *)(0x060F8D40u + 0x323Du)) // Panal: celda de cada fila (x, y)
#define BUBBLE_RING ((const fw_image_t *)0x060EEF84u)
#define TEXT_STYLE (GUI + 10092)
#define MAX_ROWS 37                          // búfer de posiciones del firmware (GUI+1076, 37 x 8 B)
#define F1_1 0x3F8CCCCDu                     // 1.1f, 1.3f, 1.6f: escalas de icono del firmware
#define F1_3 0x3FA66666u
#define F1_6 0x3FCCCCCDu

typedef struct {
    short x, y;
    u32 size;
} pos_t;

extern void menu_set_pos(u32 row, const pos_t *p);
extern void menu_icon(int x, int y, const fw_image_t *d, u32 anchor, u32 scale_bits);
extern const pos_t *menu_get_pos(u32 row);
extern void menu_zoom(int x, int y, u32 size);
extern void menu_dispatch(u32 app_id);
extern u32 menu_rtl(void);
extern u32 menu_font(void);
extern void menu_text(int x0, int y0, int x1, int y1, u32 font, u32 center, const u16 *t, u32 rgb, u32 style);
extern u32 menu_hc_find(u32 widget);
extern void menu_hc_zoom(u32 w, u32 h, u32 k, int dx, int dy, u32 a, u32 b);
extern void menu_hc_refuse(u32 kind, u32 f_bits);
extern const u16 *fw_localized(u32 table);
extern u32 orig_on_menu_open(void);
extern void orig_on_io_read(u32 key, u32 op, fw_resp_t *r);

// --- Títulos que el firmware no tiene como fila con nombre ---
static const u16 SETTINGS_EN[] = u"Settings";
static const u16 SETTINGS_ES[] = u"Ajustes";
static const u16 DIALPAD_EN[] = u"Dial pad";
static const u16 DIALPAD_ES[] = u"Marcador";
// 18 idiomas en el orden del firmware (EN, RU, ES, ...): el español es el 3.º; los demás, en inglés.
#define LANGS(en, es) { (u32)en, (u32)en, (u32)es, (u32)en, (u32)en, (u32)en, (u32)en, (u32)en, (u32)en, \
                        (u32)en, (u32)en, (u32)en, (u32)en, (u32)en, (u32)en, (u32)en, (u32)en, (u32)en }
static const u32 T_SETTINGS[18] = LANGS(SETTINGS_EN, SETTINGS_ES);
static const u32 T_DIALPAD[18] = LANGS(DIALPAD_EN, DIALPAD_ES);

// Título de un app_id que no está en TAB26: tablas de 18 idiomas del firmware (de los menús de
// Herramientas y Ajustes) [L], o las nuestras.
static u32 extra_title(u32 id)
{
    switch (id) {
    case 2: return (u32)T_DIALPAD;
    case 10: return 0x060F8990u;     // Notification / Notificaciones
    case 18: return 0x060D9B94u;     // World Clock / Reloj mundial
    case 21: return 0x060FA6D8u;     // Standby Dial (pantalla siempre activa)
    case 22: return (u32)T_SETTINGS;
    case 23: return 0x060DF50Cu;     // Calculator
    case 24: return 0x060E1168u;     // Menu style
    case 26: return 0x060DF294u;     // Calendar
    case 31: return 0x060E0CA8u;     // Do Not Disturb
    case 32: return 0x060E09F4u;     // Adjust brightness
    case 34: return 0x060E0F40u;     // Language switch
    }
    return (u32)T_SETTINGS;          // no ocurre con la lista de abajo
}

static u32 title_of(u32 id)
{
    for (u32 r = 0; r < 26; r++) {
        if (TAB26[r] == id) {
            return TITLES[r];
        }
    }
    return extra_title(id);
}

static const fw_image_t *icon_of(u32 id)
{
    return (const fw_image_t *)(ICONS + id * 16);
}

// --- Una fila: app del firmware (id) o de la tienda (cabecera en addr, con su app_id) ---
#define APPS_ID 35                           // la ventana de app-host (la de Salud femenina)
#define CPU_WINDOW 0x04000000u               // la flash externa vista por la CPU (app-host)
#define UI_BASE 0x594000u                    // lo que 0x605F48E suma siempre al descriptor (AGENTS.md)
#define HOST_TAG 0xFA000000u                 // app-host: fw_bp_ram[0] = HOST_TAG | sector << 8 | modo
#define MODE_LAUNCH 4u

typedef struct {
    u32 store;                               // 0: app del firmware
    u32 id;                                  // app_id del firmware, o el de la tienda
    u32 addr;                                // cabecera en la tienda
} item_t;

typedef struct {
    u32 magic;
    u8 count, format;
    u16 zero;
    u32 sum;
} menu_hdr_t;

typedef struct {
    u32 ref;                                 // < 0x100: app_id del firmware; si no, cabecera en la tienda
    u32 app_id;                              // de la tienda (0 para el firmware)
} menu_entry_t;

#define MENU_MAGIC 0x314E4D46u               // "FMN1"
#define MENU_FORMAT 1

// La suma de la lista, entrada a entrada (empieza en MENU_MAGIC ^ n).
static u32 sum_step(u32 s, const menu_entry_t *e)
{
    s = (s << 5 | s >> 27) ^ e->ref;
    return (s << 5 | s >> 27) ^ e->app_id;
}
#define CHUNK 8                              // entradas leídas de una vez: 64 B de pila

// Una app del firmware que este menú sabe dibujar: está en alguna de sus dos tablas.
static int fw_app(u32 id)
{
    for (u32 r = 0; r < 37; r++) {
        if (TAB37[r] == id || (r < 26 && TAB26[r] == id)) {
            return 1;
        }
    }
    return 0;
}

static int store_ref(u32 ref) { return ref >= STORE_START && ref < STORE_END && (ref & 0xFFFu) == 0; }

static int entry_ok(const menu_entry_t *e)
{
    return e->ref < 0x100u ? fw_app(e->ref) && e->app_id == 0 : store_ref(e->ref);
}

// --- La lista ---
#if MENU_LIST == 1
// Sin Tensión (7) ni Estrés (5), que no miden nada (docs/02 §2-3), ni Bolsa (20). La fila 35 (Salud femenina) se
// queda: con app-host su ventana es el lanzador «Apps» (mods/app-host/mod.txt, cycle_*).
static const u8 LIST[] = {
    // La Lista del fabricante (con Herramientas: la única entrada a la Linterna)...
    25, 4, 8, 6, 0, 37, 1, 33, 11, 13, 16, 17, 12, 14, 9, 15, 36, 35, 19, 3, 40, 41, 42,
    // ... y los atajos que solo tenían Panal, Cuadrícula y Rodillo.
    22, 10, 32, 31, 21, 24, 34, 23, 26, 18, 2,
};
_Static_assert(sizeof LIST <= MAX_ROWS, "el firmware guarda como mucho 37 posiciones de fila");

// La cabecera del sector, si es una lista válida (la suma la comprueba quien lee las entradas).
static u32 saved_count(menu_hdr_t *h)
{
    fw_ext_flash_read(h, MENU_EXT, sizeof *h);
    return h->magic == MENU_MAGIC && h->format == MENU_FORMAT && h->count >= 1 && h->count <= MAX_ROWS
           ? h->count : 0;
}

static menu_entry_t *saved_entry(u32 i, menu_entry_t *e)
{
    fw_ext_flash_read(e, MENU_EXT + sizeof(menu_hdr_t) + i * sizeof *e, sizeof *e);
    return e;
}

// La lista guardada, comprobada entera (suma y cada entrada); su número de filas, o 0.
static u32 saved_list(menu_hdr_t *h)
{
    u32 n = saved_count(h);
    if (!n) {
        return 0;
    }
    u32 s = MENU_MAGIC ^ n;
    menu_entry_t e[CHUNK];
    for (u32 i = 0; i < n; i += CHUNK) {
        u32 k = n - i < CHUNK ? n - i : CHUNK;
        fw_ext_flash_read(e, MENU_EXT + sizeof *h + i * sizeof e[0], k * sizeof e[0]);
        for (u32 j = 0; j < k; j++) {
            if (!entry_ok(&e[j])) {
                return 0;
            }
            s = sum_step(s, &e[j]);
        }
    }
    return s == h->sum ? n : 0;
}

static u32 count(void)
{
    menu_hdr_t h;
    u32 n = saved_list(&h);
    return n ? n : sizeof LIST;
}

static void item(u32 row, item_t *it)
{
    menu_hdr_t h;
    menu_entry_t e;
    u32 n = saved_list(&h);
    it->store = 0;
    it->addr = 0;
    if (!n) {
        it->id = row < sizeof LIST ? LIST[row] : APPS_ID;
    } else if (row >= n) {
        it->id = APPS_ID;                    // la lista cambió con el menú abierto
    } else if (saved_entry(row, &e)->ref < 0x100u) {
        it->id = e.ref;
    } else {
        it->store = 1;
        it->addr = e.ref;
        it->id = e.app_id;
    }
}
static void item26(u32 row, item_t *it) { item(row, it); }
static void item37(u32 row, item_t *it) { item(row, it); }
#define COUNT26 count()
#define COUNT37 count()
#else
#define COUNT26 26
#define COUNT37 37
static void item26(u32 row, item_t *it) { it->store = 0; it->addr = 0; it->id = TAB26[row]; }
static void item37(u32 row, item_t *it) { it->store = 0; it->addr = 0; it->id = TAB37[row]; }
#endif

// Una app de la tienda instalada donde la fila dice (si no, la fila se dibuja como «Apps»).
static int store_hdr(const item_t *it, fapp_store_hdr_t *h)
{
    if (!it->store) {
        return 0;
    }
    fw_ext_flash_read(h, it->addr, sizeof *h);
    return h->magic == FAPP_HDR_MAGIC && h->addr == it->addr && h->state == FAPP_STATE_VALID &&
           h->app_id == it->id && h->total > FAPP_HDR_SIZE + FAPP_T_CORE_SIZE;
}

// scale * num / den con los bits de un float positivo, sin coma flotante.
static u32 fscale(u32 f, u32 num, u32 den)
{
    if ((int)f <= 0 || !den) {
        return f;
    }
    u32 e = (f >> 23) & 0xFF;
    unsigned long long m = (unsigned long long)((f & 0x7FFFFFu) | 0x800000u) * num / den;
    while (m >= 0x1000000ull) {
        m >>= 1;
        e++;
    }
    while (m < 0x800000ull) {
        m <<= 1;
        e--;
    }
    return e << 23 | ((u32)m & 0x7FFFFFu);
}

// El icono de la fila. Las apps de la tienda: el suyo (en su imagen, flash externa), escalado a 80 px
// por quien dibuja con escala (*scale); sin icono propio, el de «Apps».
static const fw_image_t *row_icon(const item_t *it, fw_image_t *buf, u32 *scale)
{
    fapp_store_hdr_t h;
    if (!it->store) {
        return icon_of(it->id);
    }
    if (store_hdr(it, &h)) {
        u32 img = it->addr + FAPP_HDR_SIZE, len = h.total - FAPP_HDR_SIZE;
        fapp_t a;
        fw_ext_flash_read(&a, img, sizeof a);
        u32 ip = (u32)a.icon - CPU_WINDOW;
        if (a.magic == FAPP_MAGIC && (a.flags & FAPP_FLAG_ICON) && h.total >= FAPP_HDR_SIZE + sizeof a &&
            ip >= img && ip + sizeof(fapp_image_t) <= img + len) {
            fapp_image_t im;
            fw_ext_flash_read(&im, ip, sizeof im);
            u32 data = (u32)im.data - CPU_WINDOW;
            if (data >= img && data < img + len && !(data & 3) && im.w >= 16 && im.w <= 80 && im.h >= 16 &&
                im.h <= 80) {
                buf->loc = 0xFFFFFFFFu;
                buf->off = data - UI_BASE;
                buf->w = im.w;
                buf->h = im.h;
                buf->kind_size = im.kind_size;
                if (scale) {
                    *scale = fscale(*scale, 80, im.w > im.h ? im.w : im.h);
                }
                return buf;
            }
        }
    }
    return icon_of(APPS_ID);
}

// El nombre de la fila: el de la app de la tienda (12 caracteres) o el título del firmware.
static const u16 *row_title(const item_t *it, u16 *buf)
{
    fapp_store_hdr_t h;
    if (!it->store) {
        return fw_localized(title_of(it->id));
    }
    if (!store_hdr(it, &h)) {
        return fw_localized(title_of(APPS_ID));
    }
    for (u32 i = 0; i < FAPP_NAME_LEN; i++) {
        buf[i] = h.name[i];
    }
    buf[FAPP_NAME_LEN] = 0;
    return buf;
}

u32 on_count26(void) { return COUNT26; }
u32 on_count26b(void) { return COUNT26; }
u32 on_count37(void) { return COUNT37; }
u32 on_count37r(void) { return COUNT37; }

// Panal guarda su número de filas al abrir el menú (0x605FE48, byte +9 de su objeto) [L].
u32 on_menu_open(void)
{
    u32 r = orig_on_menu_open();
    u32 hc = menu_hc_find(GUI + 15012);
    if (hc) {
        *(volatile u8 *)(hc + 9) = COUNT37;
    }
    return r;
}

// scale (float) * 80, truncado, sin coma flotante: el ftou(fmul(scale, 80.0f)) del firmware.
static u32 mul80(u32 f)
{
    if ((int)f <= 0) {
        return 0;
    }
    int s = 150 - (int)((f >> 23) & 0xFF);
    u32 v = ((f & 0x7FFFFFu) | 0x800000u) * 80u;
    return s >= 32 ? 0 : s <= 0 ? v << -s : v >> s;
}

static int scroll_of(u32 a0)
{
    return (int)*(const volatile u32 *)(*(const volatile u32 *)a0 + 12);
}

// --- Lista (estilo 0): 0x605F5EC (+0) y 0x605F9DE (+24) ---
static void list_row(u32 a0, u32 row, int a2, int a3, const item_t *it, int big)
{
    u32 rtl = menu_rtl();
    int scroll = scroll_of(a0);
    int dy = big ? 12 : 20, size = big ? 104 : 88;
    u32 scale = big ? F1_3 : F1_1;
    pos_t p;
    int x0, y0, x1, y1;
    if (rtl == 0) {
        p.x = big ? 306 : 401;
        p.y = a3 + dy - scroll;
        p.size = size;
        menu_set_pos(row & 0xFFFF, &p);
        fw_image_t b;
        const fw_image_t *d = row_icon(it, &b, &scale);
        menu_icon(big ? 410 : 401, a3 + dy, d, 12, scale);
        x0 = 60, x1 = 278, y0 = a3 + (big ? 44 : 37), y1 = a3 + (big ? 102 : 98);
    } else {
        p.x = big ? 56 : 65;
        p.y = a3 + dy - scroll;
        p.size = size;
        menu_set_pos(row & 0xFFFF, &p);
        fw_image_t b;
        const fw_image_t *d = row_icon(it, &b, &scale);
        menu_icon(a2 + (big ? 56 : 65), a3 + dy, d, 0, scale);
        x0 = a2 + 188, x1 = 406, y0 = a3 + (big ? 44 : 37), y1 = a3 + (big ? 97 : 85);
    }
    u32 font = menu_font();
    u16 name[FAPP_NAME_LEN + 1];
    const u16 *t = row_title(it, name);
    menu_text(x0, y0, x1, y1, font, 0, t, 0xFFFFFF, TEXT_STYLE);
}

void on_list_draw(u32 a0, u32 row, int a2, int a3)
{
    item_t it;
    item26(row, &it);
    list_row(a0, row, a2, a3, &it, 0);
}

void on_list_draw2(u32 a0, u32 row, int a2, int a3)
{
    item_t it;
    item26(row, &it);
    list_row(a0, row, a2, a3, &it, 1);
}

// --- Burbujas (estilo 2): 0x605FC08 (cada burbuja) y 0x605FC56 (la del centro, con título) ---
void on_bub_draw(u32 a0, u32 row, int x, int y)
{
    (void)a0;
    pos_t p = { (short)x, (short)y, 80 };
    menu_set_pos(row & 0xFFFF, &p);
    item_t it;
    fw_image_t b;
    item26(row, &it);
    fw_draw_image_at(x, y, 18, row_icon(&it, &b, 0), FW_UI_BASE);
}

void on_bub_focus(u32 a0, u32 row)
{
    (void)a0;
    item_t it;
    item26(row, &it);
    pos_t p = { 170, 170, 80 };
    menu_set_pos(row & 0xFFFF, &p);
    fw_draw_image(229, 125, BUBBLE_RING, FW_UI_BASE);
    fw_image_t b;
    u32 scale = F1_6;
    const fw_image_t *d = row_icon(&it, &b, &scale);
    menu_icon(170, 170, d, 1, scale);
    u32 font = menu_font();
    u16 name[FAPP_NAME_LEN + 1];
    const u16 *t = row_title(&it, name);
    menu_text(125, 299, 341, 372, font, 1, t, 0xFFFFFF, TEXT_STYLE);
}

// --- Panal (estilo 1): 0x605FB04 ---
void on_hc_draw(u32 a0, u32 row, u32 scale, int x, int y, u32 anchor)
{
    (void)a0;
    item_t it;
    fw_image_t b;
    item37(row, &it);
    const fw_image_t *d = row_icon(&it, &b, &scale);
    menu_icon(x, y, d, anchor, scale);
}

// --- Cuadrícula (3) y Rodillo (4): 0x605FD28, 0x605FDB6 ---
void on_grid_draw(u32 a0, u32 row, u32 scale, int x, int y)
{
    (void)a0;
    u32 v = mul80(scale);
    pos_t p = { (short)(x - (int)(v >> 1)), (short)(y - (int)(v >> 1)), v };
    menu_set_pos(row & 0xFFFF, &p);
    item_t it;
    fw_image_t b;
    item37(row, &it);
    const fw_image_t *d = row_icon(&it, &b, &scale);
    menu_icon(x, y, d, 18, scale);
}

void on_roll_draw(u32 a0, u32 row, u32 scale, int x, int y, u32 anchor)
{
    u32 v = mul80(scale);
    pos_t p = { (short)x, (short)(y - scroll_of(a0) - (int)(v >> 1)), v };
    menu_set_pos(row & 0xFFFF, &p);
    item_t it;
    fw_image_t b;
    item37(row, &it);
    const fw_image_t *d = row_icon(&it, &b, &scale);
    menu_icon(x, y, d, anchor, scale);
}

// --- Pulsaciones: la animación desde la posición guardada al dibujar, y abrir la app ---
// Abrir la app de la fila. Una de la tienda: la ventana de app-host, pidiéndole esa app (si app-host
// está libre: con su ventana cerrada y sin una transferencia en curso, fw_bp_ram[0] es 0).
static void dispatch(const item_t *it)
{
    fapp_store_hdr_t h;
    if (it->store && store_hdr(it, &h) && fw_bp_ram[0] == 0) {
        fw_bp_ram[0] = HOST_TAG | ((it->addr - STORE_START) / 0x1000u) << 8 | MODE_LAUNCH;
    }
    menu_dispatch(it->store ? APPS_ID : it->id);
}

static void open_row(u32 row, const item_t *it)
{
    const pos_t *p = menu_get_pos(row & 0xFFFF);
    if (p) {
        menu_zoom(p->x, p->y, p->size & 0xFFFF);
    }
    dispatch(it);
}

static void click26(u32 row)
{
    item_t it;
    item26(row, &it);
    open_row(row, &it);
}

static void click37(u32 row)
{
    item_t it;
    item37(row, &it);
    open_row(row, &it);
}

void on_click(u32 a0, u32 row) { (void)a0; click26(row); }
void on_click_b(u32 a0, u32 row) { (void)a0; click26(row); }
void on_click_b2(u32 a0, u32 row) { (void)a0; click26(row); }
void on_click_g(u32 a0, u32 row) { (void)a0; click37(row); }
void on_click_r(u32 a0, u32 row) { (void)a0; click37(row); }

// Panal: 0x605FB36. Con el zoom del panal activo (GUI+1196), la animación sale de la celda de la fila.
void on_hc_click(u32 a0, u32 row)
{
    volatile u8 *gui = (volatile u8 *)GUI;
    if (gui[1196] == 0) {
        menu_hc_refuse(4, 0x3E99999Au);      // 0.3f
        fw_vibrate(200, 30);
    } else {
        u32 hc = menu_hc_find(*(const volatile u32 *)a0);
        if (hc) {
            const volatile u8 *s = (const volatile u8 *)hc;
            menu_hc_zoom(*(const volatile u16 *)(hc + 4), *(const volatile u16 *)(hc + 6), s[24],
                         HC_XY[row * 2], HC_XY[row * 2 + 1], hc + 16, hc + 20);
            fw_repaint();
        }
        *(volatile u32 *)(GUI + 1080) = 3;
        gui[38] = 8;
        gui[1084] = 1;
        // 466.0f * 2.5 y * 0.5 si GUI+956, si no 0 (0x43E90000 = 466.0f).
        u32 on = gui[956] != 0;
        *(volatile u16 *)(GUI + 342) = on ? 1165 : 0;
        *(volatile u16 *)(GUI + 344) = on ? 233 : 0;
    }
    item_t it;
    item37(row, &it);
    dispatch(&it);
}

// --- La lista desde el móvil: clave MENU_KEY op 10 (lectura con parámetros, como mods/cards) ---
//   vacía o 00                   leer
//   01 n {ref u32, app_id u32}*n guardar (big-endian): ref < 0x100 = app_id del firmware (app_id 0);
//                                si no, la cabecera de una app instalada en la tienda, y su app_id
//   02                           borrar: vuelve la lista de este fichero
// Respuesta: estado (0 bien, 1 petición desconocida o mal formada (n fuera de 1..37, corta), 2 lista no
// válida), formato (1), n, origen
// (1 la guardada, 0 la de este fichero) y las n entradas (big-endian).
// Guardar solo abre, borra, escribe y cierra la flash (AGENTS.md); leer la flash aquí es seguro
// (on_io_read, como mem-read). La lista se comprueba entera antes de borrar nada.
#if MENU_LIST == 1
static u32 be32(const u8 *p) { return (u32)p[0] << 24 | (u32)p[1] << 16 | (u32)p[2] << 8 | p[3]; }

static int store_app_at(u32 addr, u32 app_id)
{
    item_t it = { 1, app_id, addr };
    fapp_store_hdr_t h;
    return store_hdr(&it, &h);
}

void on_io_read(u32 key, u32 op, fw_resp_t *r)
{
    if (key != MENU_KEY) {
        orig_on_io_read(key, op, r);
        return;
    }
    const u8 *f = fw_rx_frame;
    u32 body = (u32)f[2] << 8 | f[3];
    u32 len = body >= 3 ? body - 3 : 0;
    const u8 *d = f + 9;
    u32 status = 0;
    menu_hdr_t h;
    menu_entry_t e[CHUNK];
    if (len == 0 || d[0] == 0) {
        // leer
    } else if (d[0] == 1 && len >= 2 && d[1] >= 1 && d[1] <= MAX_ROWS && len >= 2 + 8u * d[1]) {
        // Primero se comprueba todo (y se suma); solo después se borra y escribe.
        u32 n = d[1], s = MENU_MAGIC ^ n;
        for (u32 i = 0; i < n && !status; i++) {
            menu_entry_t x = { be32(d + 2 + 8 * i), be32(d + 6 + 8 * i) };
            if (!entry_ok(&x) || (store_ref(x.ref) && !store_app_at(x.ref, x.app_id))) {
                status = 2;
            }
            for (u32 k = 0; k < i && !status; k++) {
                if (be32(d + 2 + 8 * k) == x.ref) {
                    status = 2;          // repetida
                }
            }
            s = sum_step(s, &x);
        }
        if (!status) {
            h.magic = MENU_MAGIC;
            h.count = (u8)n;
            h.format = MENU_FORMAT;
            h.zero = 0;
            h.sum = s;
            fw_ext_flash_open();
            fw_ext_flash_erase(0, MENU_EXT);
            fw_ext_flash_write(&h, MENU_EXT, sizeof h);
            for (u32 i = 0; i < n; i += CHUNK) {
                u32 k = n - i < CHUNK ? n - i : CHUNK;
                for (u32 j = 0; j < k; j++) {
                    e[j].ref = be32(d + 2 + 8 * (i + j));
                    e[j].app_id = be32(d + 6 + 8 * (i + j));
                }
                fw_ext_flash_write(e, MENU_EXT + sizeof h + i * sizeof e[0], k * sizeof e[0]);
            }
            fw_ext_flash_close();
        }
    } else if (d[0] == 2) {
        fw_ext_flash_open();
        fw_ext_flash_erase(0, MENU_EXT);
        fw_ext_flash_close();
    } else {
        status = 1;
    }
    u32 n = saved_list(&h);
    fw_resp_u8(r, status);
    fw_resp_u8(r, MENU_FORMAT);
    fw_resp_u8(r, n ? n : sizeof LIST);
    fw_resp_u8(r, n ? 1 : 0);
    for (u32 i = 0; i < (n ? n : sizeof LIST); i++) {
        fw_resp_u32(r, n ? saved_entry(i, &e[0])->ref : LIST[i]);
        fw_resp_u32(r, n ? e[0].app_id : 0);
    }
}
#else
void on_io_read(u32 key, u32 op, fw_resp_t *r) { orig_on_io_read(key, op, r); }
#endif
