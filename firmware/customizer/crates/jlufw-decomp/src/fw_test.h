/* The same names, over made-up memory: one function at a time, calls recorded. */
#pragma once
#include <cmath>
#include <csetjmp>
#include <cstdint>
#include <cstring>
#include <initializer_list>
namespace fw {
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint64_t u64;
typedef int8_t s8;
typedef int16_t s16;
typedef int32_t s32;
typedef int64_t s64;
#define CFG 0x158058u
#define GUI 0x15BBF0u
#define SYS 0x1518B0u
#define RTC 0x157E48u
u32 ld(u32 a, int n);
void st(u32 a, int n, u32 v);
void lim();
[[noreturn]] void done();
u32 stub(u32 target, std::initializer_list<u32> args);
u32 retv(u32 r);
extern u32 g_calls;
template <int N> struct R {
    u32 a;
    operator u32() const { return ld(a, N); }
    u32 operator=(u32 v) const { st(a, N, v); return v; }
    u32 operator=(const R &o) const { u32 v = o; st(a, N, v); return v; }
    u32 operator+=(u32 v) const { return *this = (u32)*this + v; }
    u32 operator-=(u32 v) const { return *this = (u32)*this - v; }
    u32 operator&=(u32 v) const { return *this = (u32)*this & v; }
    u32 operator|=(u32 v) const { return *this = (u32)*this | v; }
    u32 operator^=(u32 v) const { return *this = (u32)*this ^ v; }
};
struct R8 {
    u32 a;
    operator u64() const { u64 l = ld(a, 4); return l | (u64)ld(a + 4, 4) << 32; }
    u64 operator=(u64 v) const { st(a, 4, (u32)v); st(a + 4, 4, (u32)(v >> 32)); return v; }
    u64 operator=(const R8 &o) const { return *this = (u64)o; }
};
#define W(x) (R<4>{(u32)(x)})
#define H(x) (R<2>{(u32)(x)})
#define B(x) (R<1>{(u32)(x)})
#define D(x) (R8{(u32)(x)})
#define SH(x) ((u32)(s32)(s16)ld((u32)(x), 2))
#define SB(x) ((u32)(s32)(s8)ld((u32)(x), 1))
#define STR(a, s) ((u32)(a))
#define FP(a, n) ((u32)(a))
#define FN(n) def_##n
#define LOOP lim()
#define GOTO(l) do { lim(); goto l; } while (0)
#define FRAME(n) (0x120000u - (n))
#define STOP done()
#define ASM(s) ((void)0)
#define RETADDR() 0xFFFFFFF0u
#define HI32(x) ((u32)((u64)(x) >> 32))
#define PAIR(h, l) ((u64)(u32)(h) << 32 | (u32)(l))
template <class... T> u32 CALL(u32 t, int, T... a) { stub(t, {(u32)a...}); return retv(0); }
template <class... T> u64 CALL64(u32 t, int, T... a) { stub(t, {(u32)a...}); return retv(0) | (u64)retv(1) << 32; }
#define ROM CALL
#define ROM64 CALL64
inline u32 SHL(u32 a, u32 n) { return n > 31 ? 0 : a << n; }
inline u32 SHR(u32 a, u32 n) { return n > 31 ? 0 : a >> n; }
inline u32 SAR(u32 a, u32 n) { return (u32)((s32)a >> (n > 31 ? 31 : n)); }
inline u32 ROR(u32 a, u32 n) { n &= 31; return n ? a >> n | a << (32 - n) : a; }
inline u32 SHIFT(u32 a, u32 n) { return (s32)n < 0 ? SHR(a, 0u - n) : SHL(a, n); }
inline u32 DIVU(u32 a, u32 b) { return b ? a / b : 0; }
inline u32 DIVS(u32 a, u32 b) { return !b ? 0 : b == ~0u ? 0u - a : (u32)((s32)a / (s32)b); }
inline u64 SHL64(u64 a, u32 n) { return n > 63 ? 0 : a << n; }
inline u64 SHR64(u64 a, u32 n) { return n > 63 ? 0 : a >> n; }
inline u64 SAR64(u64 a, u32 n) { return (u64)((s64)a >> (n > 63 ? 63 : n)); }
inline u64 DIVU64(u64 a, u32 b) { return b ? a / b : 0; }
inline u64 DIVS64(u64 a, u32 b) { return !b ? 0 : b == ~0u ? (u64)0 - a : (u64)((s64)a / (s64)(s32)b); }
inline u32 BITS(u32 v, u32 p, u32 l) { if (!l) return 0; v >>= p & 31; u32 s = 32 - (l > 32 ? 32 : l); return s > 31 ? 0 : v << s >> s; }
inline u32 SBITS(u32 v, u32 p, u32 l) { if (!l) return 0; v >>= p & 31; u32 s = 32 - (l > 32 ? 32 : l); return s > 31 ? 0 : (u32)((s32)(v << s) >> s); }
inline u32 SETBITS(u32 o, u32 v, u32 p, u32 l) { u32 m = l >= 32 ? ~0u : ((1u << l) - 1) << (p & 31); return (o & ~m) | ((v << (p & 31)) & m); }
inline float U2F(u32 a) { float f; memcpy(&f, &a, 4); return f; }
inline u32 F2U(float f) { if (f != f) return 0x7FC00000u; u32 a; memcpy(&a, &f, 4); return a; }
inline u32 F(float f) { return F2U(f); }
inline u32 fadd(u32 a, u32 b) { return F2U(U2F(a) + U2F(b)); }
inline u32 fsub(u32 a, u32 b) { return F2U(U2F(a) - U2F(b)); }
inline u32 fmul(u32 a, u32 b) { return F2U(U2F(a) * U2F(b)); }
inline u32 fdiv(u32 a, u32 b) { return F2U(U2F(a) / U2F(b)); }
#define CMPF(n, op) inline u32 n(u32 a, u32 b) { return U2F(a) op U2F(b); }
#define UNO(a, b) (U2F(a) != U2F(a) || U2F(b) != U2F(b))
#define CMPU(n, op) inline u32 n(u32 a, u32 b) { return UNO(a, b) || U2F(a) op U2F(b); }
CMPF(feq, ==) CMPF(flt, <) CMPF(fle, <=) CMPF(fgt, >) CMPF(fge, >=)
inline u32 fne(u32 a, u32 b) { return !UNO(a, b) && U2F(a) != U2F(b); }
CMPU(fueq, ==) CMPU(fult, <) CMPU(fule, <=) CMPU(fugt, >) CMPU(fuge, >=)
inline u32 fune(u32 a, u32 b) { return UNO(a, b) || U2F(a) != U2F(b); }
inline u32 sat_s(float f) { return f != f ? 0 : f >= 2147483648.f ? 0x7FFFFFFFu : f < -2147483648.f ? 0x80000000u : (u32)(s32)f; }
inline u32 sat_u(float f) { return f != f || f <= 0 ? 0 : f >= 4294967296.f ? ~0u : (u32)f; }
inline u32 ftoi(u32 a) { return sat_s(truncf(U2F(a))); }
inline u32 ftoi_floor(u32 a) { return sat_s(floorf(U2F(a))); }
inline u32 ftoi_ceil(u32 a) { return sat_s(ceilf(U2F(a))); }
inline u32 ftoi_round(u32 a) { return sat_s(roundf(U2F(a))); }
inline u32 ftou(u32 a) { return sat_u(truncf(U2F(a))); }
inline u32 ftou_floor(u32 a) { return sat_u(floorf(U2F(a))); }
inline u32 ftou_ceil(u32 a) { return sat_u(ceilf(U2F(a))); }
inline u32 ftou_round(u32 a) { return sat_u(roundf(U2F(a))); }
inline u32 raw(float f) { u32 a; memcpy(&a, &f, 4); return a; }
inline u32 truncf_(u32 a) { return raw(truncf(U2F(a))); }
inline u32 floorf_(u32 a) { return raw(floorf(U2F(a))); }
inline u32 ceilf_(u32 a) { return raw(ceilf(U2F(a))); }
inline u32 roundf_(u32 a) { return raw(roundf(U2F(a))); }
inline u32 itof(u32 a) { return raw((float)(s32)a); }
inline u32 utof(u32 a) { return raw((float)a); }
inline u32 abs(u32 a) { return (s32)a < 0 ? 0u - a : a; }
inline u32 smin(u32 a, u32 b) { return (s32)a < (s32)b ? a : b; }
inline u32 smax(u32 a, u32 b) { return (s32)a > (s32)b ? a : b; }
inline u32 umin(u32 a, u32 b) { return a < b ? a : b; }
inline u32 umax(u32 a, u32 b) { return a > b ? a : b; }
inline u32 fmin(u32 a, u32 b) { float x = U2F(a), y = U2F(b); return raw(x != x ? y : y != y ? x : y < x ? y : x); }
inline u32 fmax(u32 a, u32 b) { float x = U2F(a), y = U2F(b); return raw(x != x ? y : y != y ? x : y > x ? y : x); }
inline u32 rev8(u32 a) { return __builtin_bswap32(a); }
inline u32 rev16(u32 a) { return a << 16 | a >> 16; }
inline u32 clz(u32 a) { return a ? __builtin_clz(a) : 32; }
inline u32 sat16(u32 a) { s32 x = (s32)a; return (u32)(x < -32768 ? -32768 : x > 32767 ? 32767 : x); }
inline u32 sat8(u32 a) { s32 x = (s32)a; return (u32)(x < -128 ? -128 : x > 127 ? 127 : x); }
inline u32 satu16(u32 a) { return a > 0xFFFF ? 0xFFFF : a; }
inline u32 satu8(u32 a) { return a > 0xFF ? 0xFF : a; }
inline u64 smull(u32 a, u32 b) { return (u64)((s64)(s32)a * (s32)b); }
inline u64 umull(u32 a, u32 b) { return (u64)a * b; }
inline u32 addc_carry(u32 a, u32 b, u32 c) { return ((u64)a + b + c) >> 32 != 0; }
inline u32 subc_carry(u32 a, u32 b, u32 c) { return ((u64)a + (u32)~b + c) >> 32 != 0; }
u32 mix(u32 a, u32 b);
inline u64 copex(u64 x, u32 n) { u32 k = mix((u32)x, (u32)(x >> 32) ^ n); return k | (u64)mix(k, n) << 32; }
#define UNDEF(r) retv(r)
inline u32 add_over(u32 a, u32 b, u32 c) { u32 r = a + b + c; return (~(a ^ b) & (a ^ r)) >> 31; }
inline u32 sub_over(u32 a, u32 b, u32 c) { return add_over(a, ~b, c); }
