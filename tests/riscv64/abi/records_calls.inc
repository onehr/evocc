/* The calls of one side: CALLER builds the records and calls CALLEE, which
 * the other compiler wrote. The names are CALLER_PREFIX and CALLEE_PREFIX. */
#define CAT2(a, b) a##b
#define CAT(a, b) CAT2(a, b)
#define CALLER(x) CAT(CALLER_PREFIX, x)
#define CALLEE(x) CAT(CALLEE_PREFIX, x)

#define VALUE(type, init) type v_##type = init

unsigned long CALLER(small)(void)
{
    R1 a = MK1; R3 b = MK3; R12 c = MK12; R16 d = MK16;
    return CALLEE(small)(a, b, c, d);
}

unsigned long CALLER(aligned)(void)
{
    R16A a = MK16A; R16B b = MK16B;
    return CALLEE(aligned)(a, b);
}

unsigned long CALLER(odd_aligned)(void)
{
    R16A a = MK16A;
    return CALLEE(odd_aligned)(0x5151L, a);
}

unsigned long CALLER(big)(void)
{
    R24 a = MK24; R17 b = MK17;
    return CALLEE(big)(a, b, -77L);
}

unsigned long CALLER(split7)(void)
{
    R16 s = MK16;
    return CALLEE(split7)(1, 2, 3, 4, 5, 6, 7, s, 31L);
}

unsigned long CALLER(split7_aligned)(void)
{
    R16A s = MK16A;
    return CALLEE(split7_aligned)(1, 2, 3, 4, 5, 6, 7, s, 31L);
}

unsigned long CALLER(stack8)(void)
{
    R16 s = MK16;
    return CALLEE(stack8)(1, 2, 3, 4, 5, 6, 7, 8, s, 31L);
}

unsigned long CALLER(stack8_aligned)(void)
{
    R16A s = MK16A;
    return CALLEE(stack8_aligned)(1, 2, 3, 4, 5, 6, 7, 8, 0x5151L, s, 31L);
}

unsigned long CALLER(stack_big)(void)
{
    R24 a = MK24;
    return CALLEE(stack_big)(1, 2, 3, 4, 5, 6, 7, 8, a, 31L);
}

unsigned long CALLER(mixed)(void)
{
    R1 a = MK1; RPAD b = MKPAD; RMIX c = MKMIX; RPK d = MKPK; RNEST e = MKNEST;
    RPTR f = MKPTR; RBITS g = MKBITS;
    return CALLEE(mixed)(a, b, c, d, e, f, g);
}

/* The callee changes its copies; the caller's records must still check. */
unsigned long CALLER(mutate)(void)
{
    R24 a = MK24; R16 b = MK16;
    unsigned long seen = CALLEE(mutate)(a, b);
    return seen | CK24(a, 8) | CK16(b, 11);
}

/* Each result is checked against the canonical value plus the key. */
unsigned long CALLER(results)(void)
{
    R1 r1 = CALLEE(ret1)(0);
    R3 r3 = CALLEE(ret3)(0);
    R12 r12 = CALLEE(ret12)(0);
    R16 r16 = CALLEE(ret16)(0);
    R16A r16a = CALLEE(ret16a)(0);
    R16B r16b = CALLEE(ret16b)(0);
    RPAD rpad = CALLEE(retpad)(0);
    RPK rpk = CALLEE(retpk)(0);
    R24 r24 = CALLEE(ret24)(0);
    R17 r17 = CALLEE(ret17)(0);
    return CK1(r1, 0) | CK3(r3, 1) | CK12(r12, 4) | CK16(r16, 7) | CK16A(r16a, 9) |
           CK16B(r16b, 10) | CKPAD(rpad, 12) | CKPK(rpk, 14) | CK24(r24, 16) | CK17(r17, 19);
}

unsigned long CALLER(results_keyed)(void)
{
    R3 r3 = CALLEE(ret3)(10);
    R16 r16 = CALLEE(ret16)(5);
    R24 r24 = CALLEE(ret24)(1000);
    R17 r17 = CALLEE(ret17)(-3);
    return DIFF(r3.c, 13, 0) | DIFF(r16.b, -0x1122334455667788L + 5, 1) | DIFF(r24.a, 1011L, 2) |
           DIFF(r24.b, -22L, 3) | DIFF(r17.t[16], 14, 4) | DIFF(r17.t[0], 1, 5);
}

unsigned long CALLER(results_stack)(void)
{
    R24 r = CALLEE(ret24_stack)(1, 2, 3, 4, 5, 6, 7, 8, 100L);
    return DIFF(r.a, 107L, 0) | DIFF(r.b, 108L, 1) | DIFF(r.c, 7L, 2);
}

/* A record goes in and out of the other compiler's code unchanged. */
unsigned long CALLER(echo)(void)
{
    R16 s = MK16;
    R24 a = MK24;
    R16A p = MK16A;
    R16 s2 = CALLEE(echo16)(s);
    R24 a2 = CALLEE(echo24)(a);
    R16A p2 = CALLEE(echo_pair)(1, p, 2);
    return CK16(s2, 0) | CK24(a2, 2) | DIFF(p2.x, XA + 3, 5);
}

/* Through a pointer, and the result into a record that is passed on. */
unsigned long CALLER(indirect)(void)
{
    R12 (*make)(long) = CALLEE(ret12);
    unsigned long (*take)(R1, R3, R12, R16) = CALLEE(small);
    R1 a = MK1; R3 b = MK3; R16 d = MK16;
    return take(a, b, make(0), d);
}
