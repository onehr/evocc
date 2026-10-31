/* The unit under test for binary16. EvoCC compiles it. It includes no system
 * header. */
#include "half.h"

void hf_widen(const _Float16 *in, float *out, int n)
{
    for (int i = 0; i < n; i++) {
        out[i] = in[i];
    }
}

void hf_widen_double(const _Float16 *in, double *out, int n)
{
    for (int i = 0; i < n; i++) {
        out[i] = in[i];
    }
}

void hf_narrow(const float *in, _Float16 *out, int n)
{
    for (int i = 0; i < n; i++) {
        out[i] = (_Float16)in[i];
    }
}

void hf_narrow_double(const double *in, _Float16 *out, int n)
{
    for (int i = 0; i < n; i++) {
        out[i] = (_Float16)in[i];
    }
}

void hf_from_int(const int *in, _Float16 *out, int n)
{
    for (int i = 0; i < n; i++) {
        out[i] = (_Float16)in[i];
    }
}

void hf_from_unsigned(const unsigned *in, _Float16 *out, int n)
{
    for (int i = 0; i < n; i++) {
        out[i] = (_Float16)in[i];
    }
}

/* The sum is a binary32 sum rounded once to binary16. */
void hf_add(const _Float16 *a, const _Float16 *b, _Float16 *out, int n)
{
    for (int i = 0; i < n; i++) {
        out[i] = a[i] + b[i];
    }
}

void hf_scale(_Float16 *p, float k)
{
    *p = *p * k;
}
