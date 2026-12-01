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
// 4 KB-aligned address of the store, then the image. Integers are little-endian.
#pragma once

#ifndef FOGG_TYPES
#define FOGG_TYPES
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
#endif

#define FAPP_ABI 1u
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
    u32 reserved;   // 0
    u32 hdr_crc;    // CRC-32 of bytes 4..60
} fapp_store_hdr_t;
_Static_assert(sizeof(fapp_store_hdr_t) == FAPP_HDR_SIZE, "fapp_store_hdr_t");

typedef struct {
    u16 year;
    u8 month, day, hour, min, sec;
} fapp_time_t;

// An image inside the app: RGB565 (kind 0x01, big-endian, rows padded to 4 bytes) or RGBA5658
// (0x02), or their RLE forms (0x11 / 0x12, size in bytes << 8 | kind). `data` must be 4-byte aligned.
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
};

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
};

typedef struct {
    u32 magic;      // FAPP_MAGIC
    u16 abi;        // FAPP_ABI
    u16 flags;      // 0
    u32 ram_size;   // bytes of state; 0..FAPP_RAM_MAX
    // All optional except draw. `ram` is the app's state, zeroed before open().
    u32 (*open)(const fapp_host_t *h, void *ram);                 // non-zero: refuse to start
    void (*close)(const fapp_host_t *h, void *ram);
    void (*draw)(const fapp_host_t *h, void *ram);                // the screen is cleared to black first
    u32 (*input)(const fapp_host_t *h, void *ram, u32 ev, int a, int b);
    void (*timer)(const fapp_host_t *h, void *ram);
} fapp_t;

// The descriptor of an app: put it first in the image.
#define FAPP_DESCRIPTOR const fapp_t fapp __attribute__((section(".fapp"), used))
