/* The caller for records with an unnamed bit-field. GCC compiles it. It
 * prints one line per check and returns 0 only when every check passes. */
#include <stdio.h>

#include "bitfields.h"

EACH(DEFINE, drv_)
EACH(DECLARE, bf_)
EACH(CALL, own_, drv_)
EACH(CALL, fwd_, bf_)

#define DECLARE_BACK(name, T, unused) unsigned long back_##name(void);
EACH(DECLARE_BACK, 0)

static int failed;

static void report(const char *name, const char *side, unsigned long diff)
{
    if (diff == 0) {
        printf("bitfields.%s.%s ok\n", side, name);
    } else {
        printf("bitfields.%s.%s FAIL %#lx\n", side, name, diff);
        failed = 1;
    }
}

int main(void)
{
#define RUN(name, T, unused) \
    report(#name, "gcc-to-gcc", own_##name()); \
    report(#name, "gcc-to-evocc", fwd_##name()); \
    report(#name, "evocc-to-gcc", back_##name());
    EACH(RUN, 0)
    return failed;
}
