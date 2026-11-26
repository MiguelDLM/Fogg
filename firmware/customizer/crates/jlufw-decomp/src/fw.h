/* Reading the decompiled firmware.
 *
 * Every function here is checked against the machine code: see README.md.
 * Memory is addressed as on the watch: W/H/B read or write 4, 2 and 1 bytes,
 * SH/SB sign-extend, D is 8 bytes. CFG, GUI, SYS and RTC are the big structures
 * described in firmware/docs/01. STR(address, "text") is a string constant and
 * FP(address, name) the address of a function; both stand for the address.
 * a0.. are register arguments, s0.. stack ones; `fp` is the stack frame, where
 * something takes the address of a local. CALL is a call through a pointer and
 * ROM one into the boot ROM: target, argument count, arguments.
 * fadd/fmul/... work on floats held in integers, F(1.5f) is a float constant.
 */
#pragma once
#include <stdint.h>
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
#define W(a) (*(volatile u32 *)(uintptr_t)(a))
#define H(a) (*(volatile u16 *)(uintptr_t)(a))
#define B(a) (*(volatile u8 *)(uintptr_t)(a))
#define D(a) (*(volatile u64 *)(uintptr_t)(a))
#define SH(a) ((u32)(s32)(s16)H(a))
#define SB(a) ((u32)(s32)(s8)B(a))
#define STR(a, s) ((u32)(a))
#define FP(a, n) ((u32)(a))
#define FN(n) n
#define LOOP
#define GOTO(l) goto l
#define HI32(x) ((u32)((u64)(x) >> 32))
#define PAIR(h, l) ((u64)(u32)(h) << 32 | (u32)(l))
/* A register the last call spoiled, read without being set: the source passed an undefined value. */
#define UNDEF(r) 0u
/* Address of the frame: n bytes below the caller's stack pointer. */
u32 FRAME(u32 n);
#define ASM(s) ((void)0)
/* After a call that never comes back. */
#define STOP for (;;)
u32 RETADDR(void);
u32 CALL(u32 target, int n, ...);
u64 CALL64(u32 target, int n, ...);
u32 ROM(u32 target, int n, ...);
u64 ROM64(u32 target, int n, ...);
/* Shifts by 32 or more give 0; divisions by 0 give 0. */
u32 SHL(u32 a, u32 n);
u32 SHR(u32 a, u32 n);
u32 SAR(u32 a, u32 n);
u32 ROL(u32 a, u32 n);
/* Left when positive, right when negative. */
u32 SHIFT(u32 a, u32 n);
u32 DIVU(u32 a, u32 b);
u32 DIVS(u32 a, u32 b);
u64 SHL64(u64 a, u32 n);
u64 SHR64(u64 a, u32 n);
u64 SAR64(u64 a, u32 n);
u64 DIVU64(u64 a, u32 b);
u64 DIVS64(u64 a, u32 b);
/* Bit fields: value, position, length; SBITS sign-extends. */
u32 BITS(u32 v, u32 p, u32 l);
u32 SBITS(u32 v, u32 p, u32 l);
u32 SETBITS(u32 old, u32 v, u32 p, u32 l);
u32 F(float f);
u32 fadd(u32 a, u32 b), fsub(u32 a, u32 b), fmul(u32 a, u32 b), fdiv(u32 a, u32 b);
u32 feq(u32 a, u32 b), fne(u32 a, u32 b), flt(u32 a, u32 b), fle(u32 a, u32 b), fgt(u32 a, u32 b), fge(u32 a, u32 b);
/* The same, true when either is not a number. */
u32 fueq(u32 a, u32 b), fune(u32 a, u32 b), fult(u32 a, u32 b), fule(u32 a, u32 b), fugt(u32 a, u32 b), fuge(u32 a, u32 b);
u32 ftoi(u32 a), ftoi_floor(u32 a), ftoi_ceil(u32 a), ftoi_round(u32 a), ftou(u32 a), ftou_floor(u32 a), ftou_ceil(u32 a), ftou_round(u32 a);
u32 truncf_(u32 a), floorf_(u32 a), ceilf_(u32 a), roundf_(u32 a), itof(u32 a), utof(u32 a), fmin(u32 a, u32 b), fmax(u32 a, u32 b);
u32 abs(u32 a), smin(u32 a, u32 b), smax(u32 a, u32 b), umin(u32 a, u32 b), umax(u32 a, u32 b);
u32 rev8(u32 a), rev16(u32 a), clz(u32 a), sat16(u32 a), sat8(u32 a), satu16(u32 a), satu8(u32 a);
u64 smull(u32 a, u32 b), umull(u32 a, u32 b);
/* Flags of a +/- b with carry in. */
u32 addc_carry(u32 a, u32 b, u32 c), subc_carry(u32 a, u32 b, u32 c), add_over(u32 a, u32 b, u32 c), sub_over(u32 a, u32 b, u32 c);
/* Maths coprocessor; operation 16 is sine and cosine, 22 and 23 are used by exp and log. */
u64 copex(u64 x, u32 op);
