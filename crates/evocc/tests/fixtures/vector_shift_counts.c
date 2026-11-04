/* A shift of a vector by a scalar count of any integer type (M6c, item 2a). The count
 * stays below the lane width, because a larger count differs between compilers. */
#include <stdio.h>
typedef signed char v16s __attribute__((vector_size(16)));
typedef unsigned char v16u __attribute__((vector_size(16)));
typedef short v8s __attribute__((vector_size(16)));
typedef unsigned short v8u __attribute__((vector_size(16)));
typedef int v4i __attribute__((vector_size(16)));
typedef unsigned v4u __attribute__((vector_size(16)));
typedef long long v2l __attribute__((vector_size(16)));
typedef unsigned long long v2u __attribute__((vector_size(16)));
typedef signed char v8c __attribute__((vector_size(8)));
typedef int v2i __attribute__((vector_size(8)));
typedef unsigned short v32u __attribute__((vector_size(64)));

static unsigned long long fnv(unsigned long long h, const void *p, unsigned n) {
    const unsigned char *b = p;
    for (unsigned i = 0; i < n; i++) h = (h ^ b[i]) * 1099511628211ull;
    return h;
}
#define COUNT_FORMS(V, N, T, TN) \
    __attribute__((noinline)) V N##_shl_##TN(V a, T n) { return a << n; } \
    __attribute__((noinline)) V N##_shr_##TN(V a, T n) { return a >> n; } \
    __attribute__((noinline)) V N##_shla_##TN(V a, T n) { a <<= n; return a; } \
    __attribute__((noinline)) V N##_shra_##TN(V a, T n) { a >>= n; return a; }
#define ALL_COUNTS(V, N) \
    COUNT_FORMS(V, N, signed char, sc) COUNT_FORMS(V, N, unsigned char, uc) COUNT_FORMS(V, N, short, ss) \
    COUNT_FORMS(V, N, unsigned short, us) COUNT_FORMS(V, N, int, si) COUNT_FORMS(V, N, unsigned, ui) \
    COUNT_FORMS(V, N, long, sl) COUNT_FORMS(V, N, unsigned long, ul) COUNT_FORMS(V, N, long long, sll) \
    COUNT_FORMS(V, N, unsigned long long, ull)
ALL_COUNTS(v16s, a) ALL_COUNTS(v16u, b) ALL_COUNTS(v8s, c) ALL_COUNTS(v8u, d) ALL_COUNTS(v4i, e) ALL_COUNTS(v4u, f)
ALL_COUNTS(v2l, g) ALL_COUNTS(v2u, h) ALL_COUNTS(v8c, i) ALL_COUNTS(v2i, j) ALL_COUNTS(v32u, k)

/* A left shift of a signed lane can overflow, so only the unsigned vectors run it. */
#define STEP(V, N, TN, T) \
    if (left) { r = N##_shl_##TN(x, (T)counts[c]); h = fnv(h, &r, sizeof r); r = N##_shla_##TN(x, (T)counts[c]); h = fnv(h, &r, sizeof r); } \
    r = N##_shr_##TN(x, (T)counts[c]); h = fnv(h, &r, sizeof r); r = N##_shra_##TN(x, (T)counts[c]); h = fnv(h, &r, sizeof r);
#define RUN(V, N, W, LEFT) { \
    V x, r; unsigned char *raw = (unsigned char *)&x; unsigned long long h = 14695981039346656037ull; int left = (LEFT); \
    for (unsigned q = 0; q < sizeof x; q++) raw[q] = (unsigned char)(q * 37 + 11) ^ 0x80; \
    int counts[4] = {0, 1, W / 2, W - 1}; \
    for (int c = 0; c < 4; c++) { \
        STEP(V, N, sc, signed char) STEP(V, N, uc, unsigned char) STEP(V, N, ss, short) STEP(V, N, us, unsigned short) \
        STEP(V, N, si, int) STEP(V, N, ui, unsigned) STEP(V, N, sl, long) STEP(V, N, ul, unsigned long) \
        STEP(V, N, sll, long long) STEP(V, N, ull, unsigned long long) \
    } \
    printf("%s %016llx\n", #V, h); }
int main(void) {
    RUN(v16s, a, 8, 0) RUN(v16u, b, 8, 1) RUN(v8s, c, 16, 0) RUN(v8u, d, 16, 1) RUN(v4i, e, 32, 0) RUN(v4u, f, 32, 1)
    RUN(v2l, g, 64, 0) RUN(v2u, h, 64, 1) RUN(v8c, i, 8, 0) RUN(v2i, j, 32, 0) RUN(v32u, k, 16, 1)
    return 0;
}
