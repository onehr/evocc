/* Binary128 operations in the four rounding modes of C: the bits of each
 * result and the flags it raises, one line for each operation on operands
 * from a fixed generator. The Rust test computes the same lines from the
 * model; GCC and EvoCC must print them too. */
#pragma STDC FENV_ACCESS ON

int printf(const char *, ...);
int fesetround(int);
int fetestexcept(int);
int feclearexcept(int);
long double fmal(long double, long double, long double);

typedef unsigned long u64;
typedef unsigned int u32;
typedef __int128 i128;
typedef unsigned __int128 u128;
typedef union { long double q; u64 w[2]; } Quad;
typedef union { double d; u64 u; } Double;
typedef union { float f; u32 u; } Float;

#define COUNT 100

static u64 state = 0x9e3779b97f4a7c15ul;

static u64 next(void)
{
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    return state;
}

static const u64 special[24][2] = {
    { 0x0000000000000000ul, 0x0000000000000000ul }, { 0x8000000000000000ul, 0x0000000000000000ul },
    { 0x0000000000000000ul, 0x0000000000000001ul }, { 0x8000000000000000ul, 0x0000000000000001ul },
    { 0x0000ffffffffffffu, 0xfffffffffffffffful }, { 0x0001000000000000ul, 0x0000000000000000ul },
    { 0x0001000000000000ul, 0x0000000000000001ul }, { 0x3ffe000000000000ul, 0x0000000000000000ul },
    { 0x3ffeffffffffffffu, 0xfffffffffffffffful }, { 0x3fff000000000000ul, 0x0000000000000000ul },
    { 0x3fff000000000000ul, 0x0000000000000001ul }, { 0x4000000000000000ul, 0x0000000000000000ul },
    { 0x4000800000000000ul, 0x0000000000000000ul }, { 0x7ffeffffffffffffu, 0xfffffffffffffffful },
    { 0x7ffeffffffffffffu, 0xfffffffffffffffeul }, { 0x7fff000000000000ul, 0x0000000000000000ul },
    { 0xffff000000000000ul, 0x0000000000000000ul }, { 0x7fff800000000000ul, 0x0000000000000000ul },
    { 0x7fff800000000000ul, 0x0000000000000123ul }, { 0xffff800000000000ul, 0x0000000000000042ul },
    { 0x7fff000000000000ul, 0x0000000000000001ul }, { 0xffff000000000000ul, 0x0000000000000123ul },
    { 0x3f8e000000000000ul, 0x0000000000000000ul }, { 0x3f8f000000000000ul, 0x0000000000000000ul },
};
static const u64 exponents[12] = { 0, 1, 2, 3, 0x3f8e, 0x3ffe, 0x3fff, 0x4000, 0x7ffc, 0x7ffd, 0x7ffe, 0x7fff };

/* The fraction of a generated value: zero, one, all ones, the top bit or random. */
static void fraction(u64 selector, u64 *hi, u64 *lo)
{
    u64 low = next();
    u64 high = next() & 0xfffffffffffful;
    switch (selector % 5) {
    case 0: low = 0; high = 0; break;
    case 1: low = 1; high = 0; break;
    case 2: low = ~0ul; high = 0xfffffffffffful; break;
    case 3: low = 0; high = 0x800000000000ul; break;
    default: break;
    }
    *hi = high;
    *lo = low;
}

static Quad pick(void)
{
    Quad v;
    u64 r = next();
    u64 sign = (r >> 40) & 1;
    u64 choice = r & 7;
    if (choice == 0) {
        v.w[0] = special[(r >> 3) % 24][1];
        v.w[1] = special[(r >> 3) % 24][0];
        return v;
    }
    if (choice == 1) {
        v.w[0] = next();
        v.w[1] = next();
        return v;
    }
    u64 hi, lo;
    u64 exponent = exponents[(r >> 8) % 12];
    fraction(r >> 20, &hi, &lo);
    v.w[0] = lo;
    v.w[1] = (sign << 63) | (exponent << 48) | hi;
    return v;
}

/* A value whose truncation fits `width` bits. */
static Quad pick_in_range(unsigned width, int is_signed)
{
    Quad v;
    u64 hi, lo;
    u64 r = next();
    u64 sign = is_signed ? (r >> 40) & 1 : 0;
    unsigned top = is_signed ? width - 2 : width - 1;
    if ((r & 7) == 0) {
        /* The edges: the largest and smallest values, and the zeros. */
        switch ((r >> 3) % 6) {
        case 0: v.w[1] = (0x3ffful + top) << 48 | 0xfffffffffffful; v.w[0] = ~0ul; return v;
        case 1:
            v.w[1] = (is_signed ? 0x8000000000000000ul : 0) | (0x3ffful + (is_signed ? width - 1 : 0)) << 48;
            v.w[0] = 0;
            return v;
        case 2: v.w[1] = 0; v.w[0] = 0; return v;
        case 3: v.w[1] = 0x8000000000000000ul; v.w[0] = 0; return v;
        case 4: v.w[1] = 0xbffe000000000000ul; v.w[0] = 0; return v;
        default:
            /* Half a unit past the smallest signed value, which still truncates to it. */
            if (is_signed && width <= 112) {
                u128 bit = (u128)1 << (112 - width);
                v.w[1] = 0x8000000000000000ul | (0x3ffful + width - 1) << 48 | (u64)(bit >> 64);
                v.w[0] = (u64)bit;
            } else {
                v.w[1] = 0x3fff000000000000ul;
                v.w[0] = 0;
            }
            return v;
        }
    }
    /* An exponent from 2^-2 up to the largest power that fits. */
    u64 exponent = 0x3ffful - 2 + (r >> 8) % (top + 3);
    fraction(r >> 20, &hi, &lo);
    if (exponent < 0x3fff)
        sign = (r >> 41) & 1;
    v.w[0] = lo;
    v.w[1] = (sign << 63) | (exponent << 48) | hi;
    return v;
}

static u64 pick_double(void)
{
    static const u64 specials[28] = {
        0x0000000000000000ul, 0x8000000000000000ul, 0x0000000000000001ul, 0x8000000000000001ul,
        0x000ffffffffffffful, 0x0010000000000000ul, 0x0010000000000001ul, 0x3fe0000000000000ul,
        0x3feffffffffffffeul, 0x3fefffffffffffffu, 0x3ff0000000000000ul, 0x3ff0000000000001ul,
        0x4000000000000000ul, 0x4008000000000000ul, 0x7fefffffffffffffu, 0x7feffffffffffffeul,
        0x7ff0000000000000ul, 0xfff0000000000000ul, 0x7ff8000000000000ul, 0x7ff8000000000123ul,
        0xfff8000000000042ul, 0x7ff0000000000001ul, 0xfff0000000000123ul, 0x3ca0000000000000ul,
        0x3cb0000000000000ul, 0x0008000000000000ul, 0x0018000000000000ul, 0x7fe8000000000000ul,
    };
    static const u64 exps[12] = { 0, 1, 2, 3, 0x3fb, 0x3fe, 0x3ff, 0x400, 0x7fc, 0x7fd, 0x7fe, 0x7ff };
    u64 r = next();
    u64 sign = (r >> 40) & 1;
    u64 choice = r & 7;
    if (choice == 0)
        return specials[(r >> 3) % 28];
    if (choice == 1)
        return next();
    u64 exponent = exps[(r >> 8) % 12];
    u64 m = next();
    u64 frac;
    switch ((r >> 20) % 5) {
    case 0: frac = 0; break;
    case 1: frac = 1; break;
    case 2: frac = 0xffffffffffffful; break;
    case 3: frac = 0x8000000000000ul; break;
    default: frac = m & 0xffffffffffffful; break;
    }
    return (sign << 63) | (exponent << 52) | frac;
}

static u32 pick_single(void)
{
    static const u32 specials[28] = {
        0x00000000u, 0x80000000u, 0x00000001u, 0x80000001u, 0x007fffffu, 0x00800000u, 0x00800001u,
        0x3f000000u, 0x3f7ffffeu, 0x3f7fffffu, 0x3f800000u, 0x3f800001u, 0x40000000u, 0x40400000u,
        0x7f7fffffu, 0x7f7ffffeu, 0x7f800000u, 0xff800000u, 0x7fc00000u, 0x7fc00123u, 0xffc00042u,
        0x7f800001u, 0xff800123u, 0x33800000u, 0x34000000u, 0x00400000u, 0x00c00000u, 0x7f000000u,
    };
    static const u32 exps[12] = { 0, 1, 2, 3, 0x7b, 0x7e, 0x7f, 0x80, 0xfc, 0xfd, 0xfe, 0xff };
    u64 r = next();
    u32 sign = (r >> 40) & 1;
    u64 choice = r & 7;
    if (choice == 0)
        return specials[(r >> 3) % 28];
    if (choice == 1)
        return (u32)next();
    u32 exponent = exps[(r >> 8) % 12];
    u64 m = next();
    u32 frac;
    switch ((r >> 20) % 5) {
    case 0: frac = 0; break;
    case 1: frac = 1; break;
    case 2: frac = 0x7ffffful; break;
    case 3: frac = 0x400000u; break;
    default: frac = (u32)m & 0x7ffffful; break;
    }
    return (sign << 31) | (exponent << 23) | frac;
}

static unsigned flags(void)
{
    unsigned f = (unsigned)fetestexcept(31);
    feclearexcept(31);
    return f;
}

static void emit(const char *tag, unsigned mode, Quad a, Quad b, Quad c, Quad r, unsigned f)
{
    printf("%s %u %016lx%016lx %016lx%016lx %016lx%016lx %016lx%016lx %02x\n", tag, mode, a.w[1], a.w[0],
           b.w[1], b.w[0], c.w[1], c.w[0], r.w[1], r.w[0], f);
}

#define BINARY(name, op) \
    static void name(unsigned mode, Quad a, Quad b) \
    { \
        Quad zero = { 0 }, r; \
        fesetround(mode); \
        feclearexcept(31); \
        r.q = a.q op b.q; \
        emit(#name, mode, a, b, zero, r, flags()); \
    }
BINARY(add_q, +)
BINARY(sub_q, -)
BINARY(mul_q, *)
BINARY(div_q, /)

static void fma_q(unsigned mode, Quad a, Quad b, Quad c)
{
    Quad r;
    fesetround(mode);
    feclearexcept(31);
    r.q = fmal(a.q, b.q, c.q);
    emit("fma_q", mode, a, b, c, r, flags());
}

static void neg_q(unsigned mode, Quad a)
{
    Quad zero = { 0 }, r;
    fesetround(mode);
    feclearexcept(31);
    r.q = -a.q;
    emit("neg_q", mode, a, zero, zero, r, flags());
}

static void ext_s(unsigned mode, u32 bits)
{
    Float f;
    Quad a = { 0 }, zero = { 0 }, r;
    f.u = bits;
    a.w[0] = bits;
    fesetround(mode);
    feclearexcept(31);
    r.q = (long double)f.f;
    emit("ext_s", mode, a, zero, zero, r, flags());
}

static void ext_d(unsigned mode, u64 bits)
{
    Double d;
    Quad a = { 0 }, zero = { 0 }, r;
    d.u = bits;
    a.w[0] = bits;
    fesetround(mode);
    feclearexcept(31);
    r.q = (long double)d.d;
    emit("ext_d", mode, a, zero, zero, r, flags());
}

static void trunc_s(unsigned mode, Quad a)
{
    Float f;
    Quad zero = { 0 }, r = { 0 };
    fesetround(mode);
    feclearexcept(31);
    f.f = (float)a.q;
    r.w[0] = f.u;
    emit("trunc_s", mode, a, zero, zero, r, flags());
}

static void trunc_d(unsigned mode, Quad a)
{
    Double d;
    Quad zero = { 0 }, r = { 0 };
    fesetround(mode);
    feclearexcept(31);
    d.d = (double)a.q;
    r.w[0] = d.u;
    emit("trunc_d", mode, a, zero, zero, r, flags());
}

/* The integer operands: a value shifted right by a random count, or its complement. */
static u64 shifted(u64 value, u64 selector)
{
    u64 m = value >> (selector % 64);
    return (selector >> 6) & 1 ? ~m : m;
}

#define FROM_INT(name, build) \
    static void name(unsigned mode, Quad a) \
    { \
        Quad zero = { 0 }, r; \
        u64 lo = shifted(a.w[0], a.w[1]); \
        u64 hi = shifted(a.w[1], a.w[0] >> 7); \
        (void)hi; \
        fesetround(mode); \
        feclearexcept(31); \
        r.q = (long double)(build); \
        emit(#name, mode, a, zero, zero, r, flags()); \
    }
FROM_INT(from_i32, (int)(u32)lo)
FROM_INT(from_u32, (u32)lo)
FROM_INT(from_i64, (long)lo)
FROM_INT(from_u64, lo)
FROM_INT(from_i128, (i128)(((u128)hi << 64) | lo))
FROM_INT(from_u128, (((u128)hi << 64) | lo))

#define TO_INT(name, type, width, is_signed) \
    static void name(unsigned mode, Quad a) \
    { \
        Quad zero = { 0 }, r = { 0 }; \
        type v; \
        fesetround(mode); \
        feclearexcept(31); \
        v = (type)a.q; \
        r.w[0] = (u64)v; \
        r.w[1] = (u64)((u128)v >> 64); \
        emit(#name, mode, a, zero, zero, r, flags()); \
    }
TO_INT(to_i32, int, 32, 1)
TO_INT(to_u32, u32, 32, 0)
TO_INT(to_i64, long, 64, 1)
TO_INT(to_u64, u64, 64, 0)
TO_INT(to_i128, i128, 128, 1)
TO_INT(to_u128, u128, 128, 0)

#define COMPARE(name, expr) \
    static void name(Quad a, Quad b) \
    { \
        Quad zero = { 0 }, r = { 0 }; \
        fesetround(0); \
        feclearexcept(31); \
        r.w[0] = (u64)(expr); \
        emit(#name, 0, a, b, zero, r, flags()); \
    }
COMPARE(eq_q, a.q == b.q)
COMPARE(ne_q, a.q != b.q)
COMPARE(lt_q, a.q < b.q)
COMPARE(le_q, a.q <= b.q)
COMPARE(gt_q, a.q > b.q)
COMPARE(ge_q, a.q >= b.q)
COMPARE(isless_q, __builtin_isless(a.q, b.q))
COMPARE(islessequal_q, __builtin_islessequal(a.q, b.q))
COMPARE(isgreater_q, __builtin_isgreater(a.q, b.q))
COMPARE(isgreaterequal_q, __builtin_isgreaterequal(a.q, b.q))

int main(void)
{
    for (unsigned mode = 0; mode < 4; mode++) {
        for (unsigned i = 0; i < COUNT; i++) {
            Quad a = pick(), b = pick(), c = pick();
            add_q(mode, a, b);
            sub_q(mode, a, b);
            mul_q(mode, a, b);
            div_q(mode, a, b);
            fma_q(mode, a, b, c);
            neg_q(mode, a);
            ext_s(mode, pick_single());
            ext_d(mode, pick_double());
            trunc_s(mode, a);
            trunc_d(mode, a);
            Quad n;
            n.w[0] = next();
            n.w[1] = next();
            from_i32(mode, n);
            from_u32(mode, n);
            from_i64(mode, n);
            from_u64(mode, n);
            from_i128(mode, n);
            from_u128(mode, n);
            to_i32(mode, pick_in_range(32, 1));
            to_u32(mode, pick_in_range(32, 0));
            to_i64(mode, pick_in_range(64, 1));
            to_u64(mode, pick_in_range(64, 0));
            to_i128(mode, pick_in_range(128, 1));
            to_u128(mode, pick_in_range(128, 0));
        }
    }
    for (unsigned i = 0; i < COUNT; i++) {
        Quad a = pick(), b = pick();
        eq_q(a, b);
        ne_q(a, b);
        lt_q(a, b);
        le_q(a, b);
        gt_q(a, b);
        ge_q(a, b);
        isless_q(a, b);
        islessequal_q(a, b);
        isgreater_q(a, b);
        isgreaterequal_q(a, b);
    }
    return 0;
}
