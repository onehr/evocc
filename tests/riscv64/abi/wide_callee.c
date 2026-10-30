/* The unit under test for long long, pointer and __int128 placement. It
 * includes no system header and never dereferences a pointer. */
#include "wide.h"

unsigned long wide_longlong(long long a, unsigned long long b)
{
    return CHECK_LONGLONG(a, b);
}

unsigned long wide_pair(unsigned __int128 x, __int128 y)
{
    return CHECK_PAIR(x, y);
}

unsigned long wide_odd(long a, unsigned __int128 x, long b)
{
    return CHECK_ODD(a, x, b);
}

unsigned long wide_split(long r0, long r1, long r2, long r3, long r4, long r5, long r6,
                         unsigned __int128 x, long after)
{
    return CHECK_SPLIT(r0, r1, r2, r3, r4, r5, r6, x, after);
}

unsigned long wide_stack(long r0, long r1, long r2, long r3, long r4, long r5, long r6, long r7,
                         long s, unsigned __int128 x)
{
    return CHECK_STACK(r0, r1, r2, r3, r4, r5, r6, r7, s, x);
}

/* The halves trade places between a0 and a1. */
unsigned __int128 wide_swap(unsigned __int128 x)
{
    return (x << 64) | (x >> 64);
}

__int128 wide_negate(__int128 y)
{
    return -y;
}

char *wide_advance(char *p, long n)
{
    return p + n;
}

unsigned long wide_pointers(char *base, char *p, void *null, long r3, long r4, long r5, long r6,
                            long r7, char *q)
{
    return CHECK_POINTERS(base, p, null, q);
}

unsigned long wide_back_longlong(void)
{
    return drv_longlong(LL_MIN, ULL_MAX);
}

unsigned long wide_back_pair(void)
{
    return drv_pair(X, Y);
}

unsigned long wide_back_odd(void)
{
    return drv_odd(LEAD, X, AFTER);
}

unsigned long wide_back_split(void)
{
    return drv_split(1, 2, 3, 4, 5, 6, 7, X, AFTER);
}

unsigned long wide_back_stack(void)
{
    return drv_stack(1, 2, 3, 4, 5, 6, 7, 8, LEAD, X);
}

unsigned long wide_back_results(void)
{
    return CHECK_RESULTS(drv_);
}

/* base points into the driver's buffer; the offsets stay inside it. */
unsigned long wide_back_pointers(char *base)
{
    return drv_pointers(base, base + OFFSET, (void *)0, 3, 4, 5, 6, 7, base + 2 * OFFSET);
}
