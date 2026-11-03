/* GNU vector forms (M6b): one program for every target. Each operation runs over
   many lane types and sizes with deterministic data, and a hash of the bytes of
   each result is printed, so that a build prints the same lines as GCC 14. The
   lane values keep signed arithmetic inside the range of its type, because a
   signed overflow is undefined and EvoCC traps on it where GCC wraps. */
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

typedef unsigned long long u64;
static u64 rng = 0x9e3779b97f4a7c15ULL;
static u64 next(void)
{
    rng ^= rng >> 12;
    rng ^= rng << 25;
    rng ^= rng >> 27;
    return rng * 0x2545f4914f6cdd1dULL;
}
static u64 acc;
static void mix(const void *p, unsigned n)
{
    const unsigned char *q = p;
    for (unsigned i = 0; i < n; i++)
        acc = (acc ^ q[i]) * 1099511628211ULL;
}
#define MIX(x) mix(&(x), sizeof(x))
static void line(const char *name)
{
    printf("%-14s %016llx\n", name, acc);
    acc = 14695981039346656037ULL;
}

#define LANES(T) ((int)(sizeof(T) / sizeof(((T *)0)[0][0])))
#define ELEM(T) __typeof__(((T *)0)[0][0])
#define MASK(T) __typeof__(*(T *)0 == *(T *)0)

/* name, element, size in bytes, bound of a lane (so that bound * bound fits) */
#define INT_TYPES(X) \
    X(i8x16, signed char, 16, 9) X(u8x16, unsigned char, 16, 255) X(i16x8, short, 16, 180) X(u16x8, unsigned short, 16, 65535) \
    X(i32x4, int, 16, 46340) X(u32x4, unsigned, 16, 65535) X(i64x2, long long, 16, 3037000499LL) X(u64x2, unsigned long long, 16, 65535) \
    X(i8x8, signed char, 8, 9) X(u8x8, unsigned char, 8, 255) X(i16x4, short, 8, 180) X(i32x2, int, 8, 46340) X(u32x2, unsigned, 8, 65535) X(i64x1, long long, 8, 3037000499LL) \
    X(i8x4, signed char, 4, 9) X(i16x2, short, 4, 180) X(i32x1, int, 4, 46340) X(i8x2, signed char, 2, 9) X(i8x1, signed char, 1, 9) \
    X(i32x8, int, 32, 46340) X(i8x32, signed char, 32, 9) X(i16x16, short, 32, 180) X(i32x16, int, 64, 46340) X(i64x8, long long, 64, 3037000499LL)
#define FLT_TYPES(X) \
    X(f32x4, float, 16, 1000) X(f64x2, double, 16, 1000) X(f32x2, float, 8, 1000) X(f64x1, double, 8, 1000) \
    X(f64x4, double, 32, 1000) X(f32x16, float, 64, 1000)
#define ALL_TYPES(X) INT_TYPES(X) FLT_TYPES(X)

#define DECLARE(T, E, B, L) typedef E T __attribute__((vector_size(B)));
ALL_TYPES(DECLARE)
typedef __int128 i128x1 __attribute__((vector_size(16)));
typedef unsigned __int128 u128x1 __attribute__((vector_size(16)));

/* A random vector: lanes in [-bound, bound], or the whole range of an unsigned type. */
#define FILL(T, E, B, L) \
    static T fill_##T(void) { T v; for (int i = 0; i < LANES(T); i++) { \
        long long r = (long long)(next() % (2ULL * (L) + 1)) - (long long)(L); \
        v[i] = (E)((E)-1 > 0 ? (E)next() : (E)r); } return v; }
ALL_TYPES(FILL)
#define FILL_POSITIVE(T, E, B, L) \
    static T positive_##T(void) { T v; for (int i = 0; i < LANES(T); i++) v[i] = (E)(next() % 7 + 1); return v; }
INT_TYPES(FILL_POSITIVE)
#define FILL_COUNT(T, E, B, L) \
    static T count_##T(void) { T v; for (int i = 0; i < LANES(T); i++) v[i] = (E)(next() % (8 * sizeof(E) - 4)); return v; }
INT_TYPES(FILL_COUNT)

/* Arithmetic, comparison, broadcast, compound assignment and element access on every type. */
#define COMMON(T, E, B, L) \
    __attribute__((noinline)) static T add_##T(T a, T b) { return a + b; } \
    __attribute__((noinline)) static T sub_##T(T a, T b) { return a - b; } \
    __attribute__((noinline)) static T mul_##T(T a, T b) { return a * b; } \
    __attribute__((noinline)) static T neg_##T(T a) { return -a; } \
    __attribute__((noinline)) static T pos_##T(T a) { return +a; } \
    __attribute__((noinline)) static MASK(T) eq_##T(T a, T b) { return a == b; } \
    __attribute__((noinline)) static MASK(T) ne_##T(T a, T b) { return a != b; } \
    __attribute__((noinline)) static MASK(T) lt_##T(T a, T b) { return a < b; } \
    __attribute__((noinline)) static MASK(T) le_##T(T a, T b) { return a <= b; } \
    __attribute__((noinline)) static MASK(T) gt_##T(T a, T b) { return a > b; } \
    __attribute__((noinline)) static MASK(T) ge_##T(T a, T b) { return a >= b; } \
    __attribute__((noinline)) static MASK(T) lts_##T(T a, E s) { return a < s; } \
    __attribute__((noinline)) static T addk_##T(T a, E s) { return a + s; } \
    __attribute__((noinline)) static T subk_##T(T a, E s) { return s - a; } \
    __attribute__((noinline)) static T mulk_##T(T a, E s) { return s * a; } \
    __attribute__((noinline)) static T acc_##T(T a, T b) { a += b; a -= b; a *= b; a += b; return a; } \
    __attribute__((noinline)) static E get_##T(T a, int i) { return a[i]; } \
    __attribute__((noinline)) static T set_##T(T a, int i, E x) { a[i] = x; return a; } \
    __attribute__((noinline)) static E first_##T(T a) { return a[0]; } \
    __attribute__((noinline)) static E last_##T(T a) { return a[LANES(T) - 1]; } \
    __attribute__((noinline)) static T put_##T(T a, E x) { a[LANES(T) - 1] = x; a[0] = x; return a; } \
    __attribute__((noinline)) static T pick_##T(int c, T a, T b) { return c ? a : b; } \
    __attribute__((noinline)) static T build_##T(E x, E y) { T v; for (int i = 0; i < LANES(T); i++) v[i] = i & 1 ? x : y; return v; } \
    __attribute__((noinline)) static T sum_##T(const T *p, int n) { T s = {0}; for (int i = 0; i < n; i++) s += p[i]; return s; } \
    __attribute__((noinline)) static T zero_##T(void) { T z = {0}; return z; } \
    static T global_##T; static T table_##T[3]; \
    __attribute__((noinline)) static T globals_##T(T a, int i) { global_##T = a; table_##T[i] = global_##T + table_##T[(i + 1) % 3]; return table_##T[i]; }
ALL_TYPES(COMMON)

#define INTEGER(T, E, B, L) \
    __attribute__((noinline)) static T div_##T(T a, T b) { return a / b; } \
    __attribute__((noinline)) static T rem_##T(T a, T b) { return a % b; } \
    __attribute__((noinline)) static T and_##T(T a, T b) { return a & b; } \
    __attribute__((noinline)) static T or_##T(T a, T b) { return a | b; } \
    __attribute__((noinline)) static T xor_##T(T a, T b) { return a ^ b; } \
    __attribute__((noinline)) static T not_##T(T a) { return ~a; } \
    __attribute__((noinline)) static T shr_##T(T a, T b) { return a >> b; } \
    __attribute__((noinline)) static T shrk_##T(T a, E k) { return a >> k; } \
    __attribute__((noinline)) static T shrc_##T(T a) { return a >> 1; } \
    __attribute__((noinline)) static T andk_##T(T a, E s) { return a & s; } \
    __attribute__((noinline)) static T divk_##T(T a, E s) { return a / s; } \
    __attribute__((noinline)) static T incr_##T(T a) { a += 1; a -= 2; return a; }
INT_TYPES(INTEGER)
/* A left shift of a signed lane stays inside the type for the small lanes and counts that the callers pick. */
#define SHIFT_LEFT(T, E, B, L) \
    __attribute__((noinline)) static T shl_##T(T a, T b) { return a << b; } \
    __attribute__((noinline)) static T shlk_##T(T a, E k) { return a << k; }
INT_TYPES(SHIFT_LEFT)

#define FLOATING(T, E, B, L) \
    __attribute__((noinline)) static T div_##T(T a, T b) { return a / b; } \
    __attribute__((noinline)) static T divk_##T(T a, E s) { return a / s; } \
    __attribute__((noinline)) static T incr_##T(T a) { a += 1; a -= 2; return a; }
FLT_TYPES(FLOATING)

/* Run every operation of one type and hash the results. */
#define RUN_COMMON(T, E, B, L) \
    static void run_##T(void) { \
        T a = fill_##T(), b = fill_##T(), c = fill_##T(); E s = (E)(L) / 3; \
        T r; MASK(T) m; E e; \
        r = add_##T(a, b); MIX(r); r = sub_##T(a, b); MIX(r); r = mul_##T(a, b); MIX(r); r = neg_##T(a); MIX(r); r = pos_##T(a); MIX(r); \
        m = eq_##T(a, b); MIX(m); m = ne_##T(a, b); MIX(m); m = lt_##T(a, b); MIX(m); m = le_##T(a, b); MIX(m); \
        m = gt_##T(a, b); MIX(m); m = ge_##T(a, b); MIX(m); m = eq_##T(a, a); MIX(m); m = lts_##T(a, s); MIX(m); \
        r = addk_##T(a, s); MIX(r); r = subk_##T(a, s); MIX(r); r = mulk_##T(a, s); MIX(r); r = acc_##T(a, b); MIX(r); \
        for (int i = 0; i < LANES(T); i++) { e = get_##T(a, i); MIX(e); r = set_##T(a, i, s); MIX(r); } \
        e = first_##T(a); MIX(e); e = last_##T(b); MIX(e); r = put_##T(c, s); MIX(r); \
        r = pick_##T(1, a, b); MIX(r); r = pick_##T(0, a, b); MIX(r); r = build_##T(s, (E)(s + 1)); MIX(r); \
        T many[3] = {a, b, c}; r = sum_##T(many, 3); MIX(r); r = zero_##T(); MIX(r); \
        r = globals_##T(a, 0); MIX(r); r = globals_##T(b, 1); MIX(r); r = globals_##T(c, 2); MIX(r); r = globals_##T(a, 0); MIX(r); \
        line(#T); \
    }
ALL_TYPES(RUN_COMMON)

#define RUN_INTEGER(T, E, B, L) \
    static void run_integer_##T(void) { \
        T a = fill_##T(), b = positive_##T(), n = count_##T(); T r; E s = (E)(L) / 3; \
        r = div_##T(a, b); MIX(r); r = rem_##T(a, b); MIX(r); r = and_##T(a, b); MIX(r); r = or_##T(a, b); MIX(r); \
        r = xor_##T(a, b); MIX(r); r = not_##T(a); MIX(r); r = shr_##T(a, n); MIX(r); r = shrk_##T(a, 3); MIX(r); \
        r = shrc_##T(a); MIX(r); r = andk_##T(a, s); MIX(r); r = divk_##T(a, 3); MIX(r); r = incr_##T(a); MIX(r); \
        { T p = positive_##T(); r = shl_##T(p, n); MIX(r); r = shlk_##T(p, 1); MIX(r); } \
        line("int " #T); \
    }
INT_TYPES(RUN_INTEGER)

#define RUN_FLOATING(T, E, B, L) \
    static void run_floating_##T(void) { \
        T a = fill_##T(), b = fill_##T(); T r; E s = (E)(L) / 3 + (E)0.5; \
        b += (E)2000; r = div_##T(a, b); MIX(r); r = divk_##T(a, s); MIX(r); r = incr_##T(a); MIX(r); \
        line("flt " #T); \
    }
FLT_TYPES(RUN_FLOATING)

/* Reinterpretation, conversion, shuffles and initializers. */
#define REINTERPRET(A, B) \
    __attribute__((noinline)) static B cast_##A##_##B(A a) { return (B)a; }
REINTERPRET(i32x4, f32x4) REINTERPRET(f32x4, i32x4) REINTERPRET(i64x2, f64x2) REINTERPRET(f64x2, i64x2)
REINTERPRET(u8x16, i32x4) REINTERPRET(i32x2, f32x2) REINTERPRET(f32x2, i32x2) REINTERPRET(i64x1, f64x1) REINTERPRET(f64x1, i64x1)
REINTERPRET(i16x2, i8x4) REINTERPRET(i8x4, i16x2) REINTERPRET(i32x8, i8x32) REINTERPRET(f32x16, i32x16)
#define CONVERT(A, B) \
    __attribute__((noinline)) static B conv_##A##_##B(A a) { return __builtin_convertvector(a, B); }
CONVERT(i32x4, f32x4) CONVERT(f32x4, i32x4) CONVERT(i16x4, i32x4) CONVERT(i32x2, f64x2) CONVERT(f64x2, f32x2) CONVERT(u8x8, i16x8)
CONVERT(f32x2, f64x2) CONVERT(i8x4, i32x4) CONVERT(i32x4, i16x4) CONVERT(i64x2, f64x2) CONVERT(f64x2, i64x2)
#define SHUFFLES(T) \
    __attribute__((noinline)) static T shuf1_##T(T a, T m) { return __builtin_shuffle(a, m); } \
    __attribute__((noinline)) static T shuf2_##T(T a, T b, T m) { return __builtin_shuffle(a, b, m); }
SHUFFLES(i8x16) SHUFFLES(i16x8) SHUFFLES(i32x4) SHUFFLES(u32x4) SHUFFLES(i64x2) SHUFFLES(i8x8) SHUFFLES(i16x4) SHUFFLES(i32x2) SHUFFLES(i32x8)
__attribute__((noinline)) static f32x4 shuf_f32x4(f32x4 a, f32x4 b) { return __builtin_shufflevector(a, b, 4, 1, 6, 3); }
__attribute__((noinline)) static i32x4 shuf_i32x4(i32x4 a, i32x4 b) { return __builtin_shufflevector(a, b, 3, 2, 5, 4); }
__attribute__((noinline)) static i8x8 shuf_i8x8(i8x8 a, i8x8 b) { return __builtin_shufflevector(a, b, 0, 15, 2, 13, 4, 11, 6, 9); }
__attribute__((noinline)) static f64x2 shuf_f64x2(f64x2 a, f64x2 b) { return __builtin_shufflevector(a, b, 1, 2); }
__attribute__((noinline)) static i32x2 shuf_low(i32x4 a) { return __builtin_shufflevector(a, a, 2, 3); }
__attribute__((noinline)) static i32x4 shuf_wide(i32x2 a, i32x2 b) { return __builtin_shufflevector(a, b, 0, 1, 2, 3); }
__attribute__((noinline)) static i32x4 literal_i32x4(int x) { return (i32x4){1, x, 3, x + 1}; }
__attribute__((noinline)) static f64x2 literal_f64x2(double x) { return (f64x2){x, 2.5}; }
__attribute__((noinline)) static i8x8 literal_i8x8(signed char x) { return (i8x8){1, 2, 3, 4, 5, 6, 7, x}; }
__attribute__((noinline)) static i16x2 literal_i16x2(short x) { return (i16x2){x, -2}; }
__attribute__((noinline)) static i32x8 literal_i32x8(int x) { return (i32x8){x, 1, 2, 3, 4, 5, 6}; }
__attribute__((noinline)) static i128x1 literal_i128(__int128 x) { return (i128x1){x}; }
static const i32x4 constant_i32x4 = {10, 20, 30, 40};
static const f32x4 constant_f32x4 = {0.5f, 1.5f, -2.5f, 8.0f};

static void run_forms(void)
{
    i32x4 a = fill_i32x4(), b = fill_i32x4();
    f32x4 fa = fill_f32x4();
    i32x2 c2 = fill_i32x2();
    i32x4 r4; f32x4 rf; i32x2 r2; f64x2 rd; i8x8 r8; i32x8 r32;
    { f32x4 x = cast_i32x4_f32x4(a); MIX(x); i32x4 y = cast_f32x4_i32x4(fa); MIX(y); }
    { f64x2 x = cast_i64x2_f64x2(fill_i64x2()); MIX(x); i64x2 y = cast_f64x2_i64x2(fill_f64x2()); MIX(y); }
    { i32x4 x = cast_u8x16_i32x4(fill_u8x16()); MIX(x); f32x2 y = cast_i32x2_f32x2(c2); MIX(y); i32x2 z = cast_f32x2_i32x2(fill_f32x2()); MIX(z); }
    { f64x1 x = cast_i64x1_f64x1(fill_i64x1()); MIX(x); i64x1 y = cast_f64x1_i64x1(fill_f64x1()); MIX(y); }
    { i8x4 x = cast_i16x2_i8x4(fill_i16x2()); MIX(x); i16x2 y = cast_i8x4_i16x2(fill_i8x4()); MIX(y); }
    { i8x32 x = cast_i32x8_i8x32(fill_i32x8()); MIX(x); i32x16 y = cast_f32x16_i32x16(fill_f32x16()); MIX(y); }
    { f32x4 x = conv_i32x4_f32x4(a); MIX(x); i32x4 y = conv_f32x4_i32x4(fa); MIX(y); i32x4 z = conv_i16x4_i32x4(fill_i16x4()); MIX(z); }
    { f64x2 x = conv_i32x2_f64x2(c2); MIX(x); f32x2 y = conv_f64x2_f32x2(fill_f64x2()); MIX(y); i16x8 z = conv_u8x8_i16x8(fill_u8x8()); MIX(z); }
    { f64x2 x = conv_f32x2_f64x2(fill_f32x2()); MIX(x); i32x4 y = conv_i8x4_i32x4(fill_i8x4()); MIX(y); i16x4 z = conv_i32x4_i16x4(a); MIX(z); }
    { f64x2 x = conv_i64x2_f64x2(fill_i64x2()); MIX(x); i64x2 y = conv_f64x2_i64x2(fill_f64x2()); MIX(y); }
    line("cast convert");
    { i8x16 m = fill_i8x16(); for (int i = 0; i < 16; i++) m[i] &= 15; i8x16 x = shuf1_i8x16(fill_i8x16(), m); MIX(x);
      for (int i = 0; i < 16; i++) m[i] &= 31; i8x16 p = fill_i8x16(), q = fill_i8x16(); x = shuf2_i8x16(p, q, m); MIX(x); }
    { i16x8 m = fill_i16x8(); for (int i = 0; i < 8; i++) m[i] &= 7; i16x8 x = shuf1_i16x8(fill_i16x8(), m); MIX(x);
      for (int i = 0; i < 8; i++) m[i] &= 15; i16x8 p = fill_i16x8(), q = fill_i16x8(); x = shuf2_i16x8(p, q, m); MIX(x); }
    { i32x4 m = fill_i32x4(); for (int i = 0; i < 4; i++) m[i] &= 3; r4 = shuf1_i32x4(a, m); MIX(r4);
      for (int i = 0; i < 4; i++) m[i] &= 7; r4 = shuf2_i32x4(a, b, m); MIX(r4); }
    { u32x4 m = {3, 1, 0, 2}; u32x4 x = shuf1_u32x4(fill_u32x4(), m); MIX(x); u32x4 m2 = {7, 1, 4, 2}; u32x4 p = fill_u32x4(), q = fill_u32x4(); x = shuf2_u32x4(p, q, m2); MIX(x); }
    { i64x2 m = fill_i64x2(); for (int i = 0; i < 2; i++) m[i] &= 1; i64x2 x = shuf1_i64x2(fill_i64x2(), m); MIX(x);
      for (int i = 0; i < 2; i++) m[i] += 2; i64x2 p = fill_i64x2(), q = fill_i64x2(); x = shuf2_i64x2(p, q, m); MIX(x); }
    { i8x8 m = fill_i8x8(); for (int i = 0; i < 8; i++) m[i] &= 7; r8 = shuf1_i8x8(fill_i8x8(), m); MIX(r8); }
    { i16x4 m = fill_i16x4(); for (int i = 0; i < 4; i++) m[i] &= 3; i16x4 x = shuf1_i16x4(fill_i16x4(), m); MIX(x); }
    { i32x2 m = fill_i32x2(); for (int i = 0; i < 2; i++) m[i] &= 1; r2 = shuf1_i32x2(c2, m); MIX(r2); }
    { i32x8 m = fill_i32x8(); for (int i = 0; i < 8; i++) m[i] &= 7; r32 = shuf1_i32x8(fill_i32x8(), m); MIX(r32); }
    { f32x4 q = fill_f32x4(); rf = shuf_f32x4(fa, q); MIX(rf); } r4 = shuf_i32x4(a, b); MIX(r4); { i8x8 p = fill_i8x8(), q = fill_i8x8(); r8 = shuf_i8x8(p, q); MIX(r8); }
    { f64x2 p = fill_f64x2(), q = fill_f64x2(); rd = shuf_f64x2(p, q); MIX(rd); } r2 = shuf_low(a); MIX(r2); { i32x2 q = fill_i32x2(); r4 = shuf_wide(c2, q); MIX(r4); }
    line("shuffle");
    r4 = literal_i32x4(7); MIX(r4); rd = literal_f64x2(1.25); MIX(rd); r8 = literal_i8x8(-5); MIX(r8);
    { i16x2 x = literal_i16x2(9); MIX(x); i32x8 y = literal_i32x8(11); MIX(y); i128x1 z = literal_i128(((__int128)1 << 100) + 12345); MIX(z); }
    MIX(constant_i32x4); MIX(constant_f32x4);
    line("literals");
    { i128x1 x = {0}; u128x1 y = {0}; x[0] = ((__int128)next() << 64) | next(); y[0] = x[0]; y = y + y; x = x - x; MIX(x); MIX(y);
      i128x1 z = {x[0] + 5}; z += z; MIX(z); }
    line("int128");
}

/* The boundary: a vector as a parameter, a result, a record member and a variadic argument. */
#define BOUNDARY(T, E, B, L) \
    struct R1_##T { T m; }; struct R2_##T { T m; int x; }; struct R3_##T { int x; T m; }; \
    struct R4_##T { T a, b; }; struct R5_##T { char c; T m[2]; }; struct R6_##T { char c; T m; }; \
    __attribute__((noinline)) static T pass_##T(T a) { return a; } \
    __attribute__((noinline)) static T mixed_##T(int i, T a, double d, T b, long l, float f, T c) { return a + b + c + (E)(i + l + (long)d + (long)f); } \
    __attribute__((noinline)) static T ten_##T(T a1, T a2, T a3, T a4, T a5, T a6, T a7, T a8, T a9, T a10, T a11) \
    { return a1 + a2 + a3 + a4 + a5 + a6 + a7 + a8 + a9 + a10 + a11; } \
    __attribute__((noinline)) static T stack_##T(long l1, long l2, long l3, long l4, long l5, long l6, long l7, T a, long x, T b) { return a + b + (E)(l1 + l7 + x); } \
    __attribute__((noinline)) static struct R1_##T r1_##T(struct R1_##T r) { return r; } \
    __attribute__((noinline)) static struct R2_##T r2_##T(struct R2_##T r) { r.x += 1; return r; } \
    __attribute__((noinline)) static struct R3_##T r3_##T(struct R3_##T r) { r.x += 2; return r; } \
    __attribute__((noinline)) static struct R4_##T r4_##T(struct R4_##T r) { T t = r.a; r.a = r.b; r.b = t; return r; } \
    __attribute__((noinline)) static struct R5_##T r5_##T(struct R5_##T r) { r.c += 1; T t = r.m[0]; r.m[0] = r.m[1]; r.m[1] = t; return r; } \
    __attribute__((noinline)) static struct R6_##T r6_##T(struct R6_##T r, struct R1_##T q) { r.m += q.m; return r; } \
    __attribute__((noinline)) static T variadic_##T(int n, ...) { va_list ap; va_start(ap, n); T s = {0}; for (int i = 0; i < n; i++) { if (i & 1) { int k = va_arg(ap, int); s += (E)k; } else s += va_arg(ap, T); } va_end(ap); return s; } \
    __attribute__((noinline)) static T indirect_##T(T (*f)(T), T a) { return f(a) + a; } \
    __attribute__((noinline)) static T live_##T(T a, T b, T c) { T x = pass_##T(a), y = pass_##T(b), z = pass_##T(c); T w = x + y + z; return pass_##T(w) + x + y + z; } \
    static void run_boundary_##T(void) { \
        T a = fill_##T(), b = fill_##T(), c = fill_##T(); T r; \
        r = pass_##T(a); MIX(r); r = mixed_##T(1, a, 2.0, b, 3, 4.0f, c); MIX(r); \
        r = ten_##T(a, b, c, a, b, c, a, b, c, a, b); MIX(r); r = stack_##T(1, 2, 3, 4, 5, 6, 7, a, 8, b); MIX(r); \
        { struct R1_##T x = {a}; x = r1_##T(x); MIX(x.m); } { struct R2_##T x = {a, 5}; x = r2_##T(x); MIX(x.m); MIX(x.x); } \
        { struct R3_##T x = {6, b}; x = r3_##T(x); MIX(x.x); MIX(x.m); } { struct R4_##T x = {a, b}; x = r4_##T(x); MIX(x.a); MIX(x.b); } \
        { struct R5_##T x = {7, {a, b}}; x = r5_##T(x); MIX(x.c); MIX(x.m[0]); MIX(x.m[1]); } \
        { struct R6_##T x = {8, c}; struct R1_##T q = {a}; x = r6_##T(x, q); MIX(x.c); MIX(x.m); } \
        r = variadic_##T(3, a, 4, b); MIX(r); r = variadic_##T(1, c); MIX(r); r = indirect_##T(pass_##T, a); MIX(r); r = live_##T(a, b, c); MIX(r); \
        line("abi " #T); \
    }
ALL_TYPES(BOUNDARY)

int main(void)
{
    acc = 14695981039346656037ULL;
#define CALL_RUN(T, E, B, L) run_##T();
    ALL_TYPES(CALL_RUN)
#define CALL_INT(T, E, B, L) run_integer_##T();
    INT_TYPES(CALL_INT)
#define CALL_FLT(T, E, B, L) run_floating_##T();
    FLT_TYPES(CALL_FLT)
    run_forms();
#define CALL_BOUNDARY(T, E, B, L) run_boundary_##T();
    ALL_TYPES(CALL_BOUNDARY)
    return 0;
}
