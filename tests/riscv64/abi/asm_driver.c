/* The caller for inline assembly. GCC compiles it. It prints one line per
 * check and returns 0 only when every check passes. */
#include <stdio.h>

#include "asm.h"

static int failed;

static void report(const char *name, int ok)
{
    printf("asm.%s %s\n", name, ok ? "ok" : "FAIL");
    if (!ok) {
        failed = 1;
    }
}

int main(void)
{
    long second = 0, cell = 0;
    report("add", as_add(40, 2) == 42 && as_add(-5, 3) == -2);
    report("increment", as_increment(41) == 42);
    report("immediate", as_immediate(-58) == 42);
    report("tied", as_tied(5) == 40);
    report("early", as_early(30, 12) == 42);
    report("pair", as_pair(50, 8, &second) == 58 && second == 42);
    as_store(&cell, 0x123456789L);
    report("store", cell == 0x123456789L);
    report("load", as_load(&cell) == 0x123456789L);
    report("fence", as_fence_order(&cell, 41) == 42);
    report("narrow", as_narrow(2000000000, 2000000000) == -294967296);
    return failed;
}
