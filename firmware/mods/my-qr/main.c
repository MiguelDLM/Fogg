// Sustituye Ajustes -> «App QR code» por un QR propio, sin teléfono.
#include "gen.h"

// Los dos widgets de la ventana comparten función de dibujo; solo pinta el de pantalla completa.
#define QR_WIDGET ((fw_widget_t *)0x15393c)

#define AREA 300 // lado máximo del QR con su margen blanco; cabe en la pantalla redonda
#define QUIET 4  // módulos de margen que exige la norma
#define CELL (AREA / (QR_DATA_SIZE + 2 * QUIET))
#define SIDE (CELL * (QR_DATA_SIZE + 2 * QUIET))
#define X0 (233 - SIDE / 2)
#define Y0 (218 - SIDE / 2)

_Static_assert(CELL >= 3, "el texto es demasiado largo para que el QR se lea en esta pantalla");

static int dark(int x, int y)
{
    int i = y * QR_DATA_SIZE + x;
    return QR_DATA_bits[i >> 3] >> (i & 7) & 1;
}

void on_qr_draw(fw_widget_t *w)
{
    if (w != QR_WIDGET) {
        return;
    }
    fw_fill_rect(X0, Y0, X0 + SIDE - 1, Y0 + SIDE - 1, 0xFFFFFF);
    for (int y = 0; y < QR_DATA_SIZE; y++) {
        for (int x = 0; x < QR_DATA_SIZE;) {
            if (!dark(x, y)) {
                x++;
                continue;
            }
            int x1 = x; // agrupa módulos oscuros contiguos en un solo rectángulo
            while (x1 < QR_DATA_SIZE && dark(x1, y)) {
                x1++;
            }
            int px = X0 + (x + QUIET) * CELL, py = Y0 + (y + QUIET) * CELL;
            fw_fill_rect(px, py, X0 + (x1 + QUIET) * CELL - 1, py + CELL - 1, 0x000000);
            x = x1;
        }
    }
    fw_draw_text(83, 384, 383, 424, FW_TEXT_CENTER, 0, (const u16 *)QR_TITLE, 0xFFFFFF, 0);
}
