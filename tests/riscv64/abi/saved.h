/* Callee-saved registers across calls in both directions. Many values
 * stay live across each call and are compared after it, so no assembly
 * is needed. Both units include this header. */
#ifndef SAVED_H
#define SAVED_H

#define DIFF(value, expected, bit) ((unsigned long)((value) != (expected)) << (bit))
/* The value that saved_value(i) and drv_value(i) return. */
#define SAVED(i) ((unsigned long)(i) * 0x9e3779b97f4a7c15UL + 0x0123456789abcdefUL)
#define MIX(a, b) ((a) * 31 + (b))
/* The value that drv_clobber(a, ..., h) returns. */
#define CLOBBER(a, b, c, d, e, f, g, h) MIX(MIX(MIX(MIX(MIX(MIX(MIX(a, b), c), d), e), f), g), h)
/* The values that saved_pressure computes from SAVED(0) to SAVED(7). */
#define T(i) MIX(SAVED(i), (i))
#define U(i) MIX(T(i), (i) + 8)

/* Defined in saved_callee.c. */
unsigned long saved_value(unsigned long);
unsigned long saved_pressure(unsigned long, unsigned long, unsigned long, unsigned long,
                             unsigned long, unsigned long, unsigned long, unsigned long);
unsigned long saved_hold(void);

/* Defined in saved_driver.c. */
unsigned long drv_value(unsigned long);
unsigned long drv_clobber(unsigned long, unsigned long, unsigned long, unsigned long,
                          unsigned long, unsigned long, unsigned long, unsigned long);

#endif
