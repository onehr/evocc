/* The calls of one side: CALLER builds the arguments and calls CALLEE, which the
 * other compiler wrote. */
#define CAT2(a, b) a##b
#define CAT(a, b) CAT2(a, b)
#define CALLER(x) CAT(CALLER_PREFIX, x)
#define CALLEE(x) CAT(CALLEE_PREFIX, x)

unsigned long CALLER(longs)(void)
{
    return CALLEE(longs)(14, L(0), L(1), L(2), L(3), L(4), L(5), L(6), L(7), L(8), L(9), L(10), L(11),
                         L(12), L(13));
}

unsigned long CALLER(longs_few)(void)
{
    return CALLEE(longs)(3, L(0), L(1), L(2));
}

unsigned long CALLER(doubles)(void)
{
    return CALLEE(doubles)(10, D(0), D(1), D(2), D(3), D(4), D(5), D(6), D(7), D(8), D(9));
}

/* The first argument of a mixed call is the format string, so the others are
 * numbered from the character they match. */
unsigned long CALLER(mixed)(void)
{
    V16 s = { L(5), L(5) + 1 };
    V24 b = { L(6), L(6) + 1, L(6) + 2 };
    V8 w = { (int)L(7), 10, 12 };
    return CALLEE(mixed)("ildpqsbwldq", (int)L(0), L(1), D(2), (void *)L(3), WIDE(4), s, b, w, L(8), D(9),
                         WIDE(10));
}

unsigned long CALLER(named1)(void)
{
    return CALLEE(named1)(L(101), L(0), L(1), L(2));
}

unsigned long CALLER(named2)(void)
{
    return CALLEE(named2)(L(101), L(102), L(0), L(1), L(2));
}

unsigned long CALLER(named3)(void)
{
    return CALLEE(named3)(L(101), L(102), L(103), L(0), L(1), L(2));
}

unsigned long CALLER(named4)(void)
{
    return CALLEE(named4)(L(101), L(102), L(103), L(104), L(0), L(1), L(2));
}

unsigned long CALLER(named5)(void)
{
    return CALLEE(named5)(L(101), L(102), L(103), L(104), L(105), L(0), L(1), L(2));
}

unsigned long CALLER(named6)(void)
{
    return CALLEE(named6)(L(101), L(102), L(103), L(104), L(105), L(106), L(0), L(1), L(2));
}

unsigned long CALLER(named7)(void)
{
    return CALLEE(named7)(L(101), L(102), L(103), L(104), L(105), L(106), L(107), L(0), L(1), L(2));
}

unsigned long CALLER(named8)(void)
{
    return CALLEE(named8)(L(101), L(102), L(103), L(104), L(105), L(106), L(107), L(108), L(0), L(1), L(2));
}

unsigned long CALLER(named9)(void)
{
    return CALLEE(named9)(L(101), L(102), L(103), L(104), L(105), L(106), L(107), L(108), L(109), L(0), L(1), L(2));
}

unsigned long CALLER(forward)(void)
{
    return CALLEE(forward)(10, L(0), L(1), L(2), L(3), L(4), L(5), L(6), L(7), L(8), L(9));
}

unsigned long CALLER(twice)(void)
{
    return CALLEE(twice)(10, L(0), L(1), L(2), L(3), L(4), L(5), L(6), L(7), L(8), L(9));
}

unsigned long CALLER(aligned)(void)
{
    return CALLEE(aligned)(0, L(0), WIDE(1), L(2), WIDE(3), (int)L(4), WIDE(5));
}
