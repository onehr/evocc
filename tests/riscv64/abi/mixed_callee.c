/* The unit under test for mixed records. EvoCC compiles it. It receives the
 * calls of the driver as mx_ functions and calls the driver's drv_ functions
 * back. It includes no system header. */
#include "mixed.h"

#define PREFIX mx_
#include "mixed_checks.inc"
#undef PREFIX
#undef NAME
#undef CAT
#undef CAT2

#define PREFIX drv_
#include "mixed_decl.inc"
#undef PREFIX
#undef NAME
#undef CAT
#undef CAT2

#define CALLER_PREFIX back_
#define CALLEE_PREFIX drv_
#include "mixed_calls.inc"
