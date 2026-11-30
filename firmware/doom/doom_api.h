// SPDX-License-Identifier: GPL-2.0-or-later
/* The contract between the Doom blob (watch_glue.c, in external flash) and the watch mod (firmware/mods/doom).
 * The blob starts with `doom_api_t`; the mod finds it at the blob's CPU address and calls through it. */
#pragma once
#include <stdint.h>

#define DOOM_API_MAGIC 0x4D4F4F44u          /* "DOOM" */
#define DOOM_API_VERSION 5u

/* The picture on the 466 x 466 screen: 320 x 200 scaled by 6/5 fits inside the round panel
 * (diagonal 453 px < 466). */
#define DOOM_PIC_W 384
#define DOOM_PIC_H 240
#define DOOM_PIC_X ((466 - DOOM_PIC_W) / 2)
#define DOOM_PIC_Y ((466 - DOOM_PIC_H) / 2)

enum { DOOM_STATE_RUNNING = 1, DOOM_STATE_STOPPED = 2 };

/* Touch, as the firmware reports it [L]: the window's raw handler (+36) gets press, move and release; a short
 * tap (< 800 ms, little movement) is reported instead as a click on the widget under it (+24), with no
 * release, so the mod forwards that as DOOM_TOUCH_TAP at the last touched point (GUI+350/352). */
enum { DOOM_TOUCH_DOWN = 1, DOOM_TOUCH_MOVE = 2, DOOM_TOUCH_UP = 3, DOOM_TOUCH_TAP = 4 };

/* The external flash image the mod checks before running anything: the engine (doom_api_t first), the WAD
 * (uncompressed: lumps are read in place), 0xFF padding to DOOM_IMAGE_SIZE, and this trailer in the last 8
 * bytes. It lives in the custom-watchface slot (0x4A4000, 983,040 B): the firmware reads that slot's first 4
 * bytes as a dial header and, with "DOOM" there (byte 3 = 0x4D > 2), loads 0 dial elements [L] 0x60551EC. */
#define DOOM_IMAGE_SIZE 0xB4000u
#define DOOM_TRAILER "DOOMEND2"

/* The picture as the engine leaves it, for the mod's own pixel callback. The firmware's drawing task calls
 * that callback, so it must not run code in the external flash (PC limits, docs/05 §4): the mod reads these
 * tables from PSRAM and the engine never runs outside the UI task. Valid while the state is RUNNING. */
typedef struct {
    const uint8_t *video;       /* 320 x 200 palette indices (I_VideoBuffer) */
    const uint16_t *pal;        /* 256 panel pixels, as the firmware's rgb565 gives them */
    const uint16_t *xmap;       /* DOOM_PIC_W source columns */
    const uint8_t *ymap;        /* DOOM_PIC_H source rows */
    uint32_t step_ms;           /* duration of the last doom_tick call in real ms */
    uint32_t cycle_ms;          /* real ms between consecutive doom_tick starts */
} doom_frame_t;

/* What the watch gives the blob (firmware functions, resolved by the mod's linker). */
typedef struct {
    uint32_t (*ticks_ms)(void);             /* monotonic milliseconds */
    uint32_t (*rgb565)(uint32_t rgb888);    /* the panel's pixel format, as the firmware's QR callback uses */
    void (*frame)(void);                    /* a new picture is ready: repaint */
    void (*log)(const char *p, uint32_t n); /* may be null */
} doom_host_t;

typedef struct {
    uint32_t magic, version;
    uint32_t (*init)(const doom_host_t *host);      /* returns DOOM_STATE_* */
    uint32_t (*tick)(void);                          /* one doomgeneric_Tick; returns DOOM_STATE_* */
    const doom_frame_t *frame;                       /* the picture (in the blob's PSRAM) */
    void (*key)(uint32_t doomkey, uint32_t down);
    void (*touch)(uint32_t kind, int32_t x, int32_t y);  /* DOOM_TOUCH_*, screen coordinates */
    const char *(*error)(void);                      /* I_Error text after DOOM_STATE_STOPPED */
    /* The PSRAM range the blob owns. The mod gets it from the firmware's own PSRAM allocator when the app
     * opens and frees it when it closes; the blob is linked where that block lands (build.py --ram). */
    uint32_t ram_start, ram_end;
    /* The player's numbers, for the mod to draw in the strips around the picture (FM1_SMALL has no status
     * bar): v[0] health, v[1] armour, v[2] ammo of the weapon in hand (-1 none), v[3] weapon, v[4] dead. */
    void (*hud)(int32_t v[5]);
} doom_api_t;
