/* Records that LP64D passes in integer registers, on the stack and by
 * reference (docs/design/riscv64-linux.md, Section 3.3). Both units include
 * this header and records_checks.inc or records_calls.inc, so caller and
 * callee compare against one set of values. A check returns a mask: bit n is
 * set when the member that bit n names differs from the value the caller
 * built. Members are compared one by one, so padding is never read. */
#ifndef RECORDS_H
#define RECORDS_H

typedef struct { signed char a; } R1;
typedef struct { signed char a, b, c; } R3;
typedef struct { int a, b, c; } R12;
typedef struct { long a, b; } R16;
/* Sixteen bytes aligned to sixteen: the pair rules of an __int128. */
typedef struct { unsigned __int128 x; } R16A;
typedef struct { long a, b; } __attribute__((aligned(16))) R16B;
typedef struct { long a, b, c; } R24;
typedef struct { signed char t[17]; } R17;
typedef struct { char c; long l; } RPAD;
typedef struct { char c; int i; short s; } RMIX;
typedef struct __attribute__((packed)) { char c; long l; } RPK;
typedef struct { struct { int a, b; } in; int c; } RNEST;
typedef struct { void *p; long n; } RPTR;
typedef struct { unsigned a : 3, b : 5, c : 9, d : 15; } RBITS;

#define DIFF(value, expected, bit) ((unsigned long)((value) != (expected)) << (bit))

#define X_HIGH 0x0123456789abcdefUL
#define X_LOW 0xfedcba9876543210UL
#define XA (((unsigned __int128)X_HIGH << 64) | X_LOW)
#define PTR_VALUE ((void *)0x7000000000001230UL)

/* The member values every record carries. */
#define MK1 { -5 }
#define MK3 { 1, -2, 3 }
#define MK12 { -100000, 200000, -300000 }
#define MK16 { 0x1122334455667788L, -0x1122334455667788L }
#define MK16A { XA }
#define MK16B { 0x0badcafe0badcafeL, -7L }
#define MK24 { 11L, -22L, 0x7fffffffffffffffL }
#define MK17 { { 1, -2, 3, -4, 5, -6, 7, -8, 9, -10, 11, -12, 13, -14, 15, -16, 17 } }
#define MKPAD { 'p', 0x0102030405060708L }
#define MKMIX { 'm', -123456, -321 }
#define MKPK { 'k', 0x1020304050607080L }
#define MKNEST { { 40, -50 }, 60 }
#define MKPTR { PTR_VALUE, 99L }
#define MKBITS { 5, 21, 300, 12345 }

#define CK1(r, at) DIFF((r).a, -5, at)
#define CK3(r, at) (DIFF((r).a, 1, at) | DIFF((r).b, -2, (at) + 1) | DIFF((r).c, 3, (at) + 2))
#define CK12(r, at) \
    (DIFF((r).a, -100000, at) | DIFF((r).b, 200000, (at) + 1) | DIFF((r).c, -300000, (at) + 2))
#define CK16(r, at) \
    (DIFF((r).a, 0x1122334455667788L, at) | DIFF((r).b, -0x1122334455667788L, (at) + 1))
#define CK16A(r, at) DIFF((r).x, XA, at)
#define CK16B(r, at) (DIFF((r).a, 0x0badcafe0badcafeL, at) | DIFF((r).b, -7L, (at) + 1))
#define CK24(r, at) \
    (DIFF((r).a, 11L, at) | DIFF((r).b, -22L, (at) + 1) | DIFF((r).c, 0x7fffffffffffffffL, (at) + 2))
#define CK17(r, at) \
    (DIFF((r).t[0], 1, at) | DIFF((r).t[7], -8, (at) + 1) | DIFF((r).t[8], 9, (at) + 2) | \
     DIFF((r).t[15], -16, (at) + 3) | DIFF((r).t[16], 17, (at) + 4))
#define CKPAD(r, at) (DIFF((r).c, 'p', at) | DIFF((r).l, 0x0102030405060708L, (at) + 1))
#define CKMIX(r, at) \
    (DIFF((r).c, 'm', at) | DIFF((r).i, -123456, (at) + 1) | DIFF((r).s, -321, (at) + 2))
#define CKPK(r, at) (DIFF((r).c, 'k', at) | DIFF((r).l, 0x1020304050607080L, (at) + 1))
#define CKNEST(r, at) \
    (DIFF((r).in.a, 40, at) | DIFF((r).in.b, -50, (at) + 1) | DIFF((r).c, 60, (at) + 2))
#define CKPTR(r, at) (DIFF((r).p, PTR_VALUE, at) | DIFF((r).n, 99L, (at) + 1))
#define CKBITS(r, at) \
    (DIFF((r).a, 5, at) | DIFF((r).b, 21, (at) + 1) | DIFF((r).c, 300, (at) + 2) | \
     DIFF((r).d, 12345, (at) + 3))

#define CKL(value, expected, at) DIFF(value, expected, at)

/* Seven or eight longs that fill a0 to a6 or a0 to a7. */
#define CKREGS(r0, r1, r2, r3, r4, r5, r6) \
    (DIFF(r0, 1L, 40) | DIFF(r1, 2L, 41) | DIFF(r2, 3L, 42) | DIFF(r3, 4L, 43) | \
     DIFF(r4, 5L, 44) | DIFF(r5, 6L, 45) | DIFF(r6, 7L, 46))
#define CKREGS8(r0, r1, r2, r3, r4, r5, r6, r7) (CKREGS(r0, r1, r2, r3, r4, r5, r6) | DIFF(r7, 8L, 47))

#endif
