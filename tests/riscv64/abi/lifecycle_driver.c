/* The caller for constructors and destructors. GCC compiles it. The
 * constructors of the other unit run before main and its destructors after
 * main returns, in a static program, a PIE and a shared object alike. */
#include <stdio.h>

#include "lifecycle.h"

void drv_note(const char *text)
{
    puts(text);
}

int main(void)
{
    printf("main %d\n", lc_ready());
    return 0;
}
