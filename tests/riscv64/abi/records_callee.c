/* The unit under test for records. EvoCC compiles it. It receives the calls
 * of the driver as rec_ functions and calls the driver's drv_ functions
 * back. It includes no system header. */
#include "records.h"

#define PREFIX rec_
#include "records_checks.inc"
#undef PREFIX
#undef NAME
#undef CAT
#undef CAT2

#define PREFIX drv_
#include "records_decl.inc"
#undef PREFIX
#undef NAME
#undef CAT
#undef CAT2

#define CALLER_PREFIX back_
#define CALLEE_PREFIX drv_
#include "records_calls.inc"
