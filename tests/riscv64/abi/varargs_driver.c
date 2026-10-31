/* The caller for variadic arguments. GCC compiles it. It prints one line per
 * check and returns 0 only when every check passes. */
#include <stdio.h>

#include "varargs.h"

#define PREFIX drv_
#include "varargs_checks.inc"
#undef PREFIX
#undef NAME
#undef CAT
#undef CAT2

#define PREFIX vf_
#include "varargs_decl.inc"
#undef PREFIX
#undef NAME
#undef CAT
#undef CAT2

#define CALLER_PREFIX fwd_
#define CALLEE_PREFIX vf_
#include "varargs_calls.inc"
#undef CALLER_PREFIX
#undef CALLEE_PREFIX
#undef CALLER
#undef CALLEE
#undef CAT
#undef CAT2

#define CALLER_PREFIX own_
#define CALLEE_PREFIX drv_
#include "varargs_calls.inc"

#define EACH(X) \
    X(longs) X(longs_few) X(doubles) X(mixed) X(named1) X(named2) \
    X(named3) X(named4) X(named5) X(named6) X(named7) X(named8) \
    X(named9) X(forward) X(twice) X(aligned)
#define BACK_DECL(name) unsigned long back_##name(void);
EACH(BACK_DECL)
unsigned long back_libc(void);

static int failed;

static void report(const char *name, const char *side, unsigned long diff)
{
    if (diff == 0) {
        printf("varargs.%s.%s ok\n", side, name);
    } else {
        printf("varargs.%s.%s FAIL %#lx\n", side, name, diff);
        failed = 1;
    }
}

int main(void)
{
#define RUN(name) \
    report(#name, "gcc-to-gcc", own_##name()); \
    report(#name, "gcc-to-evocc", fwd_##name()); \
    report(#name, "evocc-to-gcc", back_##name());
    EACH(RUN)
    report("libc", "evocc-to-libc", back_libc());
    return failed;
}
