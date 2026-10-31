/* The unit under test for complex multiplication and division. EvoCC
 * compiles it. It includes no system header. */
#include "cplx.h"

double _Complex cx_mul_double(double _Complex a, double _Complex b)
{
    return a * b;
}

double _Complex cx_div_double(double _Complex a, double _Complex b)
{
    return a / b;
}

float _Complex cx_mul_float(float _Complex a, float _Complex b)
{
    return a * b;
}

float _Complex cx_div_float(float _Complex a, float _Complex b)
{
    return a / b;
}
