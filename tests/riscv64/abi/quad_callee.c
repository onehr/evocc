/* The unit under test for long double. EvoCC compiles it. It receives the calls
 * of the driver as qd_ functions and calls the driver's drv_ functions back.
 * It includes no system header. */
#include "quad.h"

unsigned long qd_two(long double a, long double b)
{
    return DIFF(a, Q0, 0) | DIFF(b, Q1, 1);
}

unsigned long qd_five(long double a, long double b, long double c, long double d, long double e)
{
    return DIFF(a, Q0, 0) | DIFF(b, Q1, 1) | DIFF(c, Q2, 2) | DIFF(d, Q3, 3) | DIFF(e, Q4, 4);
}

/* The long double splits between a7 and the first stack slot. */
unsigned long qd_after7(long l0, long l1, long l2, long l3, long l4, long l5, long l6, long double q,
                       long after)
{
    return DIFF(l0 + l1 + l2 + l3 + l4 + l5 + l6, 28L, 0) | DIFF(q, Q5, 1) | DIFF(after, 99L, 2);
}

/* a0 to a7 are full, so the long double starts at a 16-byte-aligned stack slot. */
unsigned long qd_after8(long l0, long l1, long l2, long l3, long l4, long l5, long l6, long l7,
                       long double q, long after)
{
    return DIFF(l0 + l1 + l2 + l3 + l4 + l5 + l6 + l7, 36L, 0) | DIFF(q, Q5, 1) | DIFF(after, 99L, 2);
}

long double qd_ret(long double x)
{
    return x * 2.0L + 0.25L;
}

unsigned long qd_arith(long double a, long double b)
{
    return DIFF(a + b, 4.0L, 0) | DIFF(a - b, 1.0L, 1) | DIFF(a * b, 3.75L, 2) | DIFF((a * 4.0L) / 4.0L, a, 3) |
           DIFF(-a, -2.5L, 4) | DIFF(a / 0.5L, 5.0L, 5);
}

unsigned long qd_compare(long double a, long double b)
{
    return DIFF(a < b, 1, 0) | DIFF(a <= b, 1, 1) | DIFF(a > b, 0, 2) | DIFF(a >= b, 0, 3) |
           DIFF(a == b, 0, 4) | DIFF(a != b, 1, 5) | DIFF(a == a, 1, 6) | DIFF(b < a, 0, 7);
}

unsigned long qd_convert(long double q, double d, float f, int i, long l, unsigned long ul)
{
    return DIFF((double)q, 3.125, 0) | DIFF((float)q, 3.125f, 1) | DIFF((long double)d, 1.5L, 2) |
           DIFF((long double)f, -2.25L, 3) | DIFF((long double)i, -7.0L, 4) |
           DIFF((long double)l, -9007199254740993.0L, 5) | DIFF((long double)ul, 18446744073709551615.0L, 6) |
           DIFF((int)q, 3, 7) | DIFF((long)q, 3L, 8) | DIFF((unsigned long)q, 3ul, 9);
}

unsigned long qd_record(QS s, QS2 t)
{
    return DIFF(s.x, Q2, 0) | DIFF(t.a, Q3, 1) | DIFF(t.b, Q4, 2);
}

QS qd_ret_record(long double x)
{
    QS s = { x + 1.0L };
    return s;
}

QS2 qd_ret_record2(long double x)
{
    QS2 s = { x + 1.0L, x + 2.0L };
    return s;
}

/* Anonymous long doubles: an even register pair, or a 16-byte-aligned stack slot. */
unsigned long qd_va(int n, ...)
{
    va_list ap;
    va_start(ap, n);
    unsigned long mask = 0;
    for (int i = 0; i < n; i++)
        mask |= DIFF(va_arg(ap, long double), Q0 + (long double)i, i);
    va_end(ap);
    return mask;
}

/* Two long doubles live across a call to code that uses the floating-point registers. */
unsigned long qd_across(long double a, long double b)
{
    long double c = a + b;
    double t = drv_clobber(1.0);
    return DIFF(c, 4.0L, 0) | DIFF(t, 5.0, 1) | DIFF(a, Q0, 2) | DIFF(b, 2.5L, 3);
}

unsigned long back_two(void) { return drv_two(Q0, Q1); }
unsigned long back_five(void) { return drv_five(Q0, Q1, Q2, Q3, Q4); }
unsigned long back_after7(void) { return drv_after7(1, 2, 3, 4, 5, 6, 7, Q5, 99L); }
unsigned long back_after8(void) { return drv_after8(1, 2, 3, 4, 5, 6, 7, 8, Q5, 99L); }
unsigned long back_ret(void) { return DIFF(drv_ret(Q0), 3.25L, 0); }
unsigned long back_arith(void) { return drv_arith(2.5L, 1.5L); }
unsigned long back_compare(void) { return drv_compare(1.5L, 2.5L); }
unsigned long back_convert(void) { return drv_convert(3.125L, 1.5, -2.25f, -7, -9007199254740993L, 18446744073709551615ul); }
unsigned long back_record(void)
{
    QS s = { Q2 };
    QS2 t = { Q3, Q4 };
    return drv_record(s, t);
}
unsigned long back_ret_record(void)
{
    QS s = drv_ret_record(1.5L);
    QS2 t = drv_ret_record2(1.5L);
    return DIFF(s.x, 2.5L, 0) | DIFF(t.a, 2.5L, 1) | DIFF(t.b, 3.5L, 2);
}
unsigned long back_va(void)
{
    return drv_va(9, Q0, Q0 + 1.0L, Q0 + 2.0L, Q0 + 3.0L, Q0 + 4.0L, Q0 + 5.0L, Q0 + 6.0L, Q0 + 7.0L, Q0 + 8.0L);
}
