/* Strict floating point: the four rounding modes of C and the flags that
 * each operation raises, read back through the C library. Every operand and
 * result is volatile so that GCC computes at run time, in order. */
#pragma STDC FENV_ACCESS ON

int fesetround(int);
int fetestexcept(int);
int feclearexcept(int);

typedef union { double d; unsigned long u; } Double;
typedef union { float f; unsigned u; } Float;

static unsigned long bits(double d)
{
    Double v = { d };
    return v.u;
}

static unsigned long bitsf(float f)
{
    Float v = { f };
    return v.u;
}

static unsigned long flags(void)
{
    unsigned long f = (unsigned long)fetestexcept(31);
    feclearexcept(31);
    return f;
}

static unsigned long one_mode(int mode)
{
    unsigned long h = 0;
    fesetround(mode);
    feclearexcept(31);
    volatile double one = 1.0, two = 2.0, three = 3.0, zero = 0.0;
    volatile double big = 1.7976931348623157e308, tiny = 4.9e-324, edge = 2.2250738585072014e-308;
    volatile double nearly = 0.99999999999999989;
    volatile double r;
    volatile float s, f1 = 1.0f, f3 = 3.0f, fbig = 3.4028235e38f;

    r = one / three;
    h = h * 31 + bits(r) + flags() * 7;
    r = big * two;
    h = h * 31 + bits(r) + flags() * 11;
    r = tiny / two;
    h = h * 31 + bits(r) + flags() * 13;
    r = zero / zero;
    h = h * 31 + (unsigned long)(r != r) + flags() * 17;
    r = one / zero;
    h = h * 31 + bits(r) + flags() * 19;
    r = edge * nearly;
    h = h * 31 + bits(r) + flags() * 23;
    s = f1 / f3;
    h = h * 31 + bitsf(s) + flags() * 29;
    s = fbig + fbig;
    h = h * 31 + bitsf(s) + flags() * 31;
    s = (float)three * 0.1f;
    h = h * 31 + bitsf(s) + flags() * 37;
    s = (float)r;
    h = h * 31 + bitsf(s) + flags() * 41;
    r = (double)big * 1.0000000000000002;
    h = h * 31 + bits(r) + flags() * 43;
    return h;
}

int main(void)
{
    unsigned long h = 0;
    for (int mode = 0; mode < 4; mode++)
        h = h * 131 + one_mode(mode);
    fesetround(0);
    return (int)(h & 0xff);
}
