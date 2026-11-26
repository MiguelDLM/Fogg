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
extern void fw_timer_start(u32 *slot, const char *name, u32 ms, u32 repeat, void (*cb)(void));
extern void fw_timer_stop(u32 *slot);
// Motor de vibración (ms, intensidad 1..100).
extern void fw_vibrate(u32 ms, u32 strength);
// Porcentaje de batería (0..100).
extern u32 fw_battery_percent(void);
// RAM exclusiva de la app de Tensión (0x15c640, 12 B = 3 u32; [2] es el slot de temporizador).
// Segura para cualquier app que sustituya a Tensión (ventana 0x152598).
extern volatile u32 fw_bp_ram[3];
// Identificadores de widget de la ventana de Tensión (para comparar en draw/touch).
#define FW_BP_WIDGET_BG  ((fw_widget_t *)0x153a3c)
#define FW_BP_WIDGET_BTN ((fw_widget_t *)0x153a5c)
// Eventos de toque (parámetro `ev` en callback touch(ev, widget)): 2 = toque/clic.
enum { FW_TOUCH_CLICK = 2 };
// Eventos de tecla en callback event(key, ev): key 21 = botón atrás, 22 = botón inicio; ev 1 = clic.
enum { FW_KEY_BACK = 21, FW_KEY_HOME = 22, FW_KEY_CLICK = 1 };
