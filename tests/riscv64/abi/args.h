/* Integer argument registers a0 to a7 and stack arguments beyond eight.
 * Both units include this header, so caller and callee compare against
 * one set of values. A check returns a mask: bit n is set when argument
 * n differs from the value the caller passed. */
#ifndef ARGS_H
#define ARGS_H

#define DIFF(value, expected, bit) ((unsigned long)((value) != (expected)) << (bit))

#define A0 1L
#define A1 (-1L)
#define A2 0x7fffffffffffffffL
#define A3 (-0x7fffffffffffffffL - 1)
#define A4 0xffffffffL
#define A5 (-0x100000000L)
#define A6 0x80000000L
#define A7 0x123456789abcdef0L
#define A8 0x0fedcba987654321L
#define A9 (-0x5555555555555556L)
#define A10 0x5555555555555555L
#define A11 0x100000000L
#define A12 (-2L)
#define A13 0xffL
#define A14 0x0102030405060708L
#define A15 (-0x0102030405060709L)

#define CHECK8(a0, a1, a2, a3, a4, a5, a6, a7) \
    (DIFF(a0, A0, 0) | DIFF(a1, A1, 1) | DIFF(a2, A2, 2) | DIFF(a3, A3, 3) | \
     DIFF(a4, A4, 4) | DIFF(a5, A5, 5) | DIFF(a6, A6, 6) | DIFF(a7, A7, 7))
#define CHECK16(a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15) \
    (CHECK8(a0, a1, a2, a3, a4, a5, a6, a7) | \
     DIFF(a8, A8, 8) | DIFF(a9, A9, 9) | DIFF(a10, A10, 10) | DIFF(a11, A11, 11) | \
     DIFF(a12, A12, 12) | DIFF(a13, A13, 13) | DIFF(a14, A14, 14) | DIFF(a15, A15, 15))

/* Defined in args_callee.c. */
unsigned long args_regs8(long, long, long, long, long, long, long, long);
unsigned long args_stack9(long, long, long, long, long, long, long, long, long);
unsigned long args_stack16(long, long, long, long, long, long, long, long,
                           long, long, long, long, long, long, long, long);
long args_last16(long, long, long, long, long, long, long, long,
                 long, long, long, long, long, long, long, long);
unsigned long args_rotate8(long, long, long, long, long, long, long, long);
unsigned long args_forward16(long, long, long, long, long, long, long, long,
                             long, long, long, long, long, long, long, long);
unsigned long args_back_regs8(void);
unsigned long args_back_stack16(void);

/* Defined in args_driver.c. */
unsigned long drv_regs8(long, long, long, long, long, long, long, long);
unsigned long drv_stack16(long, long, long, long, long, long, long, long,
                          long, long, long, long, long, long, long, long);

#endif
