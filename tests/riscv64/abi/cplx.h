/* Complex multiplication and division of float and double operands. The unit
 * under test calls libgcc's __mulsc3, __muldc3, __divsc3 and __divdc3, as GCC
 * does, so the driver can compare its own results bit for bit. */
#ifndef CPLX_H
#define CPLX_H

/* Defined in cplx_callee.c. */
double _Complex cx_mul_double(double _Complex, double _Complex);
double _Complex cx_div_double(double _Complex, double _Complex);
float _Complex cx_mul_float(float _Complex, float _Complex);
float _Complex cx_div_float(float _Complex, float _Complex);

#endif
