/* Records that mix integer and floating-point members, and records of two floats
 * or doubles (docs/design/riscv64-linux.md, Section 3.3): LP64D flattens a record
 * into at most two scalars, and puts one or two floating-point members, or one
 * floating-point and one integer member, in floating-point registers. Every other
 * record of at most 16 bytes uses integer registers, and a larger one goes by
 * reference. When the registers of one bank are used up, the whole record falls
 * back to the integer convention. Both units include this header and the .inc
 * files. A check returns a mask: bit n is set when the member that bit n names
 * differs from the value the caller built. */
#ifndef MIXED_H
#define MIXED_H

#define DIFF(value, expected, bit) ((unsigned long)((value) != (expected)) << (bit))

typedef struct { double d; long l; } MDL;
typedef struct { long l; double d; } MLD;
typedef struct { float f; int i; } MFI;
typedef struct { int i; float f; } MIF;
typedef struct { float a, b; } MFF;
typedef struct { double a, b; } MDD;
typedef struct { float f; } MF;
typedef struct { double d; } MD;
typedef struct { float f; double d; } MFD;
typedef struct { double d; float f; } MDF;
typedef struct { float a, b, c; } MFFF;
typedef struct { double a, b, c; } MDDD;
typedef struct { float v[2]; } MARR;
typedef struct { struct { float x; } in; float y; } MNEST;
typedef struct { float f; long l; } MFL;
typedef struct { long l; float f; } MLF;
typedef struct { char c; float f; } MCF;
typedef union { double d; long l; } MUN;
typedef struct __attribute__((packed)) { char c; double d; } MPK;
typedef struct { long a, b; } MIL;
typedef struct { float f; int b : 5; } MBF;
typedef struct __attribute__((aligned(32))) { float f; int i; } MAL;

#define MK_MDL { 1.5, 11L }
#define MK_MLD { 12L, -2.25 }
#define MK_MFI { 3.5f, -13 }
#define MK_MIF { 14, -4.5f }
#define MK_MFF { 5.5f, -6.25f }
#define MK_MDD { 7.75, -8.125 }
#define MK_MF { 9.5f }
#define MK_MD { -10.5 }
#define MK_MFD { 1.25f, 2.5 }
#define MK_MDF { -3.75, 4.5f }
#define MK_MFFF { 1.5f, 2.5f, 3.5f }
#define MK_MDDD { 4.5, 5.5, 6.5 }
#define MK_MARR { { 7.5f, 8.5f } }
#define MK_MNEST { { 9.5f }, 10.5f }
#define MK_MFL { 11.5f, 15L }
#define MK_MLF { 16L, 12.5f }
#define MK_MCF { 'q', 13.5f }
#define MK_MUN { .d = 14.5 }
#define MK_MPK { 'k', 15.5 }
#define MK_MIL { 17L, 18L }
#define MK_MBF { 1.75f, -9 }
#define MK_MAL { 2.75f, 21 }

#define CK_MDL(r, at) (DIFF((r).d, 1.5, (at) + 0) | DIFF((r).l, 11L, (at) + 1))
#define CK_MLD(r, at) (DIFF((r).l, 12L, (at) + 0) | DIFF((r).d, -2.25, (at) + 1))
#define CK_MFI(r, at) (DIFF((r).f, 3.5f, (at) + 0) | DIFF((r).i, -13, (at) + 1))
#define CK_MIF(r, at) (DIFF((r).i, 14, (at) + 0) | DIFF((r).f, -4.5f, (at) + 1))
#define CK_MFF(r, at) (DIFF((r).a, 5.5f, (at) + 0) | DIFF((r).b, -6.25f, (at) + 1))
#define CK_MDD(r, at) (DIFF((r).a, 7.75, (at) + 0) | DIFF((r).b, -8.125, (at) + 1))
#define CK_MF(r, at) (DIFF((r).f, 9.5f, (at) + 0))
#define CK_MD(r, at) (DIFF((r).d, -10.5, (at) + 0))
#define CK_MFD(r, at) (DIFF((r).f, 1.25f, (at) + 0) | DIFF((r).d, 2.5, (at) + 1))
#define CK_MDF(r, at) (DIFF((r).d, -3.75, (at) + 0) | DIFF((r).f, 4.5f, (at) + 1))
#define CK_MFFF(r, at) (DIFF((r).a, 1.5f, (at) + 0) | DIFF((r).b, 2.5f, (at) + 1) | DIFF((r).c, 3.5f, (at) + 2))
#define CK_MDDD(r, at) (DIFF((r).a, 4.5, (at) + 0) | DIFF((r).b, 5.5, (at) + 1) | DIFF((r).c, 6.5, (at) + 2))
#define CK_MARR(r, at) (DIFF((r).v[0], 7.5f, (at) + 0) | DIFF((r).v[1], 8.5f, (at) + 1))
#define CK_MNEST(r, at) (DIFF((r).in.x, 9.5f, (at) + 0) | DIFF((r).y, 10.5f, (at) + 1))
#define CK_MFL(r, at) (DIFF((r).f, 11.5f, (at) + 0) | DIFF((r).l, 15L, (at) + 1))
#define CK_MLF(r, at) (DIFF((r).l, 16L, (at) + 0) | DIFF((r).f, 12.5f, (at) + 1))
#define CK_MCF(r, at) (DIFF((r).c, 'q', (at) + 0) | DIFF((r).f, 13.5f, (at) + 1))
#define CK_MUN(r, at) (DIFF((r).d, 14.5, (at) + 0))
#define CK_MPK(r, at) (DIFF((r).c, 'k', (at) + 0) | DIFF((r).d, 15.5, (at) + 1))
#define CK_MIL(r, at) (DIFF((r).a, 17L, (at) + 0) | DIFF((r).b, 18L, (at) + 1))
#define CK_MBF(r, at) (DIFF((r).f, 1.75f, (at) + 0) | DIFF((r).b, -9, (at) + 1))
#define CK_MAL(r, at) (DIFF((r).f, 2.75f, (at) + 0) | DIFF((r).i, 21, (at) + 1))

#define IL(n) (100L + (n))
#define DL(n) (0.5 + (n))
#define CKI7(a0, a1, a2, a3, a4, a5, a6) (DIFF(a0, IL(0), 30) | DIFF(a1, IL(1), 31) | DIFF(a2, IL(2), 32) | DIFF(a3, IL(3), 33) | DIFF(a4, IL(4), 34) | DIFF(a5, IL(5), 35) | DIFF(a6, IL(6), 36))
#define CKI8(a0, a1, a2, a3, a4, a5, a6, a7) (CKI7(a0, a1, a2, a3, a4, a5, a6) | DIFF(a7, IL(7), 37))
#define CKD7(d0, d1, d2, d3, d4, d5, d6) (DIFF(d0, DL(0), 40) | DIFF(d1, DL(1), 41) | DIFF(d2, DL(2), 42) | DIFF(d3, DL(3), 43) | DIFF(d4, DL(4), 44) | DIFF(d5, DL(5), 45) | DIFF(d6, DL(6), 46))
#define CKD8(d0, d1, d2, d3, d4, d5, d6, d7) (CKD7(d0, d1, d2, d3, d4, d5, d6) | DIFF(d7, DL(7), 47))

#endif
