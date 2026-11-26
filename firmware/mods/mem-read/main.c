// Lee flash externa, flash interna o RAM por Bluetooth: la copia que el reloj no ofrece.
//
// Petición, clave MEM_KEY op 10: región u8 (0 flash externa, 1 flash interna tal como está
// guardada, 2 memoria), dirección u32, longitud u16 (big-endian). Respuesta: estado u8
// (0 bien, 1 región desconocida, 2 fuera de rango), región, dirección, longitud y los bytes.
// Las demás claves siguen a la función original (la de 0706, el volcado de errores).
#include "gen.h"

extern void orig_on_io_read(u32 key, u32 op, fw_resp_t *r);

#define MAX 1000
#define CHUNK 128

static int in(u32 a, u32 n, u32 lo, u32 hi)
{
    return a >= lo && a <= hi && n <= hi - a;
}

void on_io_read(u32 key, u32 op, fw_resp_t *r)
{
    if (key != MEM_KEY) {
        orig_on_io_read(key, op, r);
        return;
    }
    const u8 *d = fw_rx_frame + 9;
    u32 region = d[0];
    u32 addr = (u32)d[1] << 24 | (u32)d[2] << 16 | (u32)d[3] << 8 | d[4];
    u32 n = (u32)d[5] << 8 | d[6];
    u32 status = 0;
    if (n > MAX) {
        status = 2;
    } else if (region == 0) {
        status = in(addr, n, 0, 0x1000000) ? 0 : 2;
    } else if (region == 1) {
        status = in(addr, n, 0, 0x200000) ? 0 : 2;
    } else if (region == 2) {
        // Solo lo conocido: la RAM de datos y la flash interna vista por la CPU.
        status = in(addr, n, 0x100000, 0x200000) || in(addr, n, 0x6000000, 0x6200000) ? 0 : 2;
    } else {
        status = 1;
    }
    fw_resp_u8(r, status);
    fw_resp_u8(r, region);
    fw_resp_u32(r, addr);
    fw_resp_u8(r, n >> 8);
    fw_resp_u8(r, n & 0xFF);
    if (status != 0) {
        return;
    }
    if (region == 2) {
        fw_resp_bytes(r, (const void *)addr, n);
        return;
    }
    u8 buf[CHUNK];
    for (u32 o = 0; o < n; o += CHUNK) {
        u32 k = n - o < CHUNK ? n - o : CHUNK;
        if (region == 0) {
            fw_ext_flash_read(buf, addr + o, k);
        } else {
            fw_nor_read(buf, addr + o, k);
        }
        fw_resp_bytes(r, buf, k);
    }
}
