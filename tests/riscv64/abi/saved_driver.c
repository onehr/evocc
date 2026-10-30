/* The caller for callee-saved registers. It prints one line per check
 * and returns 0 only when every check passes. */
#include <stdio.h>

#include "saved.h"

static int failed;

static void report(const char *name, unsigned long diff)
{
    if (diff == 0) {
        printf("%s ok\n", name);
    } else {
        printf("%s FAIL %#lx\n", name, diff);
        failed = 1;
    }
}

unsigned long drv_value(unsigned long i)
{
    return SAVED(i);
}

/* A formatted round trip through libc overwrites many caller-saved
 * registers before this function returns CLOBBER(a, ..., h). */
unsigned long drv_clobber(unsigned long a, unsigned long b, unsigned long c, unsigned long d,
                          unsigned long e, unsigned long f, unsigned long g, unsigned long h)
{
    char text[32];
    unsigned long value = 0;

    snprintf(text, sizeof text, "%lx", CLOBBER(a, b, c, d, e, f, g, h));
    if (sscanf(text, "%lx", &value) != 1)
        return 0;
    return value;
}

/* Fourteen values from the callee unit stay live across later calls into
 * it, more than the caller-saved registers can hold. */
int main(void)
{
    unsigned long v0 = saved_value(0), v1 = saved_value(1), v2 = saved_value(2);
    unsigned long v3 = saved_value(3), v4 = saved_value(4), v5 = saved_value(5);
    unsigned long v6 = saved_value(6), v7 = saved_value(7), v8 = saved_value(8);
    unsigned long v9 = saved_value(9), v10 = saved_value(10), v11 = saved_value(11);
    unsigned long v12 = saved_value(12), v13 = saved_value(13);
    unsigned long pressure = saved_pressure(v0, v1, v2, v3, v4, v5, v6, v7);
    unsigned long kept = DIFF(v0, SAVED(0), 0) | DIFF(v1, SAVED(1), 1) | DIFF(v2, SAVED(2), 2) |
                         DIFF(v3, SAVED(3), 3) | DIFF(v4, SAVED(4), 4) | DIFF(v5, SAVED(5), 5) |
                         DIFF(v6, SAVED(6), 6) | DIFF(v7, SAVED(7), 7) | DIFF(v8, SAVED(8), 8) |
                         DIFF(v9, SAVED(9), 9) | DIFF(v10, SAVED(10), 10) |
                         DIFF(v11, SAVED(11), 11) | DIFF(v12, SAVED(12), 12) |
                         DIFF(v13, SAVED(13), 13);

    report("saved.pressure", pressure);
    report("saved.driver", kept);
    report("saved.hold", saved_hold());
    return failed;
}
