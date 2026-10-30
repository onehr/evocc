/* The caller for scalar floating point. GCC compiles it. It prints one line per
 * check and returns 0 only when every check passes. */
#include <stdio.h>

#include "floats.h"

static int failed;

static void report(const char *name, const char *side, unsigned long diff)
{
    if (diff == 0) {
        printf("floats.%s.%s ok\n", side, name);
    } else {
        printf("floats.%s.%s FAIL %#lx\n", side, name, diff);
        failed = 1;
    }
}

unsigned long drv_d8(double a0, double a1, double a2, double a3, double a4, double a5, double a6, double a7)
{
    return DIFF(a0, D0, 0) | DIFF(a1, D1, 1) | DIFF(a2, D2, 2) | DIFF(a3, D3, 3) | DIFF(a4, D4, 4) | DIFF(a5, D5, 5) | DIFF(a6, D6, 6) | DIFF(a7, D7, 7);
}

unsigned long drv_d12(double a0, double a1, double a2, double a3, double a4, double a5, double a6, double a7, double a8, double a9, double a10, double a11)
{
    return DIFF(a0, D0, 0) | DIFF(a1, D1, 1) | DIFF(a2, D2, 2) | DIFF(a3, D3, 3) | DIFF(a4, D4, 4) | DIFF(a5, D5, 5) | DIFF(a6, D6, 6) | DIFF(a7, D7, 7) | DIFF(a8, D8, 8) | DIFF(a9, D9, 9) | DIFF(a10, D10, 10) | DIFF(a11, D11, 11);
}

unsigned long drv_f12(float a0, float a1, float a2, float a3, float a4, float a5, float a6, float a7, float a8, float a9, float a10, float a11)
{
    return DIFF(a0, F0, 0) | DIFF(a1, F1, 1) | DIFF(a2, F2, 2) | DIFF(a3, F3, 3) | DIFF(a4, F4, 4) | DIFF(a5, F5, 5) | DIFF(a6, F6, 6) | DIFF(a7, F7, 7) | DIFF(a8, F8, 8) | DIFF(a9, F9, 9) | DIFF(a10, F10, 10) | DIFF(a11, F11, 11);
}

unsigned long drv_mix(long a0, double a1, long a2, float a3, long a4, double a5, long a6)
{
    return DIFF(a0, I0, 0) | DIFF(a1, D0, 1) | DIFF(a2, I1, 2) | DIFF(a3, F0, 3) | DIFF(a4, I2, 4) | DIFF(a5, D1, 5) | DIFF(a6, I3, 6);
}

unsigned long drv_many(double a0, double a1, double a2, double a3, double a4, double a5, double a6, double a7, double a8, double a9, long a10, long a11, long a12, long a13, long a14, long a15, long a16, long a17, long a18, long a19)
{
    return DIFF(a0, D0, 0) | DIFF(a1, D1, 1) | DIFF(a2, D2, 2) | DIFF(a3, D3, 3) | DIFF(a4, D4, 4) | DIFF(a5, D5, 5) | DIFF(a6, D6, 6) | DIFF(a7, D7, 7) | DIFF(a8, D8, 8) | DIFF(a9, D9, 9) | DIFF(a10, I0, 10) | DIFF(a11, I1, 11) | DIFF(a12, I2, 12) | DIFF(a13, I3, 13) | DIFF(a14, I4, 14) | DIFF(a15, I5, 15) | DIFF(a16, I6, 16) | DIFF(a17, I7, 17) | DIFF(a18, I8, 18) | DIFF(a19, I9, 19);
}

unsigned long drv_stack_fp(long a0, long a1, long a2, long a3, long a4, long a5, long a6, long a7, double a8, double a9, double a10, double a11, double a12, double a13, double a14, double a15, double a16, double a17)
{
    return DIFF(a0, I0, 0) | DIFF(a1, I1, 1) | DIFF(a2, I2, 2) | DIFF(a3, I3, 3) | DIFF(a4, I4, 4) | DIFF(a5, I5, 5) | DIFF(a6, I6, 6) | DIFF(a7, I7, 7) | DIFF(a8, D0, 8) | DIFF(a9, D1, 9) | DIFF(a10, D2, 10) | DIFF(a11, D3, 11) | DIFF(a12, D4, 12) | DIFF(a13, D5, 13) | DIFF(a14, D6, 14) | DIFF(a15, D7, 15) | DIFF(a16, D8, 16) | DIFF(a17, D9, 17);
}

unsigned long drv_floats_after(float a0, float a1, float a2, float a3, float a4, float a5, float a6, float a7, float a8, int a9, float a10)
{
    return DIFF(a0, F0, 0) | DIFF(a1, F1, 1) | DIFF(a2, F2, 2) | DIFF(a3, F3, 3) | DIFF(a4, F4, 4) | DIFF(a5, F5, 5) | DIFF(a6, F6, 6) | DIFF(a7, F7, 7) | DIFF(a8, F8, 8) | DIFF(a9, 42, 9) | DIFF(a10, F9, 10);
}

unsigned long drv_doubles_after(double a0, double a1, double a2, double a3, double a4, double a5, double a6, double a7, double a8, int a9, double a10)
{
    return DIFF(a0, D0, 0) | DIFF(a1, D1, 1) | DIFF(a2, D2, 2) | DIFF(a3, D3, 3) | DIFF(a4, D4, 4) | DIFF(a5, D5, 5) | DIFF(a6, D6, 6) | DIFF(a7, D7, 7) | DIFF(a8, D8, 8) | DIFF(a9, 43, 9) | DIFF(a10, D9, 10);
}

unsigned long drv_cvt(float f, double d, int i, long l, unsigned u, unsigned long ul)
{
    return DIFF((double)f, -1.5, 0) | DIFF((float)d, 1.5f, 1) | DIFF((int)d, 1, 2) | DIFF((long)f, -1, 3) |
           DIFF((unsigned)d, 1u, 4) | DIFF((unsigned long)d, 1ul, 5) | DIFF((double)i, -7.0, 6) |
           DIFF((double)u, 4000000000.0, 7) | DIFF((double)l, -9007199254740992.0, 8) |
           DIFF((double)ul, 9223372036854775808.0, 9) | DIFF((float)l, -9007199254740992.0f, 10) |
           DIFF((float)ul, 9223372036854775808.0f, 11);
}

double drv_ret_d(double x)
{
    return x * 2.0 + 0.5;
}

float drv_ret_f(float x)
{
    return x * 4.0f - 0.25f;
}

double drv_mix_ret(long i, double d, float f)
{
    return (double)i + d + (double)f;
}

/* Negative zero, infinity and a NaN cross unchanged. */
unsigned long drv_special(double nzero, double inf, double nan, float fnzero, float fnan)
{
    return DIFF(BITS64(nzero), 0x8000000000000000ul, 0) | DIFF(BITS64(inf), 0x7ff0000000000000ul, 1) |
           DIFF(nan == nan, 0, 2) | DIFF(BITS32(fnzero), 0x80000000u, 3) | DIFF(fnan == fnan, 0, 4);
}

/* A float keeps its 32 bits whatever the upper bits of its register hold. */
unsigned long drv_box(float a, float b, float c)
{
    return DIFF(BITS32(a), 0x3f800000u, 0) | DIFF(BITS32(b), 0x80000000u, 1) | DIFF(BITS32(c), 0xc0490fdbu, 2);
}

double drv_sum_float_double(float f, double d)
{
    return (double)f + d;
}

/* Uses many floating-point registers and returns the mean of twelve values from its argument, plus 7.5. */
double drv_touch(double x)
{
    double s0 = x, s1 = x + 1.0, s2 = x + 2.0, s3 = x + 3.0, s4 = x + 4.0, s5 = x + 5.0;
    double s6 = x + 6.0, s7 = x + 7.0, s8 = x + 8.0, s9 = x + 9.0, s10 = x + 10.0, s11 = x + 11.0;
    return (s0 + s1 + s2 + s3 + s4 + s5 + s6 + s7 + s8 + s9 + s10 + s11) / 12.0 + 7.5 - x * 0.0;
}

unsigned long drv_across(double x, float y)
{
    double a = x * 2.0;
    float b = y * 3.0f;
    double t = fl_touch(a);
    return DIFF(a, 3.0, 0) | DIFF(b, 7.5f, 1) | DIFF(t, 16.0, 2);
}

int main(void)
{
    report("d8", "gcc-to-evocc", fl_d8(D0, D1, D2, D3, D4, D5, D6, D7));
    report("d8", "evocc-to-gcc", back_d8());
    report("d8", "gcc-to-gcc", drv_d8(D0, D1, D2, D3, D4, D5, D6, D7));
    report("d12", "gcc-to-evocc", fl_d12(D0, D1, D2, D3, D4, D5, D6, D7, D8, D9, D10, D11));
    report("d12", "evocc-to-gcc", back_d12());
    report("d12", "gcc-to-gcc", drv_d12(D0, D1, D2, D3, D4, D5, D6, D7, D8, D9, D10, D11));
    report("f12", "gcc-to-evocc", fl_f12(F0, F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11));
    report("f12", "evocc-to-gcc", back_f12());
    report("f12", "gcc-to-gcc", drv_f12(F0, F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11));
    report("mix", "gcc-to-evocc", fl_mix(I0, D0, I1, F0, I2, D1, I3));
    report("mix", "evocc-to-gcc", back_mix());
    report("mix", "gcc-to-gcc", drv_mix(I0, D0, I1, F0, I2, D1, I3));
    report("many", "gcc-to-evocc", fl_many(D0, D1, D2, D3, D4, D5, D6, D7, D8, D9, I0, I1, I2, I3, I4, I5, I6, I7, I8, I9));
    report("many", "evocc-to-gcc", back_many());
    report("many", "gcc-to-gcc", drv_many(D0, D1, D2, D3, D4, D5, D6, D7, D8, D9, I0, I1, I2, I3, I4, I5, I6, I7, I8, I9));
    report("stack_fp", "gcc-to-evocc", fl_stack_fp(I0, I1, I2, I3, I4, I5, I6, I7, D0, D1, D2, D3, D4, D5, D6, D7, D8, D9));
    report("stack_fp", "evocc-to-gcc", back_stack_fp());
    report("stack_fp", "gcc-to-gcc", drv_stack_fp(I0, I1, I2, I3, I4, I5, I6, I7, D0, D1, D2, D3, D4, D5, D6, D7, D8, D9));
    report("floats_after", "gcc-to-evocc", fl_floats_after(F0, F1, F2, F3, F4, F5, F6, F7, F8, 42, F9));
    report("floats_after", "evocc-to-gcc", back_floats_after());
    report("floats_after", "gcc-to-gcc", drv_floats_after(F0, F1, F2, F3, F4, F5, F6, F7, F8, 42, F9));
    report("doubles_after", "gcc-to-evocc", fl_doubles_after(D0, D1, D2, D3, D4, D5, D6, D7, D8, 43, D9));
    report("doubles_after", "evocc-to-gcc", back_doubles_after());
    report("doubles_after", "gcc-to-gcc", drv_doubles_after(D0, D1, D2, D3, D4, D5, D6, D7, D8, 43, D9));
    report("cvt", "gcc-to-evocc", fl_cvt(-1.5f, 1.5, -7, -9007199254740992L, 4000000000u, 9223372036854775808ul));
    report("cvt", "evocc-to-gcc", back_cvt());
    report("cvt", "gcc-to-gcc", drv_cvt(-1.5f, 1.5, -7, -9007199254740992L, 4000000000u, 9223372036854775808ul));
    report("ret", "gcc-to-evocc", DIFF(fl_ret_d(1.25), 3.0, 0) | DIFF(fl_ret_f(2.5f), 9.75f, 1) | DIFF(fl_mix_ret(3, 0.5, 0.25f), 3.75, 2) | DIFF(fl_sum_float_double(1.5f, 2.25), 3.75, 3));
    report("ret", "evocc-to-gcc", back_ret());
    report("ret", "gcc-to-gcc", DIFF(drv_ret_d(1.25), 3.0, 0) | DIFF(drv_ret_f(2.5f), 9.75f, 1) | DIFF(drv_mix_ret(3, 0.5, 0.25f), 3.75, 2) | DIFF(drv_sum_float_double(1.5f, 2.25), 3.75, 3));
    report("special", "gcc-to-evocc", fl_special(-0.0, 1.0 / 0.0, 0.0 / 0.0, -0.0f, 0.0f / 0.0f));
    report("special", "evocc-to-gcc", back_special());
    report("special", "gcc-to-gcc", drv_special(-0.0, 1.0 / 0.0, 0.0 / 0.0, -0.0f, 0.0f / 0.0f));
    report("box", "gcc-to-evocc", fl_box(1.0f, -0.0f, -3.14159274f));
    report("box", "evocc-to-gcc", back_box());
    report("box", "gcc-to-gcc", drv_box(1.0f, -0.0f, -3.14159274f));
    report("across", "gcc-to-evocc", fl_across(1.5, 2.5f));
    report("across", "evocc-to-gcc", back_across());
    report("across", "gcc-to-gcc", drv_across(1.5, 2.5f));
    return failed;
}
