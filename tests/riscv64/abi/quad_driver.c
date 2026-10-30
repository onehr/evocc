/* The caller for long double. GCC compiles it. It prints one line per check and
 * returns 0 only when every check passes. */
#include <stdio.h>

#include "quad.h"

unsigned long drv_two(long double a, long double b)
{
    return DIFF(a, Q0, 0) | DIFF(b, Q1, 1);
}

unsigned long drv_five(long double a, long double b, long double c, long double d, long double e)
{
    return DIFF(a, Q0, 0) | DIFF(b, Q1, 1) | DIFF(c, Q2, 2) | DIFF(d, Q3, 3) | DIFF(e, Q4, 4);
}

/* The long double splits between a7 and the first stack slot. */
unsigned long drv_after7(long l0, long l1, long l2, long l3, long l4, long l5, long l6, long double q,
                       long after)
{
    return DIFF(l0 + l1 + l2 + l3 + l4 + l5 + l6, 28L, 0) | DIFF(q, Q5, 1) | DIFF(after, 99L, 2);
}

/* a0 to a7 are full, so the long double starts at a 16-byte-aligned stack slot. */
unsigned long drv_after8(long l0, long l1, long l2, long l3, long l4, long l5, long l6, long l7,
                       long double q, long after)
{
    return DIFF(l0 + l1 + l2 + l3 + l4 + l5 + l6 + l7, 36L, 0) | DIFF(q, Q5, 1) | DIFF(after, 99L, 2);
}

long double drv_ret(long double x)
{
    return x * 2.0L + 0.25L;
}

unsigned long drv_arith(long double a, long double b)
{
    return DIFF(a + b, 4.0L, 0) | DIFF(a - b, 1.0L, 1) | DIFF(a * b, 3.75L, 2) | DIFF((a * 4.0L) / 4.0L, a, 3) |
           DIFF(-a, -2.5L, 4) | DIFF(a / 0.5L, 5.0L, 5);
}

unsigned long drv_compare(long double a, long double b)
{
    return DIFF(a < b, 1, 0) | DIFF(a <= b, 1, 1) | DIFF(a > b, 0, 2) | DIFF(a >= b, 0, 3) |
           DIFF(a == b, 0, 4) | DIFF(a != b, 1, 5) | DIFF(a == a, 1, 6) | DIFF(b < a, 0, 7);
}

unsigned long drv_convert(long double q, double d, float f, int i, long l, unsigned long ul)
{
    return DIFF((double)q, 3.125, 0) | DIFF((float)q, 3.125f, 1) | DIFF((long double)d, 1.5L, 2) |
           DIFF((long double)f, -2.25L, 3) | DIFF((long double)i, -7.0L, 4) |
           DIFF((long double)l, -9007199254740993.0L, 5) | DIFF((long double)ul, 18446744073709551615.0L, 6) |
           DIFF((int)q, 3, 7) | DIFF((long)q, 3L, 8) | DIFF((unsigned long)q, 3ul, 9);
}

unsigned long drv_record(QS s, QS2 t)
{
    return DIFF(s.x, Q2, 0) | DIFF(t.a, Q3, 1) | DIFF(t.b, Q4, 2);
}

QS drv_ret_record(long double x)
{
    QS s = { x + 1.0L };
    return s;
}

QS2 drv_ret_record2(long double x)
{
    QS2 s = { x + 1.0L, x + 2.0L };
    return s;
}

/* Anonymous long doubles: an even register pair, or a 16-byte-aligned stack slot. */
unsigned long drv_va(int n, ...)
{
    va_list ap;
    va_start(ap, n);
    unsigned long mask = 0;
    for (int i = 0; i < n; i++)
        mask |= DIFF(va_arg(ap, long double), Q0 + (long double)i, i);
    va_end(ap);
    return mask;
}

/* Uses many floating-point registers; the answer is its argument plus four. */
double drv_clobber(double x)
{
    volatile double a = x, b = x + 1, c = x + 2, d = x + 3, e = x + 4, f = x + 5, g = x + 6, h = x + 7;
    return (a + b + c + d + e + f + g + h) / 8.0 + 0.5;
}

unsigned long back_two(void);
unsigned long back_five(void);
unsigned long back_after7(void);
unsigned long back_after8(void);
unsigned long back_ret(void);
unsigned long back_arith(void);
unsigned long back_compare(void);
unsigned long back_convert(void);
unsigned long back_record(void);
unsigned long back_ret_record(void);
unsigned long back_va(void);

static int failed;

static void report(const char *name, const char *side, unsigned long diff)
{
    if (diff == 0) {
        printf("quad.%s.%s ok\n", side, name);
    } else {
        printf("quad.%s.%s FAIL %#lx\n", side, name, diff);
        failed = 1;
    }
}

int main(void)
{
    QS s = { Q2 };
    QS2 t = { Q3, Q4 };
    long double r;
    report("two", "gcc-to-gcc", drv_two(Q0, Q1));
    report("two", "gcc-to-evocc", qd_two(Q0, Q1));
    report("two", "evocc-to-gcc", back_two());
    report("five", "gcc-to-gcc", drv_five(Q0, Q1, Q2, Q3, Q4));
    report("five", "gcc-to-evocc", qd_five(Q0, Q1, Q2, Q3, Q4));
    report("five", "evocc-to-gcc", back_five());
    report("after7", "gcc-to-gcc", drv_after7(1, 2, 3, 4, 5, 6, 7, Q5, 99L));
    report("after7", "gcc-to-evocc", qd_after7(1, 2, 3, 4, 5, 6, 7, Q5, 99L));
    report("after7", "evocc-to-gcc", back_after7());
    report("after8", "gcc-to-gcc", drv_after8(1, 2, 3, 4, 5, 6, 7, 8, Q5, 99L));
    report("after8", "gcc-to-evocc", qd_after8(1, 2, 3, 4, 5, 6, 7, 8, Q5, 99L));
    report("after8", "evocc-to-gcc", back_after8());
    r = drv_ret(Q0);
    report("ret", "gcc-to-gcc", DIFF(r, 3.25L, 0));
    r = qd_ret(Q0);
    report("ret", "gcc-to-evocc", DIFF(r, 3.25L, 0));
    report("ret", "evocc-to-gcc", back_ret());
    report("arith", "gcc-to-gcc", drv_arith(2.5L, 1.5L));
    report("arith", "gcc-to-evocc", qd_arith(2.5L, 1.5L));
    report("arith", "evocc-to-gcc", back_arith());
    report("compare", "gcc-to-gcc", drv_compare(1.5L, 2.5L));
    report("compare", "gcc-to-evocc", qd_compare(1.5L, 2.5L));
    report("compare", "evocc-to-gcc", back_compare());
    report("convert", "gcc-to-gcc", drv_convert(3.125L, 1.5, -2.25f, -7, -9007199254740993L, 18446744073709551615ul));
    report("convert", "gcc-to-evocc", qd_convert(3.125L, 1.5, -2.25f, -7, -9007199254740993L, 18446744073709551615ul));
    report("convert", "evocc-to-gcc", back_convert());
    report("record", "gcc-to-gcc", drv_record(s, t));
    report("record", "gcc-to-evocc", qd_record(s, t));
    report("record", "evocc-to-gcc", back_record());
    {
        QS a = drv_ret_record(1.5L);
        QS2 b = drv_ret_record2(1.5L);
        report("ret_record", "gcc-to-gcc", DIFF(a.x, 2.5L, 0) | DIFF(b.a, 2.5L, 1) | DIFF(b.b, 3.5L, 2));
        a = qd_ret_record(1.5L);
        b = qd_ret_record2(1.5L);
        report("ret_record", "gcc-to-evocc", DIFF(a.x, 2.5L, 0) | DIFF(b.a, 2.5L, 1) | DIFF(b.b, 3.5L, 2));
    }
    report("ret_record", "evocc-to-gcc", back_ret_record());
    report("va", "gcc-to-gcc", drv_va(9, Q0, Q0 + 1.0L, Q0 + 2.0L, Q0 + 3.0L, Q0 + 4.0L, Q0 + 5.0L, Q0 + 6.0L, Q0 + 7.0L, Q0 + 8.0L));
    report("va", "gcc-to-evocc", qd_va(9, Q0, Q0 + 1.0L, Q0 + 2.0L, Q0 + 3.0L, Q0 + 4.0L, Q0 + 5.0L, Q0 + 6.0L, Q0 + 7.0L, Q0 + 8.0L));
    report("va", "evocc-to-gcc", back_va());
    report("across", "gcc-to-evocc", qd_across(1.5L, 2.5L));
    return failed;
}
