// Tarjetas a la derecha de la esfera: el móvil lee y cambia cuáles se muestran y en qué orden
// (docs/08, "Cards to the right of the watch face").
//
// El firmware guarda la lista en la configuración persistente, CFG+5792 (0x1596F8) [L/E]:
//   +0 cuántas se muestran, +1 cuántas hay (9), +2 válida (1), +3.. los 9 id en orden (las mostradas
//   primero). Ninguna clave BLE del fabricante la toca. Con GUI+876 = 1 el firmware guarda la
//   configuración en flash al siguiente cuarto de hora (0x601CCEA); su editor no espera y llama a
//   fw_cfg_save (0x607A7EE). Aquí igual: un reinicio antes no la pierde.
//
// Petición, clave CARDS_KEY op 10 (lectura con parámetros, como mem-read):
//   vacía o 00                   leer
//   01 n id0 .. id8              mostrar las n primeras de este orden; los 9 id de la tabla del
//                                firmware, cada uno una vez
// Respuesta: estado u8 (0 bien, 1 petición desconocida, 2 lista no válida), formato (1), n, total y
// los id de la lista que queda guardada.
//
// fw_cfg_save solo abre, borra, escribe y cierra la flash, sin leerla (en un manejador BLE leer la
// flash externa colgó el reloj, AGENTS.md); el manejador BLE del fabricante también la llama.
#include "gen.h"

extern void orig_on_io_read(u32 key, u32 op, fw_resp_t *r);
extern void fw_cfg_save(void);

#define CARDS ((volatile u8 *)0x001596F8u)   // CFG+5792
#define CFG_DIRTY ((volatile u8 *)(0x0015BBF0u + 876))
#define CARD_IDS ((const u32 *)0x060F4200u) // tabla del firmware: 9 id de tarjeta (0x607A374) [L]
#define N 9
#define FORMAT 1

static int valid(const u8 *ids, u32 shown)
{
    if (shown > N) {
        return 0;
    }
    u32 seen = 0;
    for (u32 i = 0; i < N; i++) {
        u32 k = 0;
        while (k < N && CARD_IDS[k] != ids[i]) {
            k++;
        }
        if (k == N || (seen & (1u << k))) {
            return 0;                       // un id que no es de la tabla, o repetido
        }
        seen |= 1u << k;
    }
    return 1;
}

void on_io_read(u32 key, u32 op, fw_resp_t *r)
{
    if (key != CARDS_KEY) {
        orig_on_io_read(key, op, r);
        return;
    }
    const u8 *f = fw_rx_frame;
    u32 body = (u32)f[2] << 8 | f[3];      // clave, op y datos
    u32 len = body >= 3 ? body - 3 : 0;
    const u8 *d = f + 9;
    u32 status = 0;
    if (len == 0 || d[0] == 0) {
        // leer
    } else if (d[0] == 1 && len >= 2 + N) {
        if (valid(d + 2, d[1])) {
            for (u32 i = 0; i < N; i++) {
                CARDS[3 + i] = d[2 + i];
            }
            CARDS[1] = N;
            CARDS[0] = d[1];
            CARDS[2] = 1;
            fw_cfg_save();
            *CFG_DIRTY = 0;                 // como 0x601CCEA tras guardar
        } else {
            status = 2;
        }
    } else {
        status = 1;
    }
    fw_resp_u8(r, status);
    fw_resp_u8(r, FORMAT);
    fw_resp_u8(r, CARDS[0]);
    fw_resp_u8(r, CARDS[1]);
    for (u32 i = 0; i < N; i++) {
        fw_resp_u8(r, CARDS[3 + i]);
    }
}
