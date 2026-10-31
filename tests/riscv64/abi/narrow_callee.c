/* The unit under test for narrow integer extension. It includes no
 * system header, so a compiler without a RISC-V sysroot can build it. */
#include "narrow.h"

unsigned long narrow_regs(_Bool b, signed char sc, unsigned char uc, char c, short s,
                          unsigned short us, int i, unsigned int u)
{
    return CHECK(b, sc, uc, c, s, us, i, u);
}

/* Eight long arguments fill a0 to a7, so the narrow values take stack
 * slots. */
unsigned long narrow_stack(long r0, long r1, long r2, long r3, long r4, long r5, long r6, long r7,
                           _Bool b, signed char sc, unsigned char uc, char c, short s,
                           unsigned short us, int i, unsigned int u)
{
    return CHECK(b, sc, uc, c, s, us, i, u);
}

/* The values arrive in registers and leave in stack slots, so the callee
 * must extend each one again for its own call. */
unsigned long narrow_forward(_Bool b, signed char sc, unsigned char uc, char c, short s,
                             unsigned short us, int i, unsigned int u)
{
    return drv_narrow_stack(0, 1, 2, 3, 4, 5, 6, 7, b, sc, uc, c, s, us, i, u);
}

unsigned long narrow_back_regs(void)
{
    return drv_narrow_regs(N_BOOL, N_SCHAR, N_UCHAR, N_CHAR, N_SHORT, N_USHORT, N_INT, N_UINT);
}

unsigned long narrow_back_stack(void)
{
    return drv_narrow_stack(0, 1, 2, 3, 4, 5, 6, 7, N_BOOL, N_SCHAR, N_UCHAR, N_CHAR, N_SHORT,
                            N_USHORT, N_INT, N_UINT);
}

unsigned long narrow_back_results(void)
{
    return RESULTS(drv_ret_);
}

_Bool narrow_ret_bool(long x)
{
    return x;
}

signed char narrow_ret_schar(long x)
{
    return x;
}

unsigned char narrow_ret_uchar(unsigned long x)
{
    return x;
}

char narrow_ret_char(unsigned long x)
{
    return x;
}

short narrow_ret_short(long x)
{
    return x;
}

unsigned short narrow_ret_ushort(unsigned long x)
{
    return x;
}

int narrow_ret_int(long x)
{
    return x;
}

unsigned int narrow_ret_uint(unsigned long x)
{
    return x;
}
