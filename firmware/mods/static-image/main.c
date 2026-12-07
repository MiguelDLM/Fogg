// Visor de imagen estática en flash externa (0xF00000..0xF80000, hasta 512 KB):
// - Clave BLE 07F1: recibe cualquier imagen "IMG1" (RGB565-RLE / RGBA5658-RLE) por bloques.
// - Clave BLE 07FE (op 10): anuncia capacidades custom ("FOGG", ver 2, caps_mask, max_w/h/bytes,
//   versión Fogg mayor/menor/parche y variante)
//   para que la app Android Fogg y jlufw muestren la opción solo en firmwares compatibles.
// - Icono 80x80 en 0xF80000 (flash externa): evita el bug de sub_605f48e (+0x594000 al escalar)
//   y se ve nítido en los 5 estilos de menú.
#include "gen.h"

extern void orig_on_io_read(u32 key, u32 op, fw_resp_t *r);
extern void orig_on_io_write(u32 key, const u8 *req, u8 *ack);
extern u32  orig_on_menu_open(void);

#define IMG_BASE  0x00F00000u
#define IMG_MAX   0x00080000u // 512 KB
#define IMG_MAGIC 0x31474D49u // "IMG1"
#define CAP_EXT_IMAGE 0x00000002u

static const u16 EMPTY_TXT[] = u"Envia imagen (07F1)";

static u32 rd_u32_le(const u8 *p)
{
    return (u32)p[0] | ((u32)p[1] << 8) | ((u32)p[2] << 16) | ((u32)p[3] << 24);
}

static u16 rd_u16_le(const u8 *p)
{
    return (u16)((u16)p[0] | ((u16)p[1] << 8));
}

void on_io_read(u32 key, u32 op, fw_resp_t *r)
{
    if (key != CAPS_KEY) {
        orig_on_io_read(key, op, r);
        return;
    }
    // "FOGG" | ver=2 | caps_mask u32 BE | max_w u16 BE | max_h u16 BE | max_bytes u32 BE
    // | fogg major u8 | minor u8 | patch u8 | variant u8   (ver 2: these last 4 bytes)
    static const u8 hdr[5] = { 'F', 'O', 'G', 'G', 2 };
    fw_resp_bytes(r, hdr, 5);
    fw_resp_u32(r, CAP_EXT_IMAGE);
    fw_resp_u8(r, 466 >> 8);
    fw_resp_u8(r, 466 & 0xFF);
    fw_resp_u8(r, 466 >> 8);
    fw_resp_u8(r, 466 & 0xFF);
    fw_resp_u32(r, IMG_MAX);
    fw_resp_u8(r, FOGG_VER_MAJOR);
    fw_resp_u8(r, FOGG_VER_MINOR);
    fw_resp_u8(r, FOGG_VER_PATCH);
    fw_resp_u8(r, FOGG_VARIANT);
}

void on_io_write(u32 key, const u8 *req, u8 *ack)
{
    if (key != IMG_KEY) {
        orig_on_io_write(key, req, ack);
        return;
    }
    u32 total = rd_u32_le(req + 1);
    u32 offset = rd_u32_le(req + 5);
    const u8 *data = (const u8 *)rd_u32_le(req + 9);
    u32 len = rd_u32_le(req + 13);

    if (total == 0 || total > IMG_MAX || offset > total || len > total - offset) {
        *ack = 18;
        return;
    }
    fw_ext_flash_open();
    u32 start_sec = offset & ~0xFFFu;
    u32 end_pos = offset + len;
    for (u32 s = start_sec; s < end_pos; s += 0x1000u) {
        if (s >= offset) {
            fw_ext_flash_erase(0, IMG_BASE + s);
        }
    }
    if (len > 0) {
        fw_ext_flash_write(data, IMG_BASE + offset, len);
    }
    fw_ext_flash_close();
    *ack = 0;
}

u32 on_menu_open(void)
{
    // Copiar el icono 80x80 una sola vez a flash externa (0xF80000) si aún no coincide.
    u8 head[8];
    fw_ext_flash_read(head, __fogg_icon_bp_icon_ext, 8);
    int same = 1;
    for (u32 i = 0; i < 8 && i < __fogg_icon_bp_icon_len; i++) {
        if (head[i] != __fogg_icon_bp_icon_data[i]) {
            same = 0;
            break;
        }
    }
    if (!same) {
        fw_ext_flash_open();
        for (u32 s = 0; s < __fogg_icon_bp_icon_len; s += 0x1000u) {
            fw_ext_flash_erase(0, __fogg_icon_bp_icon_ext + s);
        }
        fw_ext_flash_write(__fogg_icon_bp_icon_data, __fogg_icon_bp_icon_ext, __fogg_icon_bp_icon_len);
        fw_ext_flash_close();
    }
    return orig_on_menu_open();
}

u32 on_open(void)
{
    return 60;
}

void on_close(void)
{
}

void on_draw(fw_widget_t *w)
{
    if (w != FW_BP_WIDGET_BG) {
        return;
    }
    u8 hdr[16];
    fw_ext_flash_read(hdr, IMG_BASE, 16);
    u32 magic = rd_u32_le(hdr);
    u16 iw = rd_u16_le(hdr + 4);
    u16 ih = rd_u16_le(hdr + 6);
    u32 ks = rd_u32_le(hdr + 8);

    if (magic == IMG_MAGIC && iw > 0 && iw <= 466 && ih > 0 && ih <= 466) {
        fw_fill_rect(0, 0, 465, 465, 0xFFFFFF);
        fw_image_t img;
        img.loc = 0xFFFFFFFFu;
        img.off = 16;
        img.w = iw;
        img.h = ih;
        img.kind_size = ks;
        fw_draw_image_at(233, 233, FW_HCENTER | FW_VCENTER, &img, IMG_BASE);
    } else {
        fw_fill_rect(0, 0, 465, 465, 0x0B192C);
        fw_draw_text(40, 200, 426, 260, FW_TEXT_CENTER, 0, EMPTY_TXT, 0xFFFFFF, 0);
    }
}

u32 on_touch(u32 ev, fw_widget_t *w)
{
    (void)ev;
    (void)w;
    return 0;
}
