/* The functions under test, defined under PREFIX. The EvoCC unit defines
 * them as rec_ and the GCC unit as drv_, so each side receives calls that the
 * other compiler wrote. */
#define CAT2(a, b) a##b
#define CAT(a, b) CAT2(a, b)
#define NAME(x) CAT(PREFIX, x)

unsigned long NAME(small)(R1 a, R3 b, R12 c, R16 d)
{
    return CK1(a, 0) | CK3(b, 1) | CK12(c, 4) | CK16(d, 7);
}

unsigned long NAME(aligned)(R16A a, R16B b)
{
    return CK16A(a, 0) | CK16B(b, 1);
}

/* A named aligned pair needs no even register: x is a0 and a takes a1 and a2. */
unsigned long NAME(odd_aligned)(long x, R16A a)
{
    return DIFF(x, 0x5151L, 0) | CK16A(a, 1);
}

unsigned long NAME(big)(R24 a, R17 b, long tail)
{
    return CK24(a, 0) | CK17(b, 3) | DIFF(tail, -77L, 8);
}

/* Seven longs fill a0 to a6: the record splits between a7 and the first
 * stack slot, and the next argument takes the second slot. */
unsigned long NAME(split7)(long r0, long r1, long r2, long r3, long r4, long r5, long r6, R16 s,
                           long after)
{
    return CKREGS(r0, r1, r2, r3, r4, r5, r6) | CK16(s, 0) | DIFF(after, 31L, 2);
}

unsigned long NAME(split7_aligned)(long r0, long r1, long r2, long r3, long r4, long r5, long r6,
                                   R16A s, long after)
{
    return CKREGS(r0, r1, r2, r3, r4, r5, r6) | CK16A(s, 0) | DIFF(after, 31L, 2);
}

/* a0 to a7 are full: the record lies on the stack. */
unsigned long NAME(stack8)(long r0, long r1, long r2, long r3, long r4, long r5, long r6, long r7,
                           R16 s, long after)
{
    return CKREGS8(r0, r1, r2, r3, r4, r5, r6, r7) | CK16(s, 0) | DIFF(after, 31L, 2);
}

/* x takes the first slot, so the aligned record skips the second one. */
unsigned long NAME(stack8_aligned)(long r0, long r1, long r2, long r3, long r4, long r5, long r6,
                                   long r7, long x, R16A s, long after)
{
    return CKREGS8(r0, r1, r2, r3, r4, r5, r6, r7) | DIFF(x, 0x5151L, 8) | CK16A(s, 0) |
           DIFF(after, 31L, 2);
}

unsigned long NAME(stack_big)(long r0, long r1, long r2, long r3, long r4, long r5, long r6,
                              long r7, R24 a, long after)
{
    return CKREGS8(r0, r1, r2, r3, r4, r5, r6, r7) | CK24(a, 0) | DIFF(after, 31L, 3);
}

unsigned long NAME(mixed)(R1 a, RPAD b, RMIX c, RPK d, RNEST e, RPTR f, RBITS g)
{
    return CK1(a, 0) | CKPAD(b, 1) | CKMIX(c, 3) | CKPK(d, 6) | CKNEST(e, 8) | CKPTR(f, 11) |
           CKBITS(g, 13);
}

/* The callee owns its copies: writing them leaves the caller's records alone. */
unsigned long NAME(mutate)(R24 a, R16 b)
{
    unsigned long seen = CK24(a, 0) | CK16(b, 3);
    a.a = 0;
    a.c = 0;
    b.b = 0;
    return seen;
}

R1 NAME(ret1)(long x) { R1 r = MK1; r.a = (signed char)(r.a + x); return r; }
R3 NAME(ret3)(long x) { R3 r = MK3; r.c = (signed char)(r.c + x); return r; }
R12 NAME(ret12)(long x) { R12 r = MK12; r.c += (int)x; return r; }
R16 NAME(ret16)(long x) { R16 r = MK16; r.b += x; return r; }
R16A NAME(ret16a)(long x) { R16A r = MK16A; r.x += x; return r; }
R16B NAME(ret16b)(long x) { R16B r = MK16B; r.b += x; return r; }
RPAD NAME(retpad)(long x) { RPAD r = MKPAD; r.l += x; return r; }
RPK NAME(retpk)(long x) { RPK r = MKPK; r.l += x; return r; }
R24 NAME(ret24)(long x) { R24 r = MK24; r.a += x; return r; }
R17 NAME(ret17)(long x) { R17 r = MK17; r.t[16] = (signed char)(r.t[16] + x); return r; }

/* The hidden result pointer is a0, so r0 to r6 take a1 to a7. */
R24 NAME(ret24_stack)(long r0, long r1, long r2, long r3, long r4, long r5, long r6, long r7,
                      long x)
{
    R24 r = { r6 + x, r7 + x, r0 + r5 };
    return r;
}

R16 NAME(echo16)(R16 s) { return s; }
R24 NAME(echo24)(R24 s) { return s; }
R16A NAME(echo_pair)(long skip, R16A s, long tail)
{
    s.x += skip + tail;
    return s;
}
