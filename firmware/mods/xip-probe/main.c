// ¿Ejecuta el chip instrucciones desde la flash externa (ventana sfc1, CPU 0x4000000)? Nada corre
// solo: cada paso lo pide una lectura de la clave XIP_KEY (docs/05 §4, `jlufw ble xip`).
//   0 info     solo lee: núcleo, límites de PC, sfc1 y los primeros bytes del sector.
//   1 install  escribe PROBE_CODE en el sector XIP_EXT, solo si está en blanco o ya es la sonda.
//   2 run      (con 0xA5) ejecuta la función en la flash interna y luego en la externa, abriendo el
//              límite de PC de este núcleo solo mientras dura, con las interrupciones cortadas.
// Respuesta: estado u8, paso u8 y los datos de cada paso (u32 big-endian).
#include "gen.h"
#include "probe_code.h"

extern void orig_on_io_read(u32 key, u32 op, fw_resp_t *r);

#define CPU_WINDOW 0x04000000u
#define CODE_LEN ((u32)sizeof PROBE_CODE)
#define CONFIRM 0xA5
#define SEED 0x12345678u
#define ROUNDS 2000u

#define REG(a) (*(volatile u32 *)(a))
#define SFC1_CON REG(0x00FE0100)
#define SFC1_READY (*(volatile u8 *)(0x0015BBF0 + 7181))
// Límites de PC, un juego por núcleo (+0x800): [alto0, bajo0, alto1, bajo1, alto2, bajo2] [L] 0x1725B2.
#define LIMITS(core) ((volatile u32 *)(0x00FFE218u + (core) * 0x800u))
// El comparador usa 27 bits: en el reloj los 5 altos se leen a 1 en casi todos estos registros
// (0xFE16E63C por 0x0616E63C; el rango de la RAM, 0xF81710E0) [H].
#define LIMIT_MASK 0x07FFFFFFu
#define OEM_LOW0 0x06000120u
#define OEM_HIGH0 0x0616E63Cu

enum { ST_OK = 0, ST_BAD_STEP = 1, ST_NOT_BLANK = 2, ST_NO_SFC1 = 3, ST_MISMATCH = 4, ST_LIMITS = 5,
       ST_LOCKED = 6, ST_NO_CONFIRM = 7 };

typedef u32 (*probe_t)(u32 x, u32 n, u32 (*cb)(u32));

static u32 core_id(void)
{
    u32 n;
    __asm__ volatile("%0 = cnum" : "=r"(n));
    return n;
}

__attribute__((noinline)) static u32 probe_cb(u32 x)
{
    return x ^ 0x5A5A5A5Au;
}

// El sector: 0 en blanco, 1 contiene la sonda, 2 otra cosa. Leído con el driver, no por la ventana.
static u32 sector(void)
{
    u8 b[64];
    int blank = 1, ours = 1;
    for (u32 o = 0; o < 0x1000u; o += sizeof b) {
        fw_ext_flash_read(b, XIP_EXT + o, sizeof b);
        for (u32 i = 0; i < sizeof b; i++) {
            u32 p = o + i;
            if (b[i] != 0xFF) {
                blank = 0;
            }
            if (b[i] != (p < CODE_LEN ? PROBE_CODE[p] : 0xFF)) {
                ours = 0;
            }
        }
    }
    return ours ? 1 : blank ? 0 : 2;
}

static int window_matches(void)
{
    const volatile u8 *w = (const volatile u8 *)(CPU_WINDOW + XIP_EXT);
    for (u32 i = 0; i < CODE_LEN; i++) {
        if (w[i] != PROBE_CODE[i]) {
            return 0;
        }
    }
    return 1;
}

static void answer(fw_resp_t *r, u32 status, u32 step)
{
    fw_resp_u8(r, status);
    fw_resp_u8(r, step);
}

static void info(fw_resp_t *r)
{
    u32 core = core_id();
    volatile u32 *l = LIMITS(core);
    u8 b[8];
    fw_ext_flash_open();
    u32 state = sector();
    answer(r, ST_OK, 0);
    fw_resp_u32(r, core);
    for (u32 i = 0; i < 6; i++) {
        fw_resp_u32(r, l[i]);
    }
    fw_resp_u32(r, SFC1_READY ? SFC1_CON : 0);
    fw_resp_u8(r, state);
    fw_ext_flash_read(b, XIP_EXT, sizeof b);
    fw_resp_bytes(r, b, sizeof b);
    for (u32 i = 0; i < sizeof b; i++) {
        b[i] = SFC1_READY ? ((const volatile u8 *)(CPU_WINDOW + XIP_EXT))[i] : 0;
    }
    fw_resp_bytes(r, b, sizeof b);
    fw_ext_flash_close();
}

static void install(fw_resp_t *r)
{
    fw_ext_flash_open();
    u32 state = sector();
    if (state == 0) {
        fw_ext_flash_erase(0, XIP_EXT);
        fw_ext_flash_write(PROBE_CODE, XIP_EXT, CODE_LEN);
        state = sector();
    }
    u32 st = state != 1 ? ST_NOT_BLANK : !SFC1_READY ? ST_NO_SFC1 : window_matches() ? ST_OK : ST_MISMATCH;
    fw_ext_flash_close();
    answer(r, st, 1);
    fw_resp_u32(r, CODE_LEN);
}

static void run(fw_resp_t *r)
{
    // Están en RAM, fuera del alcance de una llamada directa desde la flash.
    void (*volatile irq_off)(void) = fw_irq_disable;
    void (*volatile irq_on)(void) = fw_irq_enable;
    u32 st = ST_OK, core = 0, inside = 0, outside = 0, low = 0, high = 0;
    fw_ext_flash_open();
    if (!SFC1_READY) {
        st = ST_NO_SFC1;
    } else if (!window_matches()) {
        st = ST_MISMATCH;
    } else {
        // El control: los mismos bytes en la flash interna.
        inside = ((probe_t)(u32)PROBE_CODE)(SEED, ROUNDS, probe_cb);
        irq_off();
        core = core_id();
        volatile u32 *l = LIMITS(core);
        high = l[0];
        low = l[1];
        if ((low & LIMIT_MASK) != OEM_LOW0 || (high & LIMIT_MASK) != OEM_HIGH0) {
            st = ST_LIMITS;
        } else {
            l[1] = CPU_WINDOW;
            __asm__ volatile("csync");
            if ((l[1] & LIMIT_MASK) != CPU_WINDOW) {
                st = ST_LOCKED;
            } else {
                outside = ((probe_t)(CPU_WINDOW + XIP_EXT))(SEED, ROUNDS, probe_cb);
            }
            l[1] = low;
            __asm__ volatile("csync");
        }
        irq_on();
    }
    fw_ext_flash_close();
    answer(r, st, 2);
    fw_resp_u32(r, core);
    fw_resp_u32(r, inside);
    fw_resp_u32(r, outside);
    fw_resp_u32(r, low);
    fw_resp_u32(r, high);
}

void on_io_read(u32 key, u32 op, fw_resp_t *r)
{
    if (key != XIP_KEY) {
        orig_on_io_read(key, op, r);
        return;
    }
    const u8 *d = fw_rx_frame + 9;
    // Bytes de datos de esta petición: sin esto, d[1] sería el resto de la anterior.
    u32 n = ((u32)fw_rx_frame[2] << 8 | fw_rx_frame[3]) - 3u;
    switch (n >= 1 ? d[0] : 0xFF) {
    case 0:
        info(r);
        break;
    case 1:
        install(r);
        break;
    case 2:
        if (n == 2 && d[1] == CONFIRM) {
            run(r);
        } else {
            answer(r, ST_NO_CONFIRM, 2);
        }
        break;
    default:
        answer(r, ST_BAD_STEP, d[0]);
        break;
    }
}
