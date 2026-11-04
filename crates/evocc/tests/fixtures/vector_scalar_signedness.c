/* A non-constant scalar operand with the width of the lane and the other signedness
 * (M6c, item 2e): GCC 14 converts it to the lane type. */
#include <stdio.h>
typedef signed char v16s __attribute__((vector_size(16)));
typedef short v8s __attribute__((vector_size(16)));
typedef int v4i __attribute__((vector_size(16)));
typedef long long v2l __attribute__((vector_size(16)));
typedef int v2i __attribute__((vector_size(8)));
static unsigned long long fnv(unsigned long long h, const void *p, unsigned n) {
    const unsigned char *b = p;
    for (unsigned i = 0; i < n; i++) h = (h ^ b[i]) * 1099511628211ull;
    return h;
}
#define FORMS(V, N, U) \
    __attribute__((noinline)) V N##_add(V a, U n) { return a + n; } \
    __attribute__((noinline)) V N##_sub(V a, U n) { return a - n; } \
    __attribute__((noinline)) V N##_mul(V a, U n) { return a * n; } \
    __attribute__((noinline)) V N##_and(V a, U n) { return a & n; } \
    __attribute__((noinline)) V N##_or(V a, U n) { return a | n; } \
    __attribute__((noinline)) V N##_xor(V a, U n) { return a ^ n; } \
    __attribute__((noinline)) V N##_first(V a, U n) { return n ^ a; } \
    __attribute__((noinline)) V N##_assign(V a, U n) { a += n; a ^= n; return a; }
FORMS(v16s, a, unsigned char) FORMS(v8s, b, unsigned short) FORMS(v4i, c, unsigned) FORMS(v2l, d, unsigned long long) FORMS(v2i, e, unsigned)
#define RUN(V, N, U) { \
    V x, r; unsigned char *raw = (unsigned char *)&x; unsigned long long h = 14695981039346656037ull; \
    for (unsigned q = 0; q < sizeof x; q++) raw[q] = (unsigned char)(q * 2 + 5); \
    U values[3] = {3, (U)-1, 2}; \
    for (int c = 0; c < 3; c++) { \
        r = N##_add(x, values[c]); h = fnv(h, &r, sizeof r); r = N##_sub(x, values[c]); h = fnv(h, &r, sizeof r); \
        r = N##_mul(x, values[c]); h = fnv(h, &r, sizeof r); r = N##_and(x, values[c]); h = fnv(h, &r, sizeof r); \
        r = N##_or(x, values[c]); h = fnv(h, &r, sizeof r); r = N##_xor(x, values[c]); h = fnv(h, &r, sizeof r); \
        r = N##_first(x, values[c]); h = fnv(h, &r, sizeof r); r = N##_assign(x, values[c]); h = fnv(h, &r, sizeof r); \
    } \
    printf("%s %016llx\n", #V, h); }
int main(void) {
    RUN(v16s, a, unsigned char) RUN(v8s, b, unsigned short) RUN(v4i, c, unsigned) RUN(v2l, d, unsigned long long)
    RUN(v2i, e, unsigned)
    return 0;
}
