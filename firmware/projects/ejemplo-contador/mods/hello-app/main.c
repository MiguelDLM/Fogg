// Plantilla de app propia sustituyendo a Tensión (ventana 0x152598, app_id = 7).
// Aparece con su propio icono 80x80 en los 5 estilos de menú y su título en Lista/Rueda.
#include "gen.h"

static const u16 TITLE_TXT[] = u"Contador";
static const u16 BTN_TXT[] = u"+ 1";

u32 on_open(void)
{
    fw_bp_ram[0] = 0; // contador
    return 0;         // timeout de pantalla por defecto (CFG+94)
}

void on_close(void)
{
    fw_timer_stop((u32 *)&fw_bp_ram[2]);
}

void on_draw(fw_widget_t *w)
{
    if (w == FW_BP_WIDGET_BG) {
        fw_fill_rect(0, 0, 465, 465, 0x0B192C);
        fw_draw_text(60, 64, 406, 114, FW_TEXT_CENTER, 0, TITLE_TXT, 0xFFFFFF, 0);
        fw_draw_number(233, 210, FW_HCENTER | FW_VCENTER, (int)fw_bp_ram[0], 0, 1,
                       fw_digits_44x66, FW_UI_BASE);
        fw_draw_number(233, 305, FW_HCENTER | FW_VCENTER, (int)fw_battery_percent(), 0, 1,
                       fw_digits_18x28, FW_UI_BASE);
    } else if (w == FW_BP_WIDGET_BTN) {
        // Widget de botón: (0, 384)-(465, 465) en pantalla; dibujo en coordenadas locales.
        fw_fill_rect(0, 0, 465, 81, 0x0F766E);
        fw_draw_text(0, 18, 465, 68, FW_TEXT_CENTER, 0, BTN_TXT, 0xFFFFFF, 0);
    }
}

u32 on_touch(u32 ev, fw_widget_t *w)
{
    if (ev == FW_TOUCH_CLICK && w == FW_BP_WIDGET_BTN) {
        fw_bp_ram[0] += 1;
        fw_vibrate(40, 30);
        fw_repaint();
        return 1;
    }
    return 0;
}
