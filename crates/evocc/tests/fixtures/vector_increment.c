/* ++ and -- on a vector (M6c, item 2d): one is added to or taken from every lane; a
 * postfix operator gives the old value. */
#include <stdio.h>
typedef signed char v16s __attribute__((vector_size(16)));
typedef unsigned char v16u __attribute__((vector_size(16)));
typedef short v8s __attribute__((vector_size(16)));
typedef int v4i __attribute__((vector_size(16)));
typedef unsigned v4u __attribute__((vector_size(16)));
typedef long long v2l __attribute__((vector_size(16)));
typedef float v4f __attribute__((vector_size(16)));
typedef double v2d __attribute__((vector_size(16)));
typedef __int128 v1x __attribute__((vector_size(16)));
typedef int v2i __attribute__((vector_size(8)));
typedef int v8i __attribute__((vector_size(32)));
static unsigned long long fnv(unsigned long long h, const void *p, unsigned n) {
    const unsigned char *b = p;
    for (unsigned i = 0; i < n; i++) h = (h ^ b[i]) * 1099511628211ull;
    return h;
}
struct holder { char tag; v4i v; };
#define FORMS(V, N) \
    __attribute__((noinline)) V N##_pre_inc(V a) { ++a; return a; } \
    __attribute__((noinline)) V N##_post_inc(V a) { a++; return a; } \
    __attribute__((noinline)) V N##_pre_dec(V a) { --a; return a; } \
    __attribute__((noinline)) V N##_post_dec(V a) { a--; return a; } \
    __attribute__((noinline)) V N##_old_inc(V a, V *after) { V old = a++; *after = a; return old; } \
    __attribute__((noinline)) V N##_new_inc(V a, V *after) { V now = ++a; *after = a; return now; } \
    __attribute__((noinline)) V N##_old_dec(V a, V *after) { V old = a--; *after = a; return old; } \
    __attribute__((noinline)) V N##_new_dec(V a, V *after) { V now = --a; *after = a; return now; } \
    __attribute__((noinline)) V N##_pointer(V *p) { (*p)++; ++*p; (*p)--; return *p; }
FORMS(v16s, a) FORMS(v16u, b) FORMS(v8s, c) FORMS(v4i, d) FORMS(v4u, e) FORMS(v2l, f) FORMS(v4f, g) FORMS(v2d, h) FORMS(v1x, i)
FORMS(v2i, j) FORMS(v8i, k)
__attribute__((noinline)) int member_and_array(struct holder *h, v4i *arr, int i) { h->v++; arr[i]--; --arr[i + 1]; return h->v[0] + arr[i][1] + arr[i + 1][2]; }
#define RUN(V, N) { \
    V x, r, after; unsigned char *raw = (unsigned char *)&x; unsigned long long h = 14695981039346656037ull; \
    for (unsigned q = 0; q < sizeof x; q++) raw[q] = (unsigned char)(q * 3 + 9); \
    r = N##_pre_inc(x); h = fnv(h, &r, sizeof r); r = N##_post_inc(x); h = fnv(h, &r, sizeof r); \
    r = N##_pre_dec(x); h = fnv(h, &r, sizeof r); r = N##_post_dec(x); h = fnv(h, &r, sizeof r); \
    r = N##_old_inc(x, &after); h = fnv(h, &r, sizeof r); h = fnv(h, &after, sizeof after); \
    r = N##_new_inc(x, &after); h = fnv(h, &r, sizeof r); h = fnv(h, &after, sizeof after); \
    r = N##_old_dec(x, &after); h = fnv(h, &r, sizeof r); h = fnv(h, &after, sizeof after); \
    r = N##_new_dec(x, &after); h = fnv(h, &r, sizeof r); h = fnv(h, &after, sizeof after); \
    r = N##_pointer(&x); h = fnv(h, &r, sizeof r); \
    printf("%s %016llx\n", #V, h); }
int main(void) {
    RUN(v16s, a) RUN(v16u, b) RUN(v8s, c) RUN(v4i, d) RUN(v4u, e) RUN(v2l, f) RUN(v4f, g) RUN(v2d, h) RUN(v1x, i) RUN(v2i, j) RUN(v8i, k)
    struct holder hd = {1, {10, 20, 30, 40}};
    v4i arr[3] = {{1, 2, 3, 4}, {5, 6, 7, 8}, {9, 10, 11, 12}};
    printf("member %d\n", member_and_array(&hd, arr, 1));
    return 0;
}
