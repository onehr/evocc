/* The unit under test for records with an unnamed bit-field. EvoCC compiles
 * it. It receives the calls of the driver as bf_ functions and calls the
 * driver's drv_ functions back. It includes no system header. */
#include "bitfields.h"

EACH(DEFINE, bf_)
EACH(DECLARE, drv_)
EACH(CALL, back_, drv_)
