/* The caller for records. GCC compiles it. It prints one line per check and
 * returns 0 only when every check passes. */
#include <stdio.h>

#include "records.h"

#define PREFIX drv_
#include "records_checks.inc"
#undef PREFIX
#undef NAME
#undef CAT
#undef CAT2

#define PREFIX rec_
#include "records_decl.inc"
#undef PREFIX
#undef NAME
#undef CAT
#undef CAT2

#define CALLER_PREFIX fwd_
#define CALLEE_PREFIX rec_
#include "records_calls.inc"
#undef CALLER_PREFIX
#undef CALLEE_PREFIX
#undef CALLER
#undef CALLEE
#undef CAT
#undef CAT2

#define CALLER_PREFIX own_
#define CALLEE_PREFIX drv_
#include "records_calls.inc"

#define BACK_DECL(name) unsigned long back_##name(void);
#define EACH(X) \
    X(small) X(aligned) X(odd_aligned) X(big) X(split7) X(split7_aligned) X(stack8) \
    X(stack8_aligned) X(stack_big) X(mixed) X(mutate) X(results) X(results_keyed) \
    X(results_stack) X(echo) X(indirect)
EACH(BACK_DECL)

static int failed;

static void report(const char *name, const char *side, unsigned long diff)
{
    if (diff == 0) {
        printf("records.%s.%s ok\n", side, name);
    } else {
        printf("records.%s.%s FAIL %#lx\n", side, name, diff);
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
    return failed;
}
