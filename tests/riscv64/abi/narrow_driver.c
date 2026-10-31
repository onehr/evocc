/* The caller for narrow integer extension. It prints one line per check
 * and returns 0 only when every check passes. */
#include <stdio.h>

#include "narrow.h"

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

unsigned long drv_narrow_regs(_Bool b, signed char sc, unsigned char uc, char c, short s,
                              unsigned short us, int i, unsigned int u)
{
    return CHECK(b, sc, uc, c, s, us, i, u);
}

unsigned long drv_narrow_stack(long r0, long r1, long r2, long r3, long r4, long r5, long r6,
                               long r7, _Bool b, signed char sc, unsigned char uc, char c,
                               short s, unsigned short us, int i, unsigned int u)
{
    return CHECK(b, sc, uc, c, s, us, i, u);
}

_Bool drv_ret_bool(long x)
{
    return x;
}

signed char drv_ret_schar(long x)
{
    return x;
}

unsigned char drv_ret_uchar(unsigned long x)
{
    return x;
}

char drv_ret_char(unsigned long x)
{
    return x;
}

short drv_ret_short(long x)
{
    return x;
}

unsigned short drv_ret_ushort(unsigned long x)
{
    return x;
}

int drv_ret_int(long x)
{
    return x;
}

unsigned int drv_ret_uint(unsigned long x)
{
    return x;
}

int main(void)
{
    report("narrow.regs",
           narrow_regs(N_BOOL, N_SCHAR, N_UCHAR, N_CHAR, N_SHORT, N_USHORT, N_INT, N_UINT));
    report("narrow.stack", narrow_stack(0, 1, 2, 3, 4, 5, 6, 7, N_BOOL, N_SCHAR, N_UCHAR, N_CHAR,
                                        N_SHORT, N_USHORT, N_INT, N_UINT));
    report("narrow.results", RESULTS(narrow_ret_));
    report("narrow.forward",
           narrow_forward(N_BOOL, N_SCHAR, N_UCHAR, N_CHAR, N_SHORT, N_USHORT, N_INT, N_UINT));
    report("narrow.back.regs", narrow_back_regs());
    report("narrow.back.stack", narrow_back_stack());
    report("narrow.back.results", narrow_back_results());
    return failed;
}
