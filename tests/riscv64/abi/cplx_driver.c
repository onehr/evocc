/* The caller for complex multiplication and division. GCC compiles it. For
 * every pair of a grid of values, finite and special, the result of the unit
 * under test must equal the result of libgcc's helper bit for bit. The helper
 * is the reference because GCC and Clang expand the operator inline in
 * different ways at -O2 and call the helper only for some operands. */
#include <math.h>
#include <stdio.h>
#include <string.h>

#include "cplx.h"

double _Complex __muldc3(double, double, double, double);
double _Complex __divdc3(double, double, double, double);
float _Complex __mulsc3(float, float, float, float);
float _Complex __divsc3(float, float, float, float);

static const double grid[][2] = {
    {1, 2},         {3, -4},         {0, 0},          {-0.0, 5},       {INFINITY, 1},
    {NAN, 2},       {1e300, 1e300},  {1e-300, -1e-300}, {INFINITY, NAN}, {1, INFINITY},
    {0.5, -0.25},   {-7, 0.125},
};
#define COUNT (sizeof grid / sizeof grid[0])

static int failed;

static void report(const char *name, int differences)
{
    if (differences == 0) {
        printf("cplx.%s ok\n", name);
    } else {
        printf("cplx.%s FAIL %d\n", name, differences);
        failed = 1;
    }
}

#define SAME(x, y) (memcmp(&(x), &(y), sizeof(x)) == 0)

#define CHECK_KIND(NAME, TYPE, CALLEE_MUL, CALLEE_DIV, HELPER_MUL, HELPER_DIV)              \
    static void check_##NAME(void)                                                          \
    {                                                                                       \
        const volatile double(*values)[2] = (const volatile double(*)[2])grid;              \
        int mul = 0, div = 0;                                                               \
        for (unsigned i = 0; i < COUNT; i++) {                                              \
            for (unsigned j = 0; j < COUNT; j++) {                                          \
                TYPE ar = values[i][0], ai = values[i][1];                                  \
                TYPE br = values[j][0], bi = values[j][1];                                  \
                TYPE _Complex a = __builtin_complex(ar, ai);                                \
                TYPE _Complex b = __builtin_complex(br, bi);                                \
                TYPE _Complex want = HELPER_MUL(ar, ai, br, bi), got = CALLEE_MUL(a, b);    \
                mul += !SAME(want, got);                                                    \
                want = HELPER_DIV(ar, ai, br, bi);                                          \
                got = CALLEE_DIV(a, b);                                                     \
                div += !SAME(want, got);                                                    \
            }                                                                               \
        }                                                                                   \
        report("mul-" #NAME, mul);                                                          \
        report("div-" #NAME, div);                                                          \
    }

CHECK_KIND(double, double, cx_mul_double, cx_div_double, __muldc3, __divdc3)
CHECK_KIND(float, float, cx_mul_float, cx_div_float, __mulsc3, __divsc3)

int main(void)
{
    check_double();
    check_float();
    return failed;
}
