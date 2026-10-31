/* The caller for argument positions. It prints one line per check and
 * returns 0 only when every check passes. */
#include <stdio.h>

#include "args.h"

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

unsigned long drv_regs8(long a0, long a1, long a2, long a3, long a4, long a5, long a6, long a7)
{
    return CHECK8(a0, a1, a2, a3, a4, a5, a6, a7);
}

unsigned long drv_stack16(long a0, long a1, long a2, long a3, long a4, long a5, long a6, long a7,
                          long a8, long a9, long a10, long a11, long a12, long a13, long a14,
                          long a15)
{
    return CHECK16(a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15);
}

int main(void)
{
    report("args.regs8", args_regs8(A0, A1, A2, A3, A4, A5, A6, A7));
    report("args.stack9", args_stack9(A0, A1, A2, A3, A4, A5, A6, A7, A8));
    report("args.stack16",
           args_stack16(A0, A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14, A15));
    report("args.last16",
           DIFF(args_last16(A0, A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14, A15),
                A15, 0));
    report("args.rotate8", args_rotate8(A1, A2, A3, A4, A5, A6, A7, A0));
    report("args.forward16",
           args_forward16(A0, A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11, A12, A13, A14, A15));
    report("args.back.regs8", args_back_regs8());
    report("args.back.stack16", args_back_stack16());
    return failed;
}
