/* Binary16 values in memory and their conversions. The unit under test reads
 * and writes _Float16 objects through pointers and converts them to and from
 * float, double and int. The conversions are calls of libgcc's helpers, so
 * the driver can compare every result with GCC's own bit for bit. */
#ifndef HALF_H
#define HALF_H

/* Defined in half_callee.c. */
void hf_widen(const _Float16 *, float *, int);
void hf_widen_double(const _Float16 *, double *, int);
void hf_narrow(const float *, _Float16 *, int);
void hf_narrow_double(const double *, _Float16 *, int);
void hf_from_int(const int *, _Float16 *, int);
void hf_from_unsigned(const unsigned *, _Float16 *, int);
void hf_add(const _Float16 *, const _Float16 *, _Float16 *, int);
void hf_scale(_Float16 *, float);

#endif
