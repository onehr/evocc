/* The caller for long long, pointer and __int128 placement. It prints
 * one line per check and returns 0 only when every check passes. */
#include <stdio.h>

#include "wide.h"

static int failed;
static char buffer[3 * OFFSET];

static void report(const char *name, unsigned long diff)
{
    if (diff == 0) {
        printf("%s ok\n", name);
    } else {
        printf("%s FAIL %#lx\n", name, diff);
        failed = 1;
    }
}

unsigned long drv_longlong(long long a, unsigned long long b)
{
    return CHECK_LONGLONG(a, b);
}

unsigned long drv_pair(unsigned __int128 x, __int128 y)
{
    return CHECK_PAIR(x, y);
}

unsigned long drv_odd(long a, unsigned __int128 x, long b)
{
    return CHECK_ODD(a, x, b);
}

unsigned long drv_split(long r0, long r1, long r2, long r3, long r4, long r5, long r6,
                        unsigned __int128 x, long after)
{
    return CHECK_SPLIT(r0, r1, r2, r3, r4, r5, r6, x, after);
}

unsigned long drv_stack(long r0, long r1, long r2, long r3, long r4, long r5, long r6, long r7,
                        long s, unsigned __int128 x)
{
    return CHECK_STACK(r0, r1, r2, r3, r4, r5, r6, r7, s, x);
}

unsigned __int128 drv_swap(unsigned __int128 x)
{
    return (x << 64) | (x >> 64);
}

__int128 drv_negate(__int128 y)
{
    return -y;
}

unsigned long drv_pointers(char *base, char *p, void *null, long r3, long r4, long r5, long r6,
                           long r7, char *q)
{
    return CHECK_POINTERS(base, p, null, q);
}

int main(void)
{
    report("wide.longlong", wide_longlong(LL_MIN, ULL_MAX));
    report("wide.pair", wide_pair(X, Y));
    report("wide.odd", wide_odd(LEAD, X, AFTER));
    report("wide.split", wide_split(1, 2, 3, 4, 5, 6, 7, X, AFTER));
    report("wide.stack", wide_stack(1, 2, 3, 4, 5, 6, 7, 8, LEAD, X));
    report("wide.results", CHECK_RESULTS(wide_));
    report("wide.pointers",
           wide_pointers(buffer, buffer + OFFSET, (void *)0, 3, 4, 5, 6, 7, buffer + 2 * OFFSET) |
           DIFF(wide_advance(buffer, OFFSET), buffer + OFFSET, 3));
    report("wide.back.longlong", wide_back_longlong());
    report("wide.back.pair", wide_back_pair());
    report("wide.back.odd", wide_back_odd());
    report("wide.back.split", wide_back_split());
    report("wide.back.stack", wide_back_stack());
    report("wide.back.results", wide_back_results());
    report("wide.back.pointers", wide_back_pointers(buffer));
    return failed;
}
