// Superpone una segunda hora a cualquier esfera.
#include "fogg.h"

extern void orig_on_dial_draw(fw_widget_t *w);

void on_dial_draw(fw_widget_t *w)
{
    orig_on_dial_draw(w);

    int t = fw_now.hour * 60 + fw_now.min + (TZ_OFFSET_MIN);
    t %= 24 * 60;
    if (t < 0) {
        t += 24 * 60;
    }
    // Fondo negro para que se lea sobre cualquier esfera: rótulo arriba, hora debajo.
    fw_fill_rect(TZ_X - 52, TZ_Y - 36, TZ_X + 52, TZ_Y + 32, 0x000000);
    fw_draw_text(TZ_X - 52, TZ_Y - 36, TZ_X + 52, TZ_Y, FW_TEXT_CENTER, 0,
                 (const u16 *)TZ_LABEL, 0xFFB000, 0);
    fw_draw_time(TZ_X, TZ_Y + 2, FW_HCENTER | FW_TOP, t / 60, t % 60, 0, fw_digits_18x28,
                 &fw_digits_18x28[12]);
}
