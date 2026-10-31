/* The caller for mixed records. GCC compiles it. It prints one line per check and
 * returns 0 only when every check passes. */
#include <stdio.h>

#include "mixed.h"

#define PREFIX drv_
#include "mixed_checks.inc"
#undef PREFIX
#undef NAME
#undef CAT
#undef CAT2

#define PREFIX mx_
#include "mixed_decl.inc"
#undef PREFIX
#undef NAME
#undef CAT
#undef CAT2

#define CALLER_PREFIX fwd_
#define CALLEE_PREFIX mx_
#include "mixed_calls.inc"
#undef CALLER_PREFIX
#undef CALLEE_PREFIX
#undef CALLER
#undef CALLEE
#undef CAT
#undef CAT2

#define CALLER_PREFIX own_
#define CALLEE_PREFIX drv_
#include "mixed_calls.inc"

#define EACH(X) \
    X(pairs) X(floats) X(pieces) X(ret_bf) X(ret_al) X(hetero) X(integer) X(small) X(int_full) \
    X(int_full_ff) X(int_seven) X(fp_full) X(fp_seven) X(fp_full_single) X(ret_dl) \
    X(ret_ld) X(ret_fi) X(ret_if) X(ret_ff) X(ret_dd) X(ret_f) \
    X(ret_d) X(ret_fd) X(ret_df) X(ret_fff) X(ret_ddd) X(ret_fl) \
    X(ret_lf) X(ret_mun) X(ret_mpk) X(echo)
#define BACK_DECL(name) unsigned long back_##name(void);
EACH(BACK_DECL)

static int failed;

static void report(const char *name, const char *side, unsigned long diff)
{
    if (diff == 0) {
        printf("mixed.%s.%s ok\n", side, name);
    } else {
        printf("mixed.%s.%s FAIL %#lx\n", side, name, diff);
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
