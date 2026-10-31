/* Integer arguments and results narrower than 64 bits, at their extension
 * boundaries (docs/design/riscv64-linux.md, Section 3.3). LP64D widens
 * such a value by its type to 32 bits and then sign-extends it to 64
 * bits, in a register or a stack slot: unsigned 0x80000000 travels as
 * 0xffffffff80000000. Both units include this header. */
#ifndef NARROW_H
#define NARROW_H

#define DIFF(value, expected, bit) ((unsigned long)((value) != (expected)) << (bit))

/* Each argument value has the top bit of its type set. Plain char is
 * unsigned on this target (Section 3.2). */
#define N_BOOL 1
#define N_SCHAR (-128)
#define N_UCHAR 0xff
#define N_CHAR 0x80
#define N_SHORT (-32768)
#define N_USHORT 0xffff
#define N_INT (-1)
#define N_UINT 0x80000000u

/* Bits 0 to 7 compare in the parameter types. Bits 8 to 15 compare the
 * values after a conversion to 64 bits inside the receiver. */
#define CHECK(b, sc, uc, c, s, us, i, u) \
    (DIFF(b, N_BOOL, 0) | DIFF(sc, N_SCHAR, 1) | DIFF(uc, N_UCHAR, 2) | \
     DIFF(c, N_CHAR, 3) | DIFF(s, N_SHORT, 4) | DIFF(us, N_USHORT, 5) | \
     DIFF(i, N_INT, 6) | DIFF(u, N_UINT, 7) | \
     DIFF((unsigned long)(b), 1UL, 8) | DIFF((long)(sc), -128L, 9) | \
     DIFF((unsigned long)(uc), 0xffUL, 10) | DIFF((unsigned long)(c), 0x80UL, 11) | \
     DIFF((long)(s), -32768L, 12) | DIFF((unsigned long)(us), 0xffffUL, 13) | \
     DIFF((long)(i), -1L, 14) | DIFF((unsigned long)(u), 0x80000000UL, 15))

/* Each result function converts its wider argument to the result type.
 * Bits 0 to 7 compare in the result types: a compiler can then compare
 * the whole register, because it trusts the callee's extension. Bits 8
 * to 15 compare after a conversion to 64 bits. */
#define N_INT_MIN (-0x7fffffff - 1)
#define RESULTS(prefix) \
    (DIFF(prefix##bool(0x100L), 1, 0) | DIFF(prefix##schar(-128L), -128, 1) | \
     DIFF(prefix##uchar(0x1ffUL), 0xff, 2) | DIFF(prefix##char(0x380UL), 0x80, 3) | \
     DIFF(prefix##short(-32768L), -32768, 4) | DIFF(prefix##ushort(0x18000UL), 0x8000, 5) | \
     DIFF(prefix##int(-0x80000000L), N_INT_MIN, 6) | \
     DIFF(prefix##uint(0x1ffffffffUL), 0xffffffffu, 7) | \
     DIFF((long)prefix##bool(0x100L), 1L, 8) | \
     DIFF((long)prefix##schar(-128L), -128L, 9) | \
     DIFF((unsigned long)prefix##uchar(0x1ffUL), 0xffUL, 10) | \
     DIFF((unsigned long)prefix##char(0x380UL), 0x80UL, 11) | \
     DIFF((long)prefix##short(-32768L), -32768L, 12) | \
     DIFF((unsigned long)prefix##ushort(0x18000UL), 0x8000UL, 13) | \
     DIFF((long)prefix##int(-0x80000000L), -0x80000000L, 14) | \
     DIFF((unsigned long)prefix##uint(0x1ffffffffUL), 0xffffffffUL, 15))

/* Defined in narrow_callee.c. */
unsigned long narrow_regs(_Bool, signed char, unsigned char, char, short, unsigned short, int,
                          unsigned int);
unsigned long narrow_stack(long, long, long, long, long, long, long, long, _Bool, signed char,
                           unsigned char, char, short, unsigned short, int, unsigned int);
unsigned long narrow_forward(_Bool, signed char, unsigned char, char, short, unsigned short, int,
                             unsigned int);
unsigned long narrow_back_regs(void);
unsigned long narrow_back_stack(void);
unsigned long narrow_back_results(void);
_Bool narrow_ret_bool(long);
signed char narrow_ret_schar(long);
unsigned char narrow_ret_uchar(unsigned long);
char narrow_ret_char(unsigned long);
short narrow_ret_short(long);
unsigned short narrow_ret_ushort(unsigned long);
int narrow_ret_int(long);
unsigned int narrow_ret_uint(unsigned long);

/* Defined in narrow_driver.c. */
unsigned long drv_narrow_regs(_Bool, signed char, unsigned char, char, short, unsigned short, int,
                              unsigned int);
unsigned long drv_narrow_stack(long, long, long, long, long, long, long, long, _Bool, signed char,
                               unsigned char, char, short, unsigned short, int, unsigned int);
_Bool drv_ret_bool(long);
signed char drv_ret_schar(long);
unsigned char drv_ret_uchar(unsigned long);
char drv_ret_char(unsigned long);
short drv_ret_short(long);
unsigned short drv_ret_ushort(unsigned long);
int drv_ret_int(long);
unsigned int drv_ret_uint(unsigned long);

#endif
