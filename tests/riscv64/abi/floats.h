/* Scalar floating-point arguments and results: the eight floating-point
 * registers, floats and doubles that overflow into integer registers and the
 * stack, lists that mix integers and floating point, conversions, special
 * values and registers that survive a call (docs/design/riscv64-linux.md,
 * Section 3.3). Both units include this header. A check returns a mask: bit n
 * is set when the value that bit n names differs from the one the caller
 * passed. */
#ifndef FLOATS_H
#define FLOATS_H

#define DIFF(value, expected, bit) ((unsigned long)((value) != (expected)) << (bit))
#define BITS64(value) (((union { double d; unsigned long u; }){ value }).u)
#define BITS32(value) (((union { float f; unsigned int u; }){ value }).u)

#define D0 (1.5)
#define D1 (-2.25)
#define D2 (3.125)
#define D3 (4.0625)
#define D4 (5.5)
#define D5 (-6.75)
#define D6 (7.875)
#define D7 (8.5)
#define D8 (9.25)
#define D9 (-10.125)
#define D10 (11.0625)
#define D11 (12.5)
#define F0 (-1.5f)
#define F1 (2.25f)
#define F2 (-3.125f)
#define F3 (4.0625f)
#define F4 (-5.5f)
#define F5 (6.75f)
#define F6 (-7.875f)
#define F7 (8.5f)
#define F8 (-9.25f)
#define F9 (10.125f)
#define F10 (-11.0625f)
#define F11 (12.5f)
#define I0 (1007L)
#define I1 (2007L)
#define I2 (3007L)
#define I3 (4007L)
#define I4 (5007L)
#define I5 (6007L)
#define I6 (7007L)
#define I7 (8007L)
#define I8 (9007L)
#define I9 (10007L)
#define I10 (11007L)
#define I11 (12007L)

/* Defined in floats_callee.c. */
unsigned long fl_d8(double a0, double a1, double a2, double a3, double a4, double a5, double a6, double a7);
unsigned long fl_d12(double a0, double a1, double a2, double a3, double a4, double a5, double a6, double a7, double a8, double a9, double a10, double a11);
unsigned long fl_f12(float a0, float a1, float a2, float a3, float a4, float a5, float a6, float a7, float a8, float a9, float a10, float a11);
unsigned long fl_mix(long a0, double a1, long a2, float a3, long a4, double a5, long a6);
unsigned long fl_many(double a0, double a1, double a2, double a3, double a4, double a5, double a6, double a7, double a8, double a9, long a10, long a11, long a12, long a13, long a14, long a15, long a16, long a17, long a18, long a19);
unsigned long fl_stack_fp(long a0, long a1, long a2, long a3, long a4, long a5, long a6, long a7, double a8, double a9, double a10, double a11, double a12, double a13, double a14, double a15, double a16, double a17);
unsigned long fl_floats_after(float a0, float a1, float a2, float a3, float a4, float a5, float a6, float a7, float a8, int a9, float a10);
unsigned long fl_doubles_after(double a0, double a1, double a2, double a3, double a4, double a5, double a6, double a7, double a8, int a9, double a10);
unsigned long fl_cvt(float, double, int, long, unsigned, unsigned long);
double fl_ret_d(double);
float fl_ret_f(float);
double fl_mix_ret(long, double, float);
unsigned long fl_special(double, double, double, float, float);
unsigned long fl_box(float, float, float);
unsigned long fl_across(double, float);
double fl_sum_float_double(float, double);

unsigned long back_d8(void);
unsigned long back_d12(void);
unsigned long back_f12(void);
unsigned long back_mix(void);
unsigned long back_many(void);
unsigned long back_stack_fp(void);
unsigned long back_floats_after(void);
unsigned long back_doubles_after(void);
unsigned long back_cvt(void);
unsigned long back_ret(void);
unsigned long back_special(void);
unsigned long back_box(void);
unsigned long back_across(void);

/* Defined in floats_driver.c. */
unsigned long drv_d8(double a0, double a1, double a2, double a3, double a4, double a5, double a6, double a7);
unsigned long drv_d12(double a0, double a1, double a2, double a3, double a4, double a5, double a6, double a7, double a8, double a9, double a10, double a11);
unsigned long drv_f12(float a0, float a1, float a2, float a3, float a4, float a5, float a6, float a7, float a8, float a9, float a10, float a11);
unsigned long drv_mix(long a0, double a1, long a2, float a3, long a4, double a5, long a6);
unsigned long drv_many(double a0, double a1, double a2, double a3, double a4, double a5, double a6, double a7, double a8, double a9, long a10, long a11, long a12, long a13, long a14, long a15, long a16, long a17, long a18, long a19);
unsigned long drv_stack_fp(long a0, long a1, long a2, long a3, long a4, long a5, long a6, long a7, double a8, double a9, double a10, double a11, double a12, double a13, double a14, double a15, double a16, double a17);
unsigned long drv_floats_after(float a0, float a1, float a2, float a3, float a4, float a5, float a6, float a7, float a8, int a9, float a10);
unsigned long drv_doubles_after(double a0, double a1, double a2, double a3, double a4, double a5, double a6, double a7, double a8, int a9, double a10);
unsigned long drv_cvt(float, double, int, long, unsigned, unsigned long);
double drv_ret_d(double);
float drv_ret_f(float);
double drv_mix_ret(long, double, float);
unsigned long drv_special(double, double, double, float, float);
unsigned long drv_box(float, float, float);
unsigned long drv_across(double, float);
double drv_sum_float_double(float, double);

/* A driver function that uses many floating-point registers, so that a caller
 * that keeps a value in one must have kept it in a callee-saved register. */
double drv_touch(double);
double fl_touch(double);
#endif
