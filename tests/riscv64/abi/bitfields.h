/* Records with an unnamed bit-field: by value in integer and floating-point
 * registers, nested, in an array and by reference, as an argument and as a
 * result (docs/design/riscv64-linux.md, Section 3.3). Both units include this
 * header, so caller and callee compare against one set of values. A check
 * returns a mask: bit n is set when the member that bit n names differs from
 * the value the caller built. An unnamed bit-field has no value, so no check
 * reads it. */
#ifndef BITFIELDS_H
#define BITFIELDS_H

/* Alignment 1, so the size is the end of the last member: 3, 5 and 5 bytes. */
typedef struct { unsigned char a; int : 3; unsigned char b; } Small;
typedef struct { unsigned char a; int : 20; unsigned char b; } Wide;
typedef struct { unsigned char a; int : 0; unsigned char b; } Zero;
/* One byte. */
typedef union { unsigned char a; int : 3; } Uni;
/* The tail follows its member without padding. */
typedef struct { Small x; unsigned char tail; } Nest;
typedef struct { Uni u; unsigned char tail; } NestUni;
/* Fifteen bytes: the elements are five bytes apart. */
typedef struct { Wide t[3]; } Array;
/* The float travels in fa0 and the bit-field in a0. */
typedef struct { float f; int : 3; } Flt;
typedef struct { double d; char : 4; } Dbl;
/* Three scalars: integer registers. */
typedef struct { float f; int : 3; float g; } Three;
/* Named bit-fields around unnamed ones keep their positions. */
typedef struct { unsigned a : 5; unsigned : 3; unsigned b : 9; unsigned : 0; unsigned c : 7; } Mixed;
/* By reference: 24 bytes, and 18 bytes with b at offset 17. */
typedef struct { long a; int : 5; long b; } Big;
typedef struct { unsigned char a; unsigned : 3 __attribute__((aligned(16))); unsigned char b; } Placed;

#define DIFF(value, expected, bit) ((unsigned long)((value) != (expected)) << (bit))
#define LEAD 0x1111111111111111L
#define TAIL (-0x2222222222222222L)

/* The member values every record carries. */
#define MK_small { 0x5a, 0xa5 }
#define MK_wide { 0x5a, 0xa5 }
#define MK_zero { 0x5a, 0xa5 }
#define MK_uni { 0x5a }
#define MK_nest { MK_small, 0x3c }
#define MK_nestuni { MK_uni, 0x3c }
#define MK_array { { MK_wide, { 0x11, 0x22 }, { 0x33, 0x44 } } }
#define MK_flt { 1.5f }
#define MK_dbl { -2.25 }
#define MK_three { 1.25f, 2.5f }
#define MK_mixed { 21, 300, 100 }
#define MK_big { 11L, -22L }
#define MK_placed { 0x5a, 0xa5 }

#define CK_AB(r, at) (DIFF((r).a, 0x5a, at) | DIFF((r).b, 0xa5, (at) + 1))
#define CK_small(r, at) CK_AB(r, at)
#define CK_wide(r, at) CK_AB(r, at)
#define CK_zero(r, at) CK_AB(r, at)
#define CK_placed(r, at) CK_AB(r, at)
#define CK_uni(r, at) DIFF((r).a, 0x5a, at)
#define CK_nest(r, at) (CK_AB((r).x, at) | DIFF((r).tail, 0x3c, (at) + 2))
#define CK_nestuni(r, at) (CK_uni((r).u, at) | DIFF((r).tail, 0x3c, (at) + 1))
#define CK_array(r, at) \
    (CK_AB((r).t[0], at) | DIFF((r).t[1].a, 0x11, (at) + 2) | DIFF((r).t[1].b, 0x22, (at) + 3) | \
     DIFF((r).t[2].a, 0x33, (at) + 4) | DIFF((r).t[2].b, 0x44, (at) + 5))
#define CK_flt(r, at) DIFF((r).f, 1.5f, at)
#define CK_dbl(r, at) DIFF((r).d, -2.25, at)
#define CK_three(r, at) (DIFF((r).f, 1.25f, at) | DIFF((r).g, 2.5f, (at) + 1))
#define CK_mixed(r, at) \
    (DIFF((r).a, 21, at) | DIFF((r).b, 300, (at) + 1) | DIFF((r).c, 100, (at) + 2))
#define CK_big(r, at) (DIFF((r).a, 11L, at) | DIFF((r).b, -22L, (at) + 1))

/* X(name, Type, extra...) for each record. */
#define EACH(X, ...) \
    X(small, Small, __VA_ARGS__) X(wide, Wide, __VA_ARGS__) X(zero, Zero, __VA_ARGS__) \
    X(uni, Uni, __VA_ARGS__) X(nest, Nest, __VA_ARGS__) X(nestuni, NestUni, __VA_ARGS__) \
    X(array, Array, __VA_ARGS__) X(flt, Flt, __VA_ARGS__) X(dbl, Dbl, __VA_ARGS__) \
    X(three, Three, __VA_ARGS__) X(mixed, Mixed, __VA_ARGS__) \
    X(big, Big, __VA_ARGS__) X(placed, Placed, __VA_ARGS__)

/* P##pass_ checks a record between two longs. P##make_ returns one. */
#define DEFINE(name, T, P) \
    unsigned long P##pass_##name(long lead, T r, long tail) \
    { \
        return DIFF(lead, LEAD, 0) | CK_##name(r, 1) | DIFF(tail, TAIL, 63); \
    } \
    T P##make_##name(void) \
    { \
        T r = MK_##name; \
        return r; \
    }

#define DECLARE(name, T, P) \
    unsigned long P##pass_##name(long, T, long); \
    T P##make_##name(void);

/* C##name calls the functions that the other unit defines under the prefix D. */
#define CALL(name, T, C, D) \
    unsigned long C##name(void) \
    { \
        T r = MK_##name; \
        unsigned long diff = D##pass_##name(LEAD, r, TAIL); \
        T s = D##make_##name(); \
        return diff | CK_##name(s, 20); \
    }

#endif
