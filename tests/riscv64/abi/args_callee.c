/* The unit under test for argument positions. It includes no system
 * header, so a compiler without a RISC-V sysroot can build it. It
 * receives calls from the driver and calls back into the driver. */
#include "args.h"

unsigned long args_regs8(long a0, long a1, long a2, long a3, long a4, long a5, long a6, long a7)
{
    return CHECK8(a0, a1, a2, a3, a4, a5, a6, a7);
}

/* The ninth argument takes the first stack slot. */
unsigned long args_stack9(long a0, long a1, long a2, long a3, long a4, long a5, long a6, long a7,
                          long a8)
{
    return CHECK8(a0, a1, a2, a3, a4, a5, a6, a7) | DIFF(a8, A8, 8);
}

unsigned long args_stack16(long a0, long a1, long a2, long a3, long a4, long a5, long a6, long a7,
                           long a8, long a9, long a10, long a11, long a12, long a13, long a14,
                           long a15)
{
    return CHECK16(a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15);
}

/* The result in a0 comes from the last stack slot. */
long args_last16(long a0, long a1, long a2, long a3, long a4, long a5, long a6, long a7,
                 long a8, long a9, long a10, long a11, long a12, long a13, long a14, long a15)
{
    return a15;
}

/* Every value moves one register up for the next call: a7 to a0, a0 to
 * a1 and so on, a cycle through all eight argument registers. */
unsigned long args_rotate8(long b1, long b2, long b3, long b4, long b5, long b6, long b7, long b0)
{
    return drv_regs8(b0, b1, b2, b3, b4, b5, b6, b7);
}

/* Incoming stack arguments become outgoing stack arguments. */
unsigned long args_forward16(long a0, long a1, long a2, long a3, long a4, long a5, long a6,
                             long a7, long a8, long a9, long a10, long a11, long a12, long a13,
                             long a14, long a15)
{
    return drv_stack16(a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15);
}

unsigned long args_back_regs8(void)
{
    return drv_regs8(A0, A1, A2, A3, A4, A5, A6, A7);
}

unsigned long args_back_stack16(void)
{
    return drv_stack16(A0, A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14, A15);
}
