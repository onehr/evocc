/* Binary128 arithmetic, comparisons and conversions through the libgcc
 * helpers: the values and the flags in the four rounding modes of C, read back
 * through the C library. GCC compiles it without optimization, so that it
 * computes at run time, in order. */
#pragma STDC FENV_ACCESS ON

int fesetround(int);
int fetestexcept(int);
int feclearexcept(int);

typedef union { long double q; unsigned long u[2]; } Quad;
typedef union { double d; unsigned long u; } Double;
typedef union { float f; unsigned u; } Float;

static unsigned long bits(long double q)
{
    Quad v = { q };
    return v.u[0] * 31 + v.u[1];
}

static unsigned long bitsd(double d)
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
    long double one = 1.0L, three = 3.0L, zero = 0.0L, two = 2.0L;
    long double big = 1.18973149535723176508575932662800702e4932L;
    long double tiny = 6.47517511943802511092443895822764655e-4966L;
    long double edge = 3.36210314311209350626267781732175260e-4932L;
    long double nearly = 0.99999999999999999999999999999999991L;
    long double third = 0.333333333333333333333333333333333333L;
    long double r;
    double d = 0.1, dbig = 1.7976931348623157e308;
    float f = 0.1f;
    long l = 9007199254740993L, ln = -9007199254740993L;
    unsigned long ul = 18446744073709551615ul;
    int i = 123456789;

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
    r = one + third;
    h = h * 31 + bits(r) + flags() * 29;
    r = third - one;
    h = h * 31 + bits(r) + flags() * 31;
    r = big + big;
    h = h * 31 + bits(r) + flags() * 37;
    r = (long double)d;
    h = h * 31 + bits(r) + flags() * 41;
    r = (long double)f;
    h = h * 31 + bits(r) + flags() * 43;
    r = (long double)l * third;
    h = h * 31 + bits(r) + flags() * 47;
    r = (long double)ln;
    h = h * 31 + bits(r) + flags() * 53;
    r = (long double)ul;
    h = h * 31 + bits(r) + flags() * 59;
    r = (long double)i;
    h = h * 31 + bits(r) + flags() * 61;
    d = (double)third;
    h = h * 31 + bitsd(d) + flags() * 67;
    f = (float)third;
    h = h * 31 + bitsf(f) + flags() * 71;
    d = (double)big;
    h = h * 31 + bitsd(d) + flags() * 73;
    f = (float)dbig;
    h = h * 31 + bitsf(f) + flags() * 79;
    r = third * two;
    i = (int)r;
    h = h * 31 + (unsigned long)i + flags() * 83;
    r = one / three * 1000.5L;
    l = (long)r;
    h = h * 31 + (unsigned long)l + flags() * 89;
    h = h * 31 + (unsigned long)(third < one) + flags() * 97;
    h = h * 31 + (unsigned long)(third >= one) + flags() * 101;
    h = h * 31 + (unsigned long)(third == third) + flags() * 103;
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
