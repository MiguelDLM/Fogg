// Doom (FreeDM) en el hueco de Bolsa (ventana 0x152808, fila 19 del menú; Tensión queda para static-image). El motor no está aquí: vive en la flash
// externa (firmware/doom, imagen doom.img en DOOM_EXT, enviada por BLE con DOOM_KEY) y se ejecuta en
// sitio por la ventana sfc1 (CPU 0x4000000 + desplazamiento). Este mod:
//   - recibe la imagen (07F2) y la comprueba (cabecera doom_api_t + cola "DOOMEND2") antes de saltar a ella;
//   - al abrir pide al gestor de PSRAM del firmware el bloque del motor y lo devuelve al cerrar: nada se
//     cambia en el arranque (docs/07, riesgo de brickeo);
//   - abre el límite de PC del núcleo solo mientras dura cada llamada al motor (docs/05 §4);
//   - dibuja él mismo, desde la flash interna: la tarea de dibujo del firmware nunca ejecuta el motor;
//   - termina la partida si la pantalla deja de estar encendida: el firmware libera sus búferes 500 ms
//     después (estado 4 -> 5), y con un bloque vivo dejaría la PSRAM apagada para siempre (docs/01 §5).
// La ventana de Bolsa tiene un solo widget, en RAM (fw_stock_widget): el open lo rellena a pantalla
// completa con nuestro dibujo y nuestro clic. Bolsa no tiene RAM propia segura (GUI+212 y GUI+2768 los
// escribe también la recepción de cotizaciones por BLE, 0x605500C), así que el estado vive en la de
// Tensión (fw_bp_ram), que sus funciones originales solo usan con su propia ventana abierta y que
// static-image no usa: [0] = estado, [1] = bloque de PSRAM, [2] = temporizador.
#include "gen.h"
#include "../../doom/doom_api.h"

extern void orig_on_io_write(u32 key, const u8 *req, u8 *ack);
extern u32 orig_on_menu_open(void);

#define CPU_WINDOW 0x04000000u              // sfc1_flash_addr2cpu_addr [L]
#define GUI 0x0015BBF0u
#define DISPLAY_STATE (*(volatile u32 *)(0x001518B0u + 72))   // 2 = encendida [L] 0x60111DA
#define TICK_MS 28u                         // ~35 tics por segundo
#define MIN_GAP_MS 5u                       // pausa mínima tras cada paso para toques y botón atrás
#define CLOCK_192_ID 5u                     // petición 5 (PC_IDLE_CLOCK = 192 MHz, libre en OEM) [L]
#define API ((const doom_api_t *)(CPU_WINDOW + DOOM_EXT))

// Estados propios del mod, además de DOOM_STATE_RUNNING / STOPPED.
enum { ST_NO_MEMORY = 10, ST_LIMITS = 11, ST_SCREEN_OFF = 12 };

// Límites de PC del núcleo (docs/05 §4): [0] alto, [1] bajo del rango 0. Se comparan 27 bits [H].
#define LIMITS(core) ((volatile u32 *)(0x00FFE218u + (core) * 0x800u))
#define LIMIT_MASK 0x07FFFFFFu
#define OEM_LOW0 0x06000120u
#define OEM_HIGH0 0x0616E63Cu

#define WIDGET ((volatile u8 *)&fw_stock_widget)

static const u16 TXT_SEND[] = u"Envia Doom (07F2)";
static const u16 TXT_STOP[] = u"Doom se detuvo";
static const u16 TXT_DEAD[] = u"Toca abajo para seguir";
static const u16 TXT_MEM[] = u"Sin memoria para Doom";
static const u16 TXT_LIMITS[] = u"Doom: limites de CPU inesperados";
static const u16 TXT_AGAIN[] = u"Toca para jugar";

static void frame(void) { fw_repaint(); }

static const doom_host_t HOST = {
    (uint32_t (*)(void))fw_ticks_ms,
    (uint32_t (*)(uint32_t))fw_rgb565,
    frame,
    0,
};

// La imagen instalada, o 0 si no hay una completa y de esta versión.
static const doom_api_t *doom(void)
{
    const u32 base = CPU_WINDOW + DOOM_EXT;
    const doom_api_t *a = (const doom_api_t *)base;
    const u8 *t = (const u8 *)(base + DOOM_IMAGE_SIZE - 8);
    static const u8 TRAILER[8] = DOOM_TRAILER;
    for (u32 i = 0; i < 8; i++) {
        if (t[i] != TRAILER[i]) {
            return 0;
        }
    }
    if (a->magic != DOOM_API_MAGIC || a->version != DOOM_API_VERSION) {
        return 0;
    }
    const u32 fns[] = { (u32)a->init, (u32)a->tick, (u32)a->key, (u32)a->touch, (u32)a->error,
                        (u32)a->hud };
    for (u32 i = 0; i < sizeof fns / sizeof fns[0]; i++) {
        if (fns[i] < base || fns[i] >= base + DOOM_IMAGE_SIZE) {
            return 0;
        }
    }
    return a;
}

// --- BLE: la imagen, por bloques, a DOOM_EXT (mismo formato que 07F1 de static-image) ---
static u32 rd_u32_le(const u8 *p)
{
    return (u32)p[0] | ((u32)p[1] << 8) | ((u32)p[2] << 16) | ((u32)p[3] << 24);
}

void on_io_write(u32 key, const u8 *req, u8 *ack)
{
    if (key != DOOM_KEY) {
        orig_on_io_write(key, req, ack);
        return;
    }
    u32 total = rd_u32_le(req + 1);
    u32 offset = rd_u32_le(req + 5);
    const u8 *data = (const u8 *)rd_u32_le(req + 9);
    u32 len = rd_u32_le(req + 13);
    if (total != DOOM_IMAGE_SIZE || offset > total || len > total - offset || fw_bp_ram[0] != 0) {
        *ack = 18;                          // tamaño distinto, fuera de rango, o Doom abierto
        return;
    }
    fw_ext_flash_open();
    if (offset == 0) {
        // Primero se borra la cola: una transferencia a medias nunca parece completa.
        fw_ext_flash_erase(0, DOOM_EXT + DOOM_IMAGE_SIZE - 0x1000u);
    }
    for (u32 s = offset & ~0xFFFu; s < offset + len; s += 0x1000u) {
        if (s >= offset) {
            fw_ext_flash_erase(0, DOOM_EXT + s);
        }
    }
    if (len > 0) {
        fw_ext_flash_write(data, DOOM_EXT + offset, len);
    }
    fw_ext_flash_close();
    *ack = 0;
}

// --- Icono 80x80 en la flash externa, copiado una vez (evita el bug de sub_605f48e) ---
u32 on_menu_open(void)
{
    u8 head[8];
    fw_ext_flash_read(head, __fogg_icon_stock_icon_ext, 8);
    int same = 1;
    for (u32 i = 0; i < 8 && i < __fogg_icon_stock_icon_len; i++) {
        if (head[i] != __fogg_icon_stock_icon_data[i]) {
            same = 0;
            break;
        }
    }
    if (!same) {
        fw_ext_flash_open();
        for (u32 s = 0; s < __fogg_icon_stock_icon_len; s += 0x1000u) {
            fw_ext_flash_erase(0, __fogg_icon_stock_icon_ext + s);
        }
        fw_ext_flash_write(__fogg_icon_stock_icon_data, __fogg_icon_stock_icon_ext, __fogg_icon_stock_icon_len);
        fw_ext_flash_close();
    }
    return orig_on_menu_open();
}

// --- La ventana ---
static u32 core_id(void)
{
    u32 n;
    __asm__ volatile("%0 = cnum" : "=r"(n));
    return n;
}

// Una llamada al motor con el rango 0 de este núcleo abierto hasta la ventana, y cerrado después.
// Anidada (el motor repinta y el repintado pide el marcador) encuentra el rango ya abierto: llama sin
// tocarlo y lo cierra la exterior. Si los límites no son esos ni los del firmware, no toca nada.
static u32 xip(const void *f, u32 a, u32 b, u32 c)
{
    volatile u32 *l = LIMITS(core_id());
    u32 low = l[1], high = l[0];
    if ((high & LIMIT_MASK) == OEM_HIGH0 && (low & LIMIT_MASK) == CPU_WINDOW) {
        return ((u32 (*)(u32, u32, u32))f)(a, b, c);
    }
    if ((low & LIMIT_MASK) != OEM_LOW0 || (high & LIMIT_MASK) != OEM_HIGH0) {
        fw_bp_ram[0] = ST_LIMITS;
        return ST_LIMITS;
    }
    l[1] = CPU_WINDOW;
    __asm__ volatile("csync");
    u32 r = ((u32 (*)(u32, u32, u32))f)(a, b, c);
    l[1] = low;
    __asm__ volatile("csync");
    return r;
}

static void on_timer(void);

static void release(void)
{
    fw_timer_stop((u32 *)&fw_bp_ram[2]);
    fw_clock_remove(CLOCK_192_ID);
    u32 p = fw_bp_ram[1];
    fw_bp_ram[1] = 0;
    if (p) {
        fw_psram_free((void *)p);
    }
}

// El bloque de PSRAM, 192 MHz, init y el temporizador de un solo disparo. Deja el estado en fw_bp_ram[0].
static void start(const doom_api_t *a)
{
    u32 size = a->ram_end - a->ram_start;
    u32 p = (u32)fw_psram_alloc(size);
    if (p != a->ram_start) {
        if (p) {
            fw_psram_free((void *)p);
        }
        fw_bp_ram[0] = ST_NO_MEMORY;
        return;
    }
    fw_bp_ram[1] = p;
    fw_bp_ram[0] = DOOM_STATE_RUNNING;
    fw_clock_add(CLOCK_192_ID);
    u32 st = xip(a->init, (u32)&HOST, 0, 0);
    if (fw_bp_ram[0] == DOOM_STATE_RUNNING) {
        fw_bp_ram[0] = st;
    }
    if (fw_bp_ram[0] == DOOM_STATE_RUNNING) {
        fw_timer_start((u32 *)&fw_bp_ram[2], "doom", 0, TICK_MS, 0, on_timer);
    } else if (fw_bp_ram[0] != DOOM_STATE_STOPPED) {
        release();                          // STOPPED guarda el bloque: allí está el texto del error
    } else {
        fw_clock_remove(CLOCK_192_ID);
    }
}

static void on_timer(void)
{
    const doom_api_t *a = doom();
    if (!a || fw_bp_ram[0] != DOOM_STATE_RUNNING) {
        return;
    }
    if (DISPLAY_STATE != 2) {
        release();
        fw_bp_ram[0] = ST_SCREEN_OFF;
        return;
    }
    u32 st = xip(a->tick, 0, 0, 0);
    if (fw_bp_ram[0] == DOOM_STATE_RUNNING) {
        fw_bp_ram[0] = st;
    }
    if (fw_bp_ram[0] == DOOM_STATE_RUNNING) {
        u32 step = a->frame->step_ms;
        u32 delay = step + MIN_GAP_MS < TICK_MS ? TICK_MS - step : MIN_GAP_MS;
        fw_timer_restart((u32 *)&fw_bp_ram[2], delay);
    } else {
        fw_timer_stop((u32 *)&fw_bp_ram[2]);
        fw_clock_remove(CLOCK_192_ID);
        if (fw_bp_ram[0] != DOOM_STATE_STOPPED) {
            release();
        }
        fw_repaint();
    }
}

void on_draw_widget(fw_widget_t *w);
u32 on_click(u32 ev, fw_widget_t *w);

u32 on_open(void)
{
    // El widget a pantalla completa: rectángulo (0,0)-(465,465), sin scroll ni banderas, +20 dibujo,
    // +24 clic (todo toque corto llega como clic), +28 sin toque propio.
    for (u32 i = 0; i < 32; i++) {
        WIDGET[i] = 0;
    }
    ((volatile u16 *)WIDGET)[2] = 465;
    ((volatile u16 *)WIDGET)[3] = 465;
    ((volatile u32 *)WIDGET)[5] = (u32)on_draw_widget;
    ((volatile u32 *)WIDGET)[6] = (u32)on_click;
    fw_bp_ram[0] = 0;
    fw_bp_ram[1] = 0;
    const doom_api_t *a = doom();
    if (a) {
        start(a);
    }
    return 0;
}

void on_close(void)
{
    release();
    fw_bp_ram[0] = 0;
}

// +32: teclas. La perilla (26 / 27) no hace nada en el juego; el resto, lo de siempre (21 = atrás).
u32 on_event(u32 key, u32 ev)
{
    (void)ev;
    return key == 26 || key == 27;
}

// +44: mientras el juego corre, la pantalla no se apaga.
u32 on_awake(void)
{
    return fw_bp_ram[0] == DOOM_STATE_RUNNING;
}

// +40: ningún deslizamiento navega (se sale con el botón atrás).
u32 on_gesture(u32 dir, u32 *win, u32 *mode)
{
    (void)dir;
    (void)win;
    (void)mode;
    return 0;
}

// +36: pulsar, mover y soltar con coordenadas de pantalla.
void on_touch_raw(u32 win, u32 kind, int x, int y)
{
    (void)win;
    const doom_api_t *a = doom();
    if (a && fw_bp_ram[0] == DOOM_STATE_RUNNING) {
        xip(a->touch, kind, (u32)x, (u32)y);
    }
}

// Clic del widget (cubre la pantalla): un toque corto. Tras apagarse la pantalla o un error del motor,
// un toque vuelve a empezar.
u32 on_click(u32 ev, fw_widget_t *w)
{
    (void)w;
    const doom_api_t *a = doom();
    if (ev != FW_TOUCH_CLICK || !a) {
        return 0;
    }
    if (fw_bp_ram[0] == DOOM_STATE_RUNNING) {
        xip(a->touch, DOOM_TOUCH_TAP, (u32)fw_touch_last[0], (u32)fw_touch_last[1]);
    } else if (fw_bp_ram[0] == ST_SCREEN_OFF || fw_bp_ram[0] == DOOM_STATE_STOPPED) {
        release();
        start(a);
        fw_repaint();
    }
    return 1;
}

// El callback de píxeles: lo llama la tarea de dibujo del firmware. Solo lee la PSRAM del motor.
// arg: +0 píxeles, +4/+8 x/y de la franja, +12/+16 ancho/alto, +36 capa (+72: recorte) [L] 0x60227EA.
static int32_t pixels(u32 arg_)
{
    if (fw_bp_ram[0] != DOOM_STATE_RUNNING) {
        return 0;
    }
    const doom_frame_t *f = API->frame;
    const u8 *video = f->video;
    if (!video) {
        return 0;
    }
    const u32 *arg = (const u32 *)arg_;
    u16 *buf = (u16 *)arg[0];
    int sx = (int)arg[1], sy = (int)arg[2], sw = (int)arg[3], sh = (int)arg[4];
    const int *clip = (const int *)(arg[9] + 72);
    int pitch = (sw + 1) & ~1;
    int x0 = clip[0] > sx ? clip[0] : sx;
    int y0 = clip[1] > sy ? clip[1] : sy;
    int x1 = clip[0] + clip[2] < sx + sw ? clip[0] + clip[2] : sx + sw;
    int y1 = clip[1] + clip[3] < sy + sh ? clip[1] + clip[3] : sy + sh;
    if (x0 < DOOM_PIC_X) x0 = DOOM_PIC_X;
    if (y0 < DOOM_PIC_Y) y0 = DOOM_PIC_Y;
    if (x1 > DOOM_PIC_X + DOOM_PIC_W) x1 = DOOM_PIC_X + DOOM_PIC_W;
    if (y1 > DOOM_PIC_Y + DOOM_PIC_H) y1 = DOOM_PIC_Y + DOOM_PIC_H;
    const u16 *pal = f->pal, *xmap = f->xmap;
    const u8 *ymap = f->ymap;
    for (int y = y0; y < y1; y++) {
        const u8 *src = video + ymap[y - DOOM_PIC_Y] * 320u;
        u16 *d = buf + (y - sy) * pitch - sx;
        for (int x = x0; x < x1; x++) {
            d[x] = pal[src[xmap[x - DOOM_PIC_X]]];
        }
    }
    return 0;
}

// El dibujo de la imagen: un trabajo de GPU que llama a doom_api_t.draw por cada franja.
static void draw_picture(void)
{
    // Coordenadas de pantalla -> las del widget en curso, como hace el firmware (0x60180FE).
    const u32 wid = *(volatile u32 *)(GUI + 1056), win = *(volatile u32 *)(GUI + 1052);
    int dx = *(volatile short *)wid - (int)*(volatile u32 *)(wid + 8) - (int)*(volatile u32 *)(win + 8);
    int dy = *(volatile short *)(wid + 2) - (int)*(volatile u32 *)(wid + 12) - (int)*(volatile u32 *)(win + 12);
    int r[4] = { DOOM_PIC_X + dx, DOOM_PIC_Y + dy, DOOM_PIC_X + DOOM_PIC_W - 1 + dx, DOOM_PIC_Y + DOOM_PIC_H - 1 + dy };
    if (!fw_gpu_visible(r)) {
        return;
    }
    u32 job[46];
    for (u32 i = 0; i < 46; i++) {
        job[i] = 0;
    }
    job[40] = 1;                            // +160: tipo
    job[41] = (u32)pixels;                  // +164: callback (en la flash interna)
    job[42] = (u32)fw_gpu_alloc(4);         // +168: datos (el firmware los libera)
    ((u8 *)job)[69] = 1;
    ((u8 *)job)[70] = 1;
    job[24] = (u32)r[0];                    // +96..+108: recorte
    job[25] = (u32)r[1];
    job[26] = (u32)(r[2] + 1 - r[0]);
    job[27] = (u32)(r[3] + 1 - r[1]);
    fw_gpu_enqueue(fw_gpu_queue, job);
}

void on_draw_widget(fw_widget_t *w)
{
    (void)w;
    fw_fill_rect(0, 0, 465, 465, 0x000000);
    const doom_api_t *a = doom();
    if (!a) {
        fw_draw_text(40, 200, 426, 260, FW_TEXT_CENTER, 0, TXT_SEND, 0xFFFFFF, 0);
    } else if (fw_bp_ram[0] == DOOM_STATE_RUNNING) {
        draw_picture();
        // Diagnóstico arriba (12x24): izquierda = ms por paso, derecha = ms por ciclo.
        fw_draw_number(188, 36, FW_HCENTER | FW_VCENTER, (int)a->frame->step_ms, 0, 1, fw_digits_12x24, FW_UI_BASE);
        fw_draw_number(278, 36, FW_HCENTER | FW_VCENTER, (int)a->frame->cycle_ms, 0, 1, fw_digits_12x24, FW_UI_BASE);
        // Marcador con los dígitos del firmware: munición arriba, salud y armadura abajo.
        int32_t v[5];
        xip(a->hud, (u32)v, 0, 0);
        if (v[2] >= 0) {
            fw_draw_number(233, 70, FW_HCENTER | FW_VCENTER, v[2], 0, 1, fw_digits_18x28, FW_UI_BASE);
        }
        if (v[0] >= 0) {
            fw_draw_number(170, 396, FW_HCENTER | FW_VCENTER, v[0], 0, 1, fw_digits_18x28, FW_UI_BASE);
            fw_draw_number(296, 396, FW_HCENTER | FW_VCENTER, v[1], 0, 1, fw_digits_18x28, FW_UI_BASE);
        }
        if (v[4] == 1) {
            fw_draw_text(40, 420, 426, 460, FW_TEXT_CENTER, 0, TXT_DEAD, 0xFF4040, 0);
        }
    } else if (fw_bp_ram[0] == DOOM_STATE_STOPPED) {
        // El mensaje de I_Error, en ASCII -> UTF-16.
        u16 msg[64];
        const char *e = (const char *)xip(a->error, 0, 0, 0);
        u32 n = 0;
        while (e && e[n] && n < 63) {
            msg[n] = (u8)e[n];
            n++;
        }
        msg[n] = 0;
        fw_draw_text(40, 150, 426, 200, FW_TEXT_CENTER, 0, TXT_STOP, 0xFF4040, 0);
        fw_draw_text(40, 210, 426, 330, FW_TEXT_CENTER, 0, msg, 0xFFFFFF, 0);
        fw_draw_text(40, 340, 426, 380, FW_TEXT_CENTER, 0, TXT_AGAIN, 0xFFFFFF, 0);
    } else {
        const u16 *t = fw_bp_ram[0] == ST_NO_MEMORY ? TXT_MEM : fw_bp_ram[0] == ST_LIMITS ? TXT_LIMITS : TXT_AGAIN;
        fw_draw_text(40, 200, 426, 260, FW_TEXT_CENTER, 0, t, 0xFFFFFF, 0);
    }
}
