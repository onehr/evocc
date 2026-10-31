/* Binary32 and binary64 in loops, conversions, comparisons, memory, calls that
 * keep many values live, and a function pointer. The unit includes no header;
 * floats_extern.c and libm supply the other side. */
double ext_scale(double x, double k);
double ext_sum(const double *v, int n);
float ext_mix(float a, int i, float b, long l, double d);
double sqrt(double);

typedef union { double d; unsigned long u; } Double;
typedef union { float f; unsigned u; } Float;
typedef struct __attribute__((packed)) { char tag; double d; float f; } Packed;
typedef struct { double x, y; float z; } Point;

static unsigned long bits(double d) { Double v = { d }; return v.u; }
static unsigned bitsf(float f) { Float v = { f }; return v.u; }

/* Eight doubles and four floats stay live across a call, so some sit in
 * callee-saved registers and the rest spill. */
static double kept(double a, int n)
{
    double b = a + 1.0, c = a * 2.0, d = a - 3.0, e = a / 4.0;
    double f = a + 5.0, g = a * 6.0, h = a - 7.0;
    float p = (float)a, q = (float)b * 2.0f, r = (float)c - 1.0f, s = (float)d / 3.0f;
    double t = ext_scale(a, 0.5);
    t += ext_scale(b, 0.25);
    return a + b + c + d + e + f + g + h + p + q + r + s + t + n;
}

static double dot(const Point *a, const Point *b, int n)
{
    double s = 0.0;
    for (int i = 0; i < n; i++)
        s += a[i].x * b[i].x + a[i].y * b[i].y + (double)a[i].z * (double)b[i].z;
    return s;
}

static int classify(double x)
{
    int r = 0;
    r |= (x < 0.0) << 0;
    r |= (x > 0.0) << 1;
    r |= (x == 0.0) << 2;
    r |= (x != x) << 3;
    r |= (x <= 1.0) << 4;
    r |= (x >= 1.0) << 5;
    r |= (x != 1.0) << 6;
    return r;
}

static double apply(double (*f)(double, double), double a, double b) { return f(a, b); }
static double plus(double a, double b) { return a + b; }
static double times(double a, double b) { return a * b; }

int main(void)
{
    unsigned long status = 0;

    /* Rounding of a long sum and of mixed precision. */
    double sum = 0.0;
    float fsum = 0.0f;
    for (int i = 0; i < 1000; i++) {
        sum += 0.1;
        fsum += 0.1f;
    }
    status += bits(sum) & 0xff;
    status += bitsf(fsum) & 0xff;

    /* Conversions between integers and both formats. */
    volatile long big = 9007199254740993L;
    volatile unsigned long ubig = 18446744073709551615UL;
    volatile int neg = -7;
    volatile unsigned u32 = 4000000000u;
    status += (unsigned long)(double)big & 0xff;
    status += (unsigned long)((float)ubig * 0.25f) & 0xff;
    status += (unsigned long)(long)(double)neg & 0xff;
    status += (unsigned long)(double)u32 & 0xff;
    volatile double vd = -2.75, big_d = 4294967296.5, huge = 9.2e18;
    volatile float vf = 1.5f, neg_f = -3.99f;
    status += (unsigned long)(long)vd & 0xff;
    status += (unsigned long)(int)neg_f & 0xff;
    status += (unsigned long)(unsigned)vf;
    status += (unsigned long)(long)big_d & 0xff;
    status += (unsigned long)(unsigned long)huge & 0xff;

    /* Comparisons, with NaN and negative zero. */
    volatile double zero = 0.0, nzero = -0.0, inf = 1.0 / zero, nan = zero / zero, one = 1.0;
    status += (unsigned long)classify(zero) + classify(nzero) * 3 + classify(one) * 5 +
              classify(inf) * 7 + classify(nan) * 11 + classify(-one) * 13;
    status += (bits(nzero) >> 63) + (bits(-zero) >> 63) + (bits(inf) >> 52) % 7;
    status += (nan < one) + (nan > one) * 2 + (nan == nan) * 4 + (nan != nan) * 8;

    /* A call that keeps many values live. */
    status += (unsigned long)kept(1.25, 3) & 0xffff;

    /* Records of floating-point members in memory, packed and not. */
    Point p[3] = { { 1.0, 2.0, 3.0f }, { -4.0, 5.5, 0.25f }, { 0.125, -1.0e-3, 8.0f } };
    Point q[3] = { { 2.0, 0.5, 1.0f }, { 1.0, 1.0, 4.0f }, { 8.0, 1000.0, 0.5f } };
    status += (unsigned long)dot(p, q, 3) & 0xff;
    Packed k;
    k.tag = 7;
    k.d = 6.25;
    k.f = 1.5f;
    status += (unsigned long)(k.d * k.f * 4.0) + k.tag;

    /* Arguments in both banks, and a function pointer. */
    status += (unsigned long)ext_mix(1.5f, 7, 2.5f, 1000000L, 0.125);
    double v[4] = { 1.0, 2.5, 3.5, 4.0 };
    status += (unsigned long)ext_sum(v, 4);
    status += (unsigned long)(apply(plus, 3.0, 4.5) + apply(times, 3.0, 4.5));
    status += (unsigned long)sqrt(1024.0 + (double)status * 0.0);

    /* Negation and absolute value by sign and by comparison. */
    volatile double w = 3.5;
    double n = -w;
    double a = n < 0.0 ? -n : n;
    status += (unsigned long)(a * 2.0) + (unsigned long)(n * -2.0);

    return (int)(status & 0xff);
}
