/* The address of a vector element (M6c, item 2c): a pointer to the lane type. */
#include <stdio.h>
typedef int v4i __attribute__((vector_size(16)));
typedef double v2d __attribute__((vector_size(16)));
typedef signed char v16s __attribute__((vector_size(16)));
typedef long long v4l __attribute__((vector_size(32)));
typedef __int128 v1x __attribute__((vector_size(16)));
struct holder { char tag; v4i v; };
v4i global_vector = {10, 20, 30, 40};
v4i vector_array[3] = {{1, 2, 3, 4}, {5, 6, 7, 8}, {9, 10, 11, 12}};
__attribute__((noinline)) int *through_pointer(v4i *p, int i) { return &(*p)[i]; }
__attribute__((noinline)) int *through_member(struct holder *h, int i) { return &h->v[i]; }
__attribute__((noinline)) int *through_global(int i) { return &global_vector[i]; }
__attribute__((noinline)) int *through_array(int row, int i) { return &vector_array[row][i]; }
__attribute__((noinline)) const int *through_const(const v4i *p, int i) { return &(*p)[i]; }
__attribute__((noinline)) double *through_double(v2d *p, int i) { return &(*p)[i]; }
__attribute__((noinline)) signed char *through_bytes(v16s *p, int i) { return &(*p)[i]; }
__attribute__((noinline)) long long *through_wide(v4l *p, int i) { return &(*p)[i]; }
__attribute__((noinline)) __int128 *through_int128(v1x *p) { return &(*p)[0]; }
__attribute__((noinline)) int local_store(int i, int value) {
    v4i v = {1, 2, 3, 4};
    int *q = &v[i];
    *q = value;
    q[0] += 1;
    return v[0] * 1000 + v[1] * 100 + v[2] * 10 + v[3];
}
__attribute__((noinline)) long distance(v4i *p) { return &(*p)[3] - &(*p)[1]; }
__attribute__((noinline)) int walk(v4i *p) { int sum = 0; for (int *q = &(*p)[0]; q != &(*p)[0] + 4; q++) sum = sum * 3 + *q; return sum; }
int main(void) {
    v4i v = {1, 2, 3, 4};
    struct holder h = {7, {5, 6, 7, 8}};
    v2d d = {1.5, 2.5};
    v16s b = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
    v4l l = {100, 200, 300, 400};
    v1x x = {12345};
    *through_pointer(&v, 2) = 33;
    *through_member(&h, 1) += 60;
    *through_global(3) = 44;
    *through_array(1, 2) = 66;
    *through_double(&d, 1) *= 2;
    *through_bytes(&b, 15) = -1;
    *through_wide(&l, 2) += 5;
    *through_int128(&x) += 1;
    printf("pointer %d %d %d %d\n", v[0], v[1], v[2], v[3]);
    printf("member %d %d %d %d\n", h.v[0], h.v[1], h.v[2], h.v[3]);
    printf("global %d %d %d %d\n", global_vector[0], global_vector[1], global_vector[2], global_vector[3]);
    printf("array %d %d %d %d\n", vector_array[1][0], vector_array[1][1], vector_array[1][2], vector_array[1][3]);
    printf("const %d %d\n", *through_const(&v, 0), *through_const(&v, 2));
    printf("double %.2f %.2f\n", d[0], d[1]);
    printf("bytes %d %d\n", b[14], b[15]);
    printf("wide %lld %lld %lld %lld\n", l[0], l[1], l[2], l[3]);
    printf("int128 %lld\n", (long long)x[0]);
    printf("local %d %d %d\n", local_store(0, 9), local_store(1, 9), local_store(3, 9));
    printf("distance %ld walk %d\n", distance(&v), walk(&v));
    printf("sizes %d %d %d\n", (int)sizeof(&v[0]), (int)sizeof(*&v[0]), (int)sizeof(&d[1]));
    return 0;
}
