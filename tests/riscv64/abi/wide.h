/* long long, pointers and two-word __int128 values: register pairs, a
 * pair split between a7 and the first stack slot, and an aligned pair on
 * the stack (docs/design/riscv64-linux.md, Section 3.3). Results use a0
 * and a0/a1. Both units include this header. */
#ifndef WIDE_H
#define WIDE_H

#define DIFF(value, expected, bit) ((unsigned long)((value) != (expected)) << (bit))
/* Two bits: the high half, then the low half. */
#define HALVES(value, high, low, bit) \
    (DIFF((unsigned long)((unsigned __int128)(value) >> 64), high, bit) | \
     DIFF((unsigned long)(value), low, (bit) + 1))

#define PAIR(high, low) (((unsigned __int128)(high) << 64) | (low))
#define X_HIGH 0x0123456789abcdefUL
#define X_LOW 0xfedcba9876543210UL
#define X PAIR(X_HIGH, X_LOW)
/* Y is -X; each of its halves differs from both halves of X. */
#define Y_HIGH 0xfedcba9876543210UL
#define Y_LOW 0x0123456789abcdf0UL
#define Y (-(__int128)X)
#define LL_MIN (-0x7fffffffffffffffLL - 1)
#define ULL_MAX 0xffffffffffffffffULL
#define LEAD 0x1111111111111111L
#define AFTER (-0x2222222222222222L)
#define OFFSET 40

#define CHECK_LONGLONG(a, b) (DIFF(a, LL_MIN, 0) | DIFF(b, ULL_MAX, 1))
#define CHECK_PAIR(x, y) (HALVES(x, X_HIGH, X_LOW, 0) | HALVES(y, Y_HIGH, Y_LOW, 2))
/* The pair takes a1 and a2: a named pair needs no even register. */
#define CHECK_ODD(a, x, b) (DIFF(a, LEAD, 0) | HALVES(x, X_HIGH, X_LOW, 1) | DIFF(b, AFTER, 3))
/* Seven longs fill a0 to a6. The low half takes a7, the high half the
 * first stack slot and the next argument the second slot. */
#define CHECK_SPLIT(r0, r1, r2, r3, r4, r5, r6, x, after) \
    (DIFF(r0, 1L, 0) | DIFF(r1, 2L, 1) | DIFF(r2, 3L, 2) | DIFF(r3, 4L, 3) | \
     DIFF(r4, 5L, 4) | DIFF(r5, 6L, 5) | DIFF(r6, 7L, 6) | HALVES(x, X_HIGH, X_LOW, 7) | \
     DIFF(after, AFTER, 9))
/* Eight longs fill a0 to a7 and one long takes the first stack slot. The
 * pair is 16-byte aligned, so it skips the second slot. */
#define CHECK_STACK(r0, r1, r2, r3, r4, r5, r6, r7, s, x) \
    (DIFF(r0, 1L, 0) | DIFF(r1, 2L, 1) | DIFF(r2, 3L, 2) | DIFF(r3, 4L, 3) | \
     DIFF(r4, 5L, 4) | DIFF(r5, 6L, 5) | DIFF(r6, 7L, 6) | DIFF(r7, 8L, 7) | \
     DIFF(s, LEAD, 8) | HALVES(x, X_HIGH, X_LOW, 9))
/* base points into the caller's buffer, p and q are OFFSET and
 * 2 * OFFSET bytes further, and q is a stack argument. */
#define CHECK_POINTERS(base, p, null, q) \
    (DIFF((p) - (base), OFFSET, 0) | DIFF(null, (void *)0, 1) | \
     DIFF((q) - (base), 2 * OFFSET, 2))
#define CHECK_RESULTS(prefix) \
    (HALVES(prefix##swap(X), X_LOW, X_HIGH, 0) | HALVES(prefix##negate(Y), X_HIGH, X_LOW, 2))

/* Defined in wide_callee.c. */
unsigned long wide_longlong(long long, unsigned long long);
unsigned long wide_pair(unsigned __int128, __int128);
unsigned long wide_odd(long, unsigned __int128, long);
unsigned long wide_split(long, long, long, long, long, long, long, unsigned __int128, long);
unsigned long wide_stack(long, long, long, long, long, long, long, long, long, unsigned __int128);
unsigned __int128 wide_swap(unsigned __int128);
__int128 wide_negate(__int128);
char *wide_advance(char *, long);
unsigned long wide_pointers(char *, char *, void *, long, long, long, long, long, char *);
unsigned long wide_back_longlong(void);
unsigned long wide_back_pair(void);
unsigned long wide_back_odd(void);
unsigned long wide_back_split(void);
unsigned long wide_back_stack(void);
unsigned long wide_back_results(void);
unsigned long wide_back_pointers(char *);

/* Defined in wide_driver.c. */
unsigned long drv_longlong(long long, unsigned long long);
unsigned long drv_pair(unsigned __int128, __int128);
unsigned long drv_odd(long, unsigned __int128, long);
unsigned long drv_split(long, long, long, long, long, long, long, unsigned __int128, long);
unsigned long drv_stack(long, long, long, long, long, long, long, long, long, unsigned __int128);
unsigned __int128 drv_swap(unsigned __int128);
__int128 drv_negate(__int128);
unsigned long drv_pointers(char *, char *, void *, long, long, long, long, long, char *);

#endif
