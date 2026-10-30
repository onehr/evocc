/* The unit under test for callee-saved registers. It includes no system
 * header, so a compiler without a RISC-V sysroot can build it. */
#include "saved.h"

unsigned long saved_value(unsigned long i)
{
    return SAVED(i);
}

/* The driver passes SAVED(0) to SAVED(7) and keeps its own values in
 * callee-saved registers. Sixteen values stay live across a call into the
 * driver, more than the caller-saved registers can hold, so this function
 * must keep some in s1 to s11 and restore those before it returns. */
unsigned long saved_pressure(unsigned long a, unsigned long b, unsigned long c, unsigned long d,
                             unsigned long e, unsigned long f, unsigned long g, unsigned long h)
{
    unsigned long t0 = MIX(a, 0), t1 = MIX(b, 1), t2 = MIX(c, 2), t3 = MIX(d, 3);
    unsigned long t4 = MIX(e, 4), t5 = MIX(f, 5), t6 = MIX(g, 6), t7 = MIX(h, 7);
    unsigned long u0 = MIX(t0, 8), u1 = MIX(t1, 9), u2 = MIX(t2, 10), u3 = MIX(t3, 11);
    unsigned long u4 = MIX(t4, 12), u5 = MIX(t5, 13), u6 = MIX(t6, 14), u7 = MIX(t7, 15);
    unsigned long r = drv_clobber(u0, u1, u2, u3, u4, u5, u6, u7);

    return DIFF(t0, T(0), 0) | DIFF(t1, T(1), 1) | DIFF(t2, T(2), 2) | DIFF(t3, T(3), 3) |
           DIFF(t4, T(4), 4) | DIFF(t5, T(5), 5) | DIFF(t6, T(6), 6) | DIFF(t7, T(7), 7) |
           DIFF(u0, U(0), 8) | DIFF(u1, U(1), 9) | DIFF(u2, U(2), 10) | DIFF(u3, U(3), 11) |
           DIFF(u4, U(4), 12) | DIFF(u5, U(5), 13) | DIFF(u6, U(6), 14) | DIFF(u7, U(7), 15) |
           DIFF(r, CLOBBER(U(0), U(1), U(2), U(3), U(4), U(5), U(6), U(7)), 16);
}

/* Fourteen values from the driver stay live across later calls into the
 * driver. drv_clobber calls libc, which overwrites caller-saved
 * registers, so each value must live in a callee-saved register or in
 * this function's frame. */
unsigned long saved_hold(void)
{
    unsigned long v0 = drv_value(0), v1 = drv_value(1), v2 = drv_value(2), v3 = drv_value(3);
    unsigned long v4 = drv_value(4), v5 = drv_value(5), v6 = drv_value(6), v7 = drv_value(7);
    unsigned long v8 = drv_value(8), v9 = drv_value(9), v10 = drv_value(10);
    unsigned long v11 = drv_value(11), v12 = drv_value(12), v13 = drv_value(13);
    unsigned long r = drv_clobber(v0, v1, v2, v3, v4, v5, v6, v7);

    return DIFF(v0, SAVED(0), 0) | DIFF(v1, SAVED(1), 1) | DIFF(v2, SAVED(2), 2) |
           DIFF(v3, SAVED(3), 3) | DIFF(v4, SAVED(4), 4) | DIFF(v5, SAVED(5), 5) |
           DIFF(v6, SAVED(6), 6) | DIFF(v7, SAVED(7), 7) | DIFF(v8, SAVED(8), 8) |
           DIFF(v9, SAVED(9), 9) | DIFF(v10, SAVED(10), 10) | DIFF(v11, SAVED(11), 11) |
           DIFF(v12, SAVED(12), 12) | DIFF(v13, SAVED(13), 13) |
           DIFF(r, CLOBBER(SAVED(0), SAVED(1), SAVED(2), SAVED(3), SAVED(4), SAVED(5), SAVED(6),
                           SAVED(7)), 14);
}
