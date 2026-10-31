/* Binary128 `long double` values and their libgcc helpers
 * (docs/design/riscv64-linux.md, Sections 3.3 and 3.4): the integer convention
 * passes a long double as a pair of integer registers, with no even-register
 * rule for a named one and the rule of an __int128 for an anonymous one. The
 * arithmetic, comparisons and conversions are calls to libgcc. Both units
 * include this header. A check returns a mask: bit n is set when the value
 * that bit n names differs from the one the caller built. */
#ifndef QUAD_H
#define QUAD_H

#define va_list __builtin_va_list
#define va_start(ap, last) __builtin_va_start(ap, last)
#define va_arg(ap, type) __builtin_va_arg(ap, type)
#define va_end(ap) __builtin_va_end(ap)

#define DIFF(value, expected, bit) ((unsigned long)((value) != (expected)) << (bit))

typedef struct { long double x; } QS;
typedef struct { long double a, b; } QS2;

#define Q0 (1.5L)
#define Q1 (-2.25L)
#define Q2 (3.125L)
#define Q3 (0.5L)
#define Q4 (4096.0L)
#define Q5 (-0.0625L)
#define Q6 (7.0L)
#define Q7 (1.0e30L)

/* Defined in quad_callee.c. */
unsigned long qd_two(long double, long double);
unsigned long qd_five(long double, long double, long double, long double, long double);
unsigned long qd_after7(long, long, long, long, long, long, long, long double, long);
unsigned long qd_after8(long, long, long, long, long, long, long, long, long double, long);
long double qd_ret(long double);
unsigned long qd_arith(long double, long double);
unsigned long qd_compare(long double, long double);
unsigned long qd_convert(long double, double, float, int, long, unsigned long);
unsigned long qd_record(QS, QS2);
QS qd_ret_record(long double);
QS2 qd_ret_record2(long double);
unsigned long qd_va(int, ...);
unsigned long qd_across(long double, long double);

/* Defined in quad_driver.c. */
unsigned long drv_two(long double, long double);
unsigned long drv_five(long double, long double, long double, long double, long double);
unsigned long drv_after7(long, long, long, long, long, long, long, long double, long);
unsigned long drv_after8(long, long, long, long, long, long, long, long, long double, long);
long double drv_ret(long double);
unsigned long drv_arith(long double, long double);
unsigned long drv_compare(long double, long double);
unsigned long drv_convert(long double, double, float, int, long, unsigned long);
unsigned long drv_record(QS, QS2);
QS drv_ret_record(long double);
QS2 drv_ret_record2(long double);
unsigned long drv_va(int, ...);
double drv_clobber(double);

#endif
