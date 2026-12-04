// Fogg apps: the contract between an app installed over Bluetooth and the `app-host` mod.
//
// An app is code + read-only data, linked by `apps/sdk/build.py` and relocated by the phone to the
// place the watch gives it in its app store (external flash). It runs in place through the CPU
// window `0x4000000`, only while it is open, and only through the host:
//   - it starts with `fapp_t` (`FAPP_DESCRIPTOR`), whose callbacks the host calls;
//   - it calls the watch only through `fapp_host_t` (never firmware addresses);
//   - it has **no writable globals**: its state lives in `ram` (PSRAM, `ram_size` bytes, zeroed on
//     open, given back on close or when the screen turns off).
//
// Store layout (shared with the host and `jlufw::fapp`): each app is a 64-byte `fapp_store_hdr_t` at a
// 4 KB-aligned address of the store, then the image, then (from the next sector) `data_size` bytes for
// the app's data: a u32 length (0xFFFFFFFF: none yet) and that many bytes. Integers are little-endian.
#pragma once

#ifndef FOGG_TYPES
#define FOGG_TYPES
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
#endif

// ABI 2 adds the app's data (data_size / data_read): bytes the phone app sends for it (its companion,
// e.g. the notes of Notas). The host runs ABI 1 apps too.
// ABI 3 adds the watch's keys (FAPP_KEY), the magnetometer and accelerometer (mag, sensors) and the
// watch's stock tones (tone). ABI 4 adds data_image: images the phone sends in the app's data (sprites
// that change without reinstalling the app). An app declares the ABI it needs in its descriptor; the
// host runs all.
#define FAPP_ABI 4u
#define FAPP_ABI_DATA 2u              // what Notas declares: runs on a watch whose host is ABI 2
#define FAPP_ABI_KEYS 3u              // keys, sensors, tones (Diag, Omnitrix, Radar): runs on an ABI 3 host
// An app declares the lowest ABI whose functions it calls, not FAPP_ABI: a higher one is refused by a
// watch whose host is older, for nothing.
#define FAPP_MAGIC 0x50504146u        // "FAPP": the image's first word
#define FAPP_HDR_MAGIC 0x31444846u    // "FHD1": the store header
#define FAPP_STATE_PENDING 0xFFFFFFFFu // written, not yet checked (as erased)
#define FAPP_STATE_VALID 0x4B4F5041u  // "APOK": checked and installed
#define FAPP_STATE_DELETED 0u         // removed (bits only cleared: no erase needed)
#define FAPP_HDR_SIZE 64u
#define FAPP_NAME_LEN 12u             // UTF-16 code units, 0-terminated if shorter
#define FAPP_RAM_MAX 0x40000u         // 256 KB of PSRAM at most (354 KB free with the screen on [H])

typedef struct {
    u32 state;      // FAPP_STATE_*; the only field changed after the install
    u32 magic;      // FAPP_HDR_MAGIC
    u32 addr;       // external-flash address of this header (must match where it is)
    u32 total;      // header + image, bytes
    u32 image_crc;  // CRC-32 (IEEE) of the image
    u32 ram_size;   // = fapp_t.ram_size
    u32 app_id;     // the store's id for the app
    u16 version;
    u16 abi;        // FAPP_ABI
    u16 name[FAPP_NAME_LEN];
    u32 data_size;  // bytes reserved after the image for the app's data (whole 4 KB sectors; 0: none)
    u32 hdr_crc;    // CRC-32 of bytes 4..60
} fapp_store_hdr_t;
_Static_assert(sizeof(fapp_store_hdr_t) == FAPP_HDR_SIZE, "fapp_store_hdr_t");

typedef struct {
    u16 year;
    u8 month, day, hour, min, sec;
} fapp_time_t;

// An image inside the app: RGB565 (kind 0x01, big-endian, rows padded to 4 bytes) or RGBA5658
// (0x21), or their RLE forms (0x11 / 0x31, size in bytes << 8 | kind). `data` must be 4-byte aligned.
// These are the firmware descriptor's codes: bit 5 = alpha, bits 3-4 = RLE (draw_image_at 0x600B150
// [L]). The UI pack container's 0x02 / 0x12 (docs/ui_packages) are not: 0x12 draws as RGB565-RLE.
typedef struct {
    const void *data;
    u16 w, h;
    u32 kind_size;
} fapp_image_t;

// Anchors for image and number: horizontal | vertical.
enum { FAPP_LEFT = 1, FAPP_HCENTER = 2, FAPP_RIGHT = 4, FAPP_TOP = 8, FAPP_VCENTER = 16, FAPP_BOTTOM = 32 };
// Text alignment in its box.
enum { FAPP_TEXT_LEFT = 1, FAPP_TEXT_CENTER = 3, FAPP_TEXT_RIGHT = 5 };
// Digit sets of the watch for number(). Add FAPP_MIN_DIGITS(n) to pad with zeros ("08").
enum { FAPP_DIGITS_18x28 = 0, FAPP_DIGITS_44x66 = 1, FAPP_DIGITS_12x24 = 2 };
#define FAPP_MIN_DIGITS(n) ((u32)(n) << 8)

// What input() receives. Coordinates are screen pixels (466×466, (0,0) top left).
enum {
    FAPP_TAP = 1,    // a, b = x, y
    FAPP_DOWN = 2,   // a, b = x, y
    FAPP_MOVE = 3,   // a, b = x, y
    FAPP_UP = 4,     // a, b = x, y (only when the touch was not a tap)
    FAPP_CROWN = 5,  // a = +1 / -1
    FAPP_BACK = 6,   // return 1 to stay; 0 (or not handled) leaves the app
    FAPP_KEY = 7,    // ABI 3: a = the firmware's key code, b = its event (1 = click). Return 1 to consume it
                     // (no FAPP_BACK / FAPP_CROWN for it); 0: handled as before. Only keys the firmware
                     // sends to the open window reach it. Holding the top button still powers off.
};

// ABI 3: what the watch's sensors last gave (docs/05). Floats are IEEE-754 bits: the host has no
// floating point. `out` is the fusion of the magnetometer and the accelerometer (azimuth, pitch, roll
// by its position; not yet checked on the watch), `field` the calibrated field.
typedef struct {
    u32 mag_kind;    // 0: no magnetometer, 1: MMC5603, 3: QMC6309 (GUI+151)
    u32 mag_state;   // GUI+60: 1 present and stopped, 3 running
    u32 fusion;      // GUI+5444, as the compass window reads it (1 once the fusion settles)
    u32 out[3];      // GUI+5432
    u32 field[3];    // GUI+5196
    int acc[3];      // GUI+426: 1024 = 1 g
} fapp_sensors_t;

typedef struct fapp_host fapp_host_t;
struct fapp_host {
    u32 abi;                                                      // FAPP_ABI
    void (*fill_rect)(int x0, int y0, int x1, int y1, u32 rgb);   // corners included, rgb = 0xRRGGBB
    void (*text)(int x0, int y0, int x1, int y1, int align, const u16 *utf16, u32 rgb);
    void (*number)(int x, int y, int anchor, int value, int digits);   // digits: set | FAPP_MIN_DIGITS(n)
    void (*image)(int x, int y, int anchor, const fapp_image_t *img);
    void (*repaint)(void);                                        // draw() is called again soon
    void (*timer)(u32 ms);                                        // one-shot timer(); 0 stops it
    u32 (*ticks_ms)(void);
    void (*now)(fapp_time_t *t);
    u32 (*battery)(void);                                         // percent
    void (*vibrate)(u32 ms, u32 strength);                        // strength 1..100
    void (*keep_awake)(u32 on);                                   // 1: the screen does not time out
    void (*exit)(void);                                           // back to the launcher after this call
    // ABI 2: the app's data, as the phone last sent it (CMD_DATA + a 07F4 file). Read-only here.
    u32 (*data_size)(void);                                       // bytes; 0 when none was sent
    u32 (*data_read)(u32 offset, void *dst, u32 n);               // bytes copied (fewer at the end)
    // ABI 3.
    void (*mag)(u32 on);                                          // starts / stops the magnetometer task (stopped when the app closes)
    void (*sensors)(fapp_sensors_t *s);
    u32 (*tone)(u32 id);                                          // FAPP_TONE_*; 0: started, else the firmware's error
    // ABI 4: an image stored in the app's data. `img->data` is not a pointer: it is the image's offset in
    // the data, as data_read counts it (4-byte aligned). The GPU reads it from the external flash like the
    // app's own images. Nothing is drawn unless the whole image (RLE: kind_size >> 8 bytes; raw: rows
    // padded to 4 bytes) lies inside the data. The GPU reads RLE rows one after another and ignores the
    // row table [H]: every row needs its own stream, in order.
    void (*data_image)(int x, int y, int anchor, const fapp_image_t *img);
};
enum { FAPP_TONE_BT = 0, FAPP_TONE_LOW_POWER = 1, FAPP_TONE_MUSIC = 2, FAPP_TONE_POWER_ON = 3 };
#define FAPP_TONE_SINE(freq_hz, ms) (0x80000000u | (((u32)(freq_hz) & 0x3FFFu) << 12) | ((u32)(ms) & 0xFFFu))
#define FAPP_TONE_RADAR_BTN  0xC0000001u
#define FAPP_TONE_RADAR_PING 0xC0000002u
#define FAPP_TONE_RADAR_BTN_V(vol)  (0xC0000001u | (((u32)(vol) & 0x1Fu) << 8))
#define FAPP_TONE_RADAR_PING_V(vol) (0xC0000002u | (((u32)(vol) & 0x1Fu) << 8))

// Set in `flags` by an app whose `icon` field is real: the host never reads past the original,
// 32-byte fapp_t (FAPP_T_CORE_SIZE) for an app built before this field existed, so `flags == 0`
// (every such app's own literal initialiser, e.g. `{ FAPP_MAGIC, FAPP_ABI_DATA, 0, ... }`) is what
// keeps them showing the launcher's generic icon instead of a stray read past their own struct.
#define FAPP_FLAG_ICON 1u

typedef struct {
    u32 magic;      // FAPP_MAGIC
    u16 abi;        // FAPP_ABI
    u16 flags;      // FAPP_FLAG_ICON, or 0
    u32 ram_size;   // bytes of state; 0..FAPP_RAM_MAX
    // All optional except draw. `ram` is the app's state, zeroed before open().
    u32 (*open)(const fapp_host_t *h, void *ram);                 // non-zero: refuse to start
    void (*close)(const fapp_host_t *h, void *ram);
    void (*draw)(const fapp_host_t *h, void *ram);                // the screen is cleared to black first
    u32 (*input)(const fapp_host_t *h, void *ram, u32 ev, int a, int b);
    void (*timer)(const fapp_host_t *h, void *ram);
    // Added after `timer` without moving anything before it, and read by the host only when
    // FAPP_FLAG_ICON is set: an app built before this field existed never has it, and its `flags`
    // is always the literal 0 it was compiled with, so the host falls back to a generic icon for
    // it instead of reading whatever byte happens to follow its (smaller) compiled struct.
    // RGB565 or RGBA5658 (plain or RLE, like any fapp_image_t), drawn ~96x96 in the launcher grid.
    const fapp_image_t *icon;      // e.g. `&ICON` from `image ICON icon.png` in app.txt
} fapp_t;

// The original size of fapp_t, before `icon` — what the host requires of *every* app regardless of
// which SDK built it. Never change this to sizeof(fapp_t): that would silently raise the minimum
// size `read_hdr`/`check_app` demand, which could reject an already-installed app that predates a
// later field for no reason of its own.
#define FAPP_T_CORE_SIZE 32u
_Static_assert(FAPP_T_CORE_SIZE == sizeof(fapp_t) - sizeof(const fapp_image_t *), "FAPP_T_CORE_SIZE");

// The descriptor of an app: put it first in the image.
#define FAPP_DESCRIPTOR const fapp_t fapp __attribute__((section(".fapp"), used))
