/* The unit under test for constructors and destructors. EvoCC compiles it.
 * It includes no system header. */
#include "lifecycle.h"

static void first_default(void) __attribute__((constructor));
static void early(void) __attribute__((constructor(101)));
static void explicit_default(void) __attribute__((constructor(65535)));
static void late(void) __attribute__((constructor(200)));
static void second_default(void) __attribute__((constructor));
static void quit_first_default(void) __attribute__((destructor));
static void quit_early(void) __attribute__((destructor(101)));
static void quit_late(void) __attribute__((destructor(200)));
void quit_second_default(void) __attribute__((destructor));

static void first_default(void) { drv_note("constructor default 1"); }
static void early(void) { drv_note("constructor 101"); }
static void explicit_default(void) { drv_note("constructor 65535"); }
static void late(void) { drv_note("constructor 200"); }
static void second_default(void) { drv_note("constructor default 2"); }
static void quit_first_default(void) { drv_note("destructor default 1"); }
static void quit_early(void) { drv_note("destructor 101"); }
static void quit_late(void) { drv_note("destructor 200"); }
void quit_second_default(void) { drv_note("destructor default 2"); }

int lc_ready(void)
{
    return 7;
}
