/* SPDX-License-Identifier: GPL-2.0-or-later */
/* setjmp / longjmp for the Doom blob. newlib's pi32v2 versions also save and restore the system registers
 * (psr, icfg, reti, rete, retx, ssp, usp), which inside the watch's RTOS could change the interrupt state.
 * These keep only what a C call preserves: r4-r15, sp and rets. Buffer: 14 words (r4-r15, sp, rets).
 * `[r0+] = {..}` does not move r0 (that would be `[r0++]`), hence the explicit offsets. */
    .text
    .global doom_setjmp
doom_setjmp:
    [r0+] = {r15-r4}
    r1 = sp
    [r0+48] = r1
    r1 = rets
    [r0+52] = r1
    r0 = 0
    rts

    .global doom_longjmp
doom_longjmp:
    r2 = r0
    r0 = r1
    {r15-r4} = [r2+]
    r3 = [r2+48]
    sp = r3
    r3 = [r2+52]
    rets = r3
    rts
