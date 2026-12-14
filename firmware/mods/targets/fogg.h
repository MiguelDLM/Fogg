// API del firmware Kronos Thunder para mods. Las direcciones las pone el enlazador
// (targets/<target>.txt). Pantalla redonda de 466×466; (0,0) arriba a la izquierda.
#pragma once

typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;

// Descriptor de imagen, 16 bytes. loc: 0xFFFFFFFF = pack UI (flash externa),
// 0xFFFFFFFE = datos en el propio firmware.
typedef struct {
    u32 loc, off;
    u16 w, h;
    u32 kind_size;
} fw_image_t;
_Static_assert(sizeof(fw_image_t) == 16, "fw_image_t");

typedef struct {
    u16 year;
    u8 month, day, hour, min, sec;
} fw_time_t;

typedef struct fw_widget fw_widget_t; // opaco: se compara por dirección

extern const volatile fw_time_t fw_now; // hora local del reloj

// Base del pack UI en la flash externa; último parámetro de las funciones de imagen.
#define FW_UI_BASE 0x594000

// Anclaje de imágenes, números y hora: horizontal | vertical.
enum { FW_LEFT = 1, FW_HCENTER = 2, FW_RIGHT = 4, FW_TOP = 8, FW_VCENTER = 16, FW_BOTTOM = 32 };
// Alineación de texto dentro de su caja.
enum { FW_TEXT_LEFT = 1, FW_TEXT_CENTER = 3, FW_TEXT_RIGHT = 5 };

extern void fw_draw_image(int x, int y, const fw_image_t *img, u32 base);
extern void fw_draw_image_at(int x, int y, int anchor, const fw_image_t *img, u32 base);
// Una manecilla girada (dial_bin_draw, casos 1-3): imagen con su punto de giro en (px, py), dibujada
// con ese punto en (x, y) y girada angle_bits grados (bits de un float), en sentido horario [L].
extern void fw_draw_hand(int x, int y, const fw_image_t *img, u32 base, u32 angle_bits, u32 px, u32 py);
// value es de 64 bits partido en (lo, hi); para un entero pequeño, hi = 0.
extern void fw_draw_number(int x, int y, int anchor, int lo, int hi, int digits,
                           const fw_image_t *digit0, u32 base);
extern void fw_draw_time(int x, int y, int anchor, int hour, int min, int ampm12,
                         const fw_image_t *digit0, const fw_image_t *colon);
// Texto UTF-16 en la caja (x0,y0)-(x1,y1). rtl = 0, font = 0 (fuente del sistema).
extern void fw_draw_text(int x0, int y0, int x1, int y1, int align, int rtl, const u16 *utf16,
                         u32 rgb, const void *font);
extern void fw_fill_rect(int x0, int y0, int x1, int y1, u32 rgb); // extremos incluidos

// Juegos de dígitos 0-9 seguidos de signos. En el de 18×28, [10] es '.', y [12] es ':'.
// Los de 12×24 y 15×32 son de la esfera de fábrica: comprueba sus signos antes de usarlos.
extern const fw_image_t fw_digits_12x24[13], fw_digits_15x32[13], fw_digits_18x28[13],
    fw_digits_44x66[13];

// --- Bluetooth (protocolo SMA). La respuesta es un escritor de bits del firmware.
typedef struct fw_resp fw_resp_t;
extern void fw_resp_u8(fw_resp_t *r, u32 v);
extern void fw_resp_u32(fw_resp_t *r, u32 v); // big-endian
extern void fw_resp_bytes(fw_resp_t *r, const void *p, u32 n);
// Trama recibida: 0xAB, flags, longitud (2), CRC (2), clave (2), op; datos desde +9.
extern const u8 *const volatile fw_rx_frame;
extern void fw_ext_flash_read(void *dst, u32 addr, u32 n);
extern void fw_ext_flash_open(void);
extern void fw_ext_flash_close(void);
extern u32  fw_ext_flash_erase(u32 mode, u32 addr); // mode 0 = sector 4 KB, 1 = bloque 64 KB
extern u32  fw_ext_flash_write(const void *src, u32 addr, u32 n);
extern void fw_nor_read(void *dst, u32 addr, u32 n);

// --- Interfaz de ventanas, temporizadores, entrada y sensores (docs/05, docs/09) ---
// Pide repintar la ventana actual.
extern void fw_repaint(void);
// Gestor de ventanas (modo: 0 sustituir, 1 apilar, 2 volver atrás, 3 vaciar pila).
extern void fw_window_switch(u32 win_va, u32 mode, u32 arg);
// Vuelve a la ventana anterior en la pila (equivale a tecla 21).
extern void fw_window_back(void);
// Temporizador software: guarda el handle en *slot, nombre ASCII, ms, repeat (0/1), callback.
// Convención real [L/E] (0x6037F78 -> 0x601C3D0): ms va en r3 y r2 no se usa; repeat y callback van en
// la pila. Por eso el tercer parámetro es un hueco (pasa 0). Tabla de 30 temporizadores en 0x161890
// (16 B: callback, ms, id del sistema u16, repeat u8, nombre). Sin callback no se crea.
extern void fw_timer_start(u32 *slot, const char *name, u32 unused_r2, u32 ms, u32 repeat, void (*cb)(void));
// Rearma un temporizador ya creado con un nuevo retardo en ms (systemTimerReStart, 0x6004F26) [L].
extern void fw_timer_restart(u32 *slot, u32 ms);
extern void fw_timer_stop(u32 *slot);
// Peticiones de frecuencia de CPU (tabla 0x60FD884; id 5 = 192 MHz, libre en el firmware) [L].
extern void fw_clock_add(u32 id);
extern void fw_clock_remove(u32 id);
// Motor de vibración (ms, intensidad 1..100).
extern void fw_vibrate(u32 ms, u32 strength);
// Reproduce un tono del firmware por su ruta ("mnt/sdfile/res/tone/bt.*"); cb puede ser 0. Devuelve
// distinto de 0 si no pudo empezar [L]: el apagado lo trata así (0x6043B3C). Desde la tarea de la UI.
extern u32 fw_tone_play(const char *path, void *cb, u32 prio);
// Magnetómetro: lo que hace la brújula al abrirse y cerrarse. No hacen nada si el estado (GUI+60) no encaja.
extern void fw_tone_stop(const char *path);
// Volumen (0..16) de un estado de audio: 1 = llamada y música (GUI+9600), 3 = tonos (GUI+9602) [L].
extern void fw_audio_volume(u32 state, u32 vol);
// Generador de tonos senoidales [L]: sin_param = { freq_hz, points_16khz, win=0, amp_0_100 }.
extern u32  fw_sine_create(const void *params, u32 count, u32 flag);
extern void fw_sine_open(u32 dec);
extern void fw_sine_close(u32 dec);
extern void fw_mag_start(void);
extern void fw_mag_stop(void);
// Porcentaje de batería (0..100).
extern u32 fw_battery_percent(void);
// RAM exclusiva de la app de Tensión (0x15c640, 12 B = 3 u32; [2] es el slot de temporizador).
// Segura para cualquier app que sustituya a Tensión (ventana 0x152598).
extern volatile u32 fw_bp_ram[3];

// Selector de esferas y esfera de inicio (mod dial-slots) [L].
extern void fw_list_create(u32 widget, u32 count, u32 a, u32 b, u32 c, u32 adapter); // sub_6013234
extern void fw_list_select(u32 widget, u32 index);                                 // sub_6016240
extern void fw_picker_leave(u32 a, u32 b, u32 c);        // sub_60164a2(150, 100, 0) al elegir
extern void fw_window_post(u32 win, u32 arg);             // sub_601622c(SYS+2108, 0)
extern void fw_dial_load_header(void);                    // carga la cabecera de 0x4A4000
extern void fw_dial_select_period(void);                  // periodo de la animación de la esfera
extern void fw_dial_anim_stop(void);                      // sub_6004b5a
extern void fw_dial_anim_reset(void);                     // sub_6004c32
extern void fw_dial_timer(void);                          // sub_6004f68
extern void fw_window_refresh(u32 win);                   // sub_60150a4(SYS+2108)
// Identificadores de widget de la ventana de Tensión (para comparar en draw/touch).
#define FW_BP_WIDGET_BG  ((fw_widget_t *)0x153a3c)
#define FW_BP_WIDGET_BTN ((fw_widget_t *)0x153a5c)
// Eventos de toque (parámetro `ev` en callback touch(ev, widget)): 2 = toque/clic.
enum { FW_TOUCH_CLICK = 2 };
// Eventos de tecla en callback event(key, ev): key 21 = botón atrás, 22 = botón inicio; ev 1 = clic.
enum { FW_KEY_BACK = 21, FW_KEY_HOME = 22, FW_KEY_CLICK = 1 };

// --- GPU: trabajos con callback de píxeles (docs/08) ---
// Trabajo de 184 B (se copia al encolar): +160 tipo (1 = callback si +164 != 0), +164 función
// int cb(u32 arg) que pinta en la franja descrita por arg, +168 datos (de fw_gpu_alloc; el firmware
// los libera con la cola), +69/+70 = 1, +96..+108 recorte x, y, ancho, alto en pantalla.
extern u8 fw_gpu_queue[];
extern void fw_gpu_enqueue(void *queue, const void *job);
// Recorta rect[4] = {x0, y0, x1, y1} (inclusivos) contra lo que se repinta; 0 = nada visible.
extern u32 fw_gpu_visible(int *rect);
extern void *fw_gpu_alloc(u32 n);
// RGB888 -> píxel del panel (RGB565, bytes intercambiados cuando GUI+976 = 1, el valor de fábrica).
extern u32 fw_rgb565(u32 rgb);
// Milisegundos desde el arranque. Está en RAM (0x171138): desde un mod, solo por puntero.
extern u32 fw_ticks_ms(void);
// Nombre de la tarea que llama ("app_core" es la de la UI) [L]. Está en RAM: solo por puntero.
extern const char *fw_os_current_task(void);
// Último punto tocado: [0] = x, [1] = y.
extern const volatile short fw_touch_last[2];
// Tipos del manejador táctil crudo de la ventana (slot bp_touch_raw): (ventana, tipo, x, y).
enum { FW_TOUCH_DOWN = 1, FW_TOUCH_MOVE = 2, FW_TOUCH_UP = 3 };

// Sección crítica: cuenta anidada, sin interrupciones en el núcleo actual. En RAM: solo por puntero.
extern void fw_irq_disable(void);
extern void fw_irq_enable(void);

// PSRAM del firmware (los búferes de pantalla viven aquí). Devolver todo antes de que se apague la
// pantalla: con un bloque vivo, el firmware deja la PSRAM apagada al apagarla (docs/01 §5).
extern void *fw_psram_alloc(u32 n);
extern void fw_psram_free(void *p);

// El widget (32 B, en RAM) de la ventana de Bolsa (0x152808): lo rellena quien sustituya su open.
extern fw_widget_t fw_stock_widget;

// El widget (32 B, en RAM .data 0x150968) de Salud femenina (0x152704): lo rellena quien sustituya su open.
extern fw_widget_t fw_cycle_widget;
