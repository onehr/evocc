/* The unit under test for variadic arguments. EvoCC compiles it. It receives
 * the calls of the driver as vf_ functions and calls the driver's drv_
 * functions and the C library back. It includes no system header. */
#include "varargs.h"

#define PREFIX vf_
#include "varargs_checks.inc"
#undef PREFIX
#undef NAME
#undef CAT
#undef CAT2

#define PREFIX drv_
#include "varargs_decl.inc"
#undef PREFIX
#undef NAME
#undef CAT
#undef CAT2

#define CALLER_PREFIX back_
#define CALLEE_PREFIX drv_
#include "varargs_calls.inc"

int snprintf(char *, unsigned long, const char *, ...);

/* A double and a long double-free list through the C library's own variadic
 * function: the double travels in an integer register. */
unsigned long back_libc(void)
{
    char buf[64];
    int n = snprintf(buf, sizeof buf, "%d %ld %.2f %s %c", 7, 8L, 2.5, "x", 'y');
    const char *want = "7 8 2.50 x y";
    unsigned long mask = DIFF(n, 12, 0);
    for (int i = 0; i < 12; i++)
        mask |= DIFF(buf[i], want[i], 1 + i % 8);
    return mask;
}
