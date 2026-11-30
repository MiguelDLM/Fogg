// The function the probe runs from the external flash window. Its machine code is embedded in main.c
// (probe_code.h, made by gen.sh): position independent, no data, one call out through `cb`.
typedef unsigned int u32;

u32 probe_fn(u32 x, u32 n, u32 (*cb)(u32))
{
    for (u32 i = 0; i < n; i++) {
#define ROUND(k) x = x * 1664525u + 1013904223u + (k); x ^= x >> 13; x += (x << 3) ^ i;
        ROUND(1) ROUND(2) ROUND(3) ROUND(4) ROUND(5) ROUND(6) ROUND(7) ROUND(8)
    }
    return cb(x);
}
