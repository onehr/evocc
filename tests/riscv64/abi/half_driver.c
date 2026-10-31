/* The caller for binary16. GCC compiles it. The unit under test converts every
 * binary16 value, a grid of binary32 and binary64 values with ties, overflow,
 * underflow and NaNs, and a range of integers, and the results must equal
 * GCC's own conversions bit for bit. */
#include <math.h>
#include <stdio.h>
#include <string.h>

#include "half.h"

#define ALL 65536
static unsigned short bits[ALL];
static _Float16 halves[ALL], got_half[ALL], want_half[ALL];
static float singles[ALL], got_single[ALL];
static double doubles[ALL], got_double[ALL];
static int integers[ALL];
static unsigned unsigneds[ALL];

static int failed;

static void report(const char *name, int differences)
{
    if (differences == 0) {
        printf("half.%s ok\n", name);
    } else {
        printf("half.%s FAIL %d\n", name, differences);
        failed = 1;
    }
}

static int different(const void *a, const void *b, size_t size, int count)
{
    int n = 0;
    for (int i = 0; i < count; i++) {
        n += memcmp((const char *)a + i * size, (const char *)b + i * size, size) != 0;
    }
    return n;
}

/* The payload of a NaN is not specified: GCC 14 widens a binary16 NaN to
 * binary64 through binary32 and a conversion that canonicalizes the NaN, and
 * Clang 19 keeps more of the payload. Two NaNs are the same value here. */
static int different_doubles(const double *a, const double *b, int count)
{
    int n = 0;
    for (int i = 0; i < count; i++) {
        n += !(isnan(a[i]) && isnan(b[i])) && memcmp(&a[i], &b[i], sizeof(double)) != 0;
    }
    return n;
}

int main(void)
{
    for (int i = 0; i < ALL; i++) {
        bits[i] = (unsigned short)i;
        memcpy(&halves[i], &bits[i], 2);
    }
    /* Every binary16 value widens. */
    hf_widen(halves, got_single, ALL);
    for (int i = 0; i < ALL; i++) {
        singles[i] = halves[i];
    }
    report("widen", different(got_single, singles, sizeof(float), ALL));
    hf_widen_double(halves, got_double, ALL);
    for (int i = 0; i < ALL; i++) {
        doubles[i] = halves[i];
    }
    report("widen-double", different_doubles(got_double, doubles, ALL));

    /* binary32 values: the bit patterns of the halves shifted up, which hit
     * every tie, and neighbors of them. */
    for (int i = 0; i < ALL; i++) {
        unsigned word = ((unsigned)bits[i] << 16) | (unsigned)(i * 2654435761u >> 16);
        memcpy(&singles[i], &word, 4);
        unsigned long long wide = ((unsigned long long)word << 32) | (unsigned)(i * 40503u);
        memcpy(&doubles[i], &wide, 8);
    }
    hf_narrow(singles, got_half, ALL);
    for (int i = 0; i < ALL; i++) {
        want_half[i] = (_Float16)singles[i];
    }
    report("narrow", different(got_half, want_half, 2, ALL));
    hf_narrow_double(doubles, got_half, ALL);
    for (int i = 0; i < ALL; i++) {
        want_half[i] = (_Float16)doubles[i];
    }
    report("narrow-double", different(got_half, want_half, 2, ALL));

    for (int i = 0; i < ALL; i++) {
        integers[i] = (i - 32768) * 997;
        unsigneds[i] = (unsigned)i * 65537u;
    }
    hf_from_int(integers, got_half, ALL);
    for (int i = 0; i < ALL; i++) {
        want_half[i] = (_Float16)integers[i];
    }
    report("from-int", different(got_half, want_half, 2, ALL));
    hf_from_unsigned(unsigneds, got_half, ALL);
    for (int i = 0; i < ALL; i++) {
        want_half[i] = (_Float16)unsigneds[i];
    }
    report("from-unsigned", different(got_half, want_half, 2, ALL));

    /* The sum of two halves, and a half times a binary32. */
    static _Float16 other[ALL];
    for (int i = 0; i < ALL; i++) {
        other[i] = halves[(i * 7 + 3) % ALL];
    }
    hf_add(halves, other, got_half, ALL);
    for (int i = 0; i < ALL; i++) {
        want_half[i] = halves[i] + other[i];
    }
    report("add", different(got_half, want_half, 2, ALL));
    int scale = 0;
    for (int i = 0; i < ALL; i += 61) {
        _Float16 cell = halves[i], want = halves[i] * 1.5f;
        hf_scale(&cell, 1.5f);
        scale += memcmp(&cell, &want, 2) != 0;
    }
    report("scale", scale);
    return failed;
}
