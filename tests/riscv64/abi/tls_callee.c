/* The unit under test for thread-local storage. EvoCC compiles it. It
 * includes no system header. */
#include "tls.h"

_Thread_local int counter = 7;
_Thread_local long zero;
static _Thread_local char name[3] = {1, 2, 3};
extern _Thread_local int driver_value;

int *tls_address(void)
{
    return &counter;
}

int tls_bump(int by)
{
    counter += by;
    return counter;
}

long tls_zero_step(void)
{
    return zero++;
}

int tls_name(int index)
{
    return name[index];
}

int tls_extern_step(void)
{
    driver_value += 1;
    return driver_value;
}
