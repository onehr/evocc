/* The variadic functions under test, defined under PREFIX. */
#define CAT2(a, b) a##b
#define CAT(a, b) CAT2(a, b)
#define NAME(x) CAT(PREFIX, x)

/* n longs: seven fill a1 to a7 after the named int, and the rest are on the stack. */
unsigned long NAME(longs)(int n, ...)
{
    va_list ap;
    va_start(ap, n);
    unsigned long mask = 0;
    for (int i = 0; i < n; i++)
        mask |= DIFF(va_arg(ap, long), L(i), i);
    va_end(ap);
    return mask;
}

/* A double is an anonymous argument and so travels in an integer register. */
unsigned long NAME(doubles)(int n, ...)
{
    va_list ap;
    va_start(ap, n);
    unsigned long mask = 0;
    for (int i = 0; i < n; i++)
        mask |= DIFF(va_arg(ap, double), D(i), i);
    va_end(ap);
    return mask;
}

/* i int, l long, d double, p pointer, q __int128, s two words, b three words. */
unsigned long NAME(mixed)(const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt);
    unsigned long mask = 0;
    for (int i = 0; fmt[i]; i++) {
        switch (fmt[i]) {
        case 'i': mask |= DIFF(va_arg(ap, int), (int)L(i), i); break;
        case 'l': mask |= DIFF(va_arg(ap, long), L(i), i); break;
        case 'd': mask |= DIFF(va_arg(ap, double), D(i), i); break;
        case 'p': mask |= DIFF(va_arg(ap, void *), (void *)L(i), i); break;
        case 'q': mask |= DIFF(va_arg(ap, __int128), WIDE(i), i); break;
        case 's': {
            V16 v = va_arg(ap, V16);
            mask |= DIFF(v.a, L(i), i) | DIFF(v.b, L(i) + 1, i);
            break;
        }
        case 'b': {
            V24 v = va_arg(ap, V24);
            mask |= DIFF(v.a, L(i), i) | DIFF(v.b, L(i) + 1, i) | DIFF(v.c, L(i) + 2, i);
            break;
        }
        case 'w': {
            V8 v = va_arg(ap, V8);
            mask |= DIFF(v.i, (int)L(i), i) | DIFF(v.s, (short)(i + 3), i) | DIFF(v.c, (char)(i + 5), i);
            break;
        }
        default: mask |= 1ul << 63;
        }
    }
    va_end(ap);
    return mask;
}

unsigned long NAME(named1)(long n1, ...)
{
    va_list ap;
    va_start(ap, n1);
    unsigned long mask = DIFF(n1, L(101), 1);
    for (int i = 0; i < 3; i++)
        mask |= DIFF(va_arg(ap, long), L(i), 16 + i);
    va_end(ap);
    return mask;
}

unsigned long NAME(named2)(long n1, long n2, ...)
{
    va_list ap;
    va_start(ap, n2);
    unsigned long mask = DIFF(n1, L(101), 1) | DIFF(n2, L(102), 2);
    for (int i = 0; i < 3; i++)
        mask |= DIFF(va_arg(ap, long), L(i), 16 + i);
    va_end(ap);
    return mask;
}

unsigned long NAME(named3)(long n1, long n2, long n3, ...)
{
    va_list ap;
    va_start(ap, n3);
    unsigned long mask = DIFF(n1, L(101), 1) | DIFF(n2, L(102), 2) | DIFF(n3, L(103), 3);
    for (int i = 0; i < 3; i++)
        mask |= DIFF(va_arg(ap, long), L(i), 16 + i);
    va_end(ap);
    return mask;
}

unsigned long NAME(named4)(long n1, long n2, long n3, long n4, ...)
{
    va_list ap;
    va_start(ap, n4);
    unsigned long mask = DIFF(n1, L(101), 1) | DIFF(n2, L(102), 2) | DIFF(n3, L(103), 3) | DIFF(n4, L(104), 4);
    for (int i = 0; i < 3; i++)
        mask |= DIFF(va_arg(ap, long), L(i), 16 + i);
    va_end(ap);
    return mask;
}

unsigned long NAME(named5)(long n1, long n2, long n3, long n4, long n5, ...)
{
    va_list ap;
    va_start(ap, n5);
    unsigned long mask = DIFF(n1, L(101), 1) | DIFF(n2, L(102), 2) | DIFF(n3, L(103), 3) | DIFF(n4, L(104), 4) | DIFF(n5, L(105), 5);
    for (int i = 0; i < 3; i++)
        mask |= DIFF(va_arg(ap, long), L(i), 16 + i);
    va_end(ap);
    return mask;
}

unsigned long NAME(named6)(long n1, long n2, long n3, long n4, long n5, long n6, ...)
{
    va_list ap;
    va_start(ap, n6);
    unsigned long mask = DIFF(n1, L(101), 1) | DIFF(n2, L(102), 2) | DIFF(n3, L(103), 3) | DIFF(n4, L(104), 4) | DIFF(n5, L(105), 5) | DIFF(n6, L(106), 6);
    for (int i = 0; i < 3; i++)
        mask |= DIFF(va_arg(ap, long), L(i), 16 + i);
    va_end(ap);
    return mask;
}

unsigned long NAME(named7)(long n1, long n2, long n3, long n4, long n5, long n6, long n7, ...)
{
    va_list ap;
    va_start(ap, n7);
    unsigned long mask = DIFF(n1, L(101), 1) | DIFF(n2, L(102), 2) | DIFF(n3, L(103), 3) | DIFF(n4, L(104), 4) | DIFF(n5, L(105), 5) | DIFF(n6, L(106), 6) | DIFF(n7, L(107), 7);
    for (int i = 0; i < 3; i++)
        mask |= DIFF(va_arg(ap, long), L(i), 16 + i);
    va_end(ap);
    return mask;
}

unsigned long NAME(named8)(long n1, long n2, long n3, long n4, long n5, long n6, long n7, long n8, ...)
{
    va_list ap;
    va_start(ap, n8);
    unsigned long mask = DIFF(n1, L(101), 1) | DIFF(n2, L(102), 2) | DIFF(n3, L(103), 3) | DIFF(n4, L(104), 4) | DIFF(n5, L(105), 5) | DIFF(n6, L(106), 6) | DIFF(n7, L(107), 7) | DIFF(n8, L(108), 8);
    for (int i = 0; i < 3; i++)
        mask |= DIFF(va_arg(ap, long), L(i), 16 + i);
    va_end(ap);
    return mask;
}

unsigned long NAME(named9)(long n1, long n2, long n3, long n4, long n5, long n6, long n7, long n8, long n9, ...)
{
    va_list ap;
    va_start(ap, n9);
    unsigned long mask = DIFF(n1, L(101), 1) | DIFF(n2, L(102), 2) | DIFF(n3, L(103), 3) | DIFF(n4, L(104), 4) | DIFF(n5, L(105), 5) | DIFF(n6, L(106), 6) | DIFF(n7, L(107), 7) | DIFF(n8, L(108), 8) | DIFF(n9, L(109), 9);
    for (int i = 0; i < 3; i++)
        mask |= DIFF(va_arg(ap, long), L(i), 16 + i);
    va_end(ap);
    return mask;
}


/* Forwarding hands the same pointer to a function that reads from it. */
unsigned long NAME(sum_list)(int n, va_list ap)
{
    unsigned long mask = 0;
    for (int i = 0; i < n; i++)
        mask |= DIFF(va_arg(ap, long), L(i), i);
    return mask;
}

unsigned long NAME(forward)(int n, ...)
{
    va_list ap;
    va_start(ap, n);
    unsigned long mask = NAME(sum_list)(n, ap);
    va_end(ap);
    return mask;
}

/* A copy walks the same arguments as the original. */
unsigned long NAME(twice)(int n, ...)
{
    va_list ap, bp;
    va_start(ap, n);
    va_copy(bp, ap);
    unsigned long mask = 0;
    for (int i = 0; i < n; i++)
        mask |= DIFF(va_arg(ap, long), L(i), i);
    for (int i = 0; i < n; i++)
        mask |= DIFF(va_arg(bp, long), L(i), 20 + i);
    va_end(ap);
    va_end(bp);
    return mask;
}

/* Two words aligned to 16 bytes skip to an even register or stack slot. */
unsigned long NAME(aligned)(int n, ...)
{
    va_list ap;
    va_start(ap, n);
    unsigned long mask = DIFF(va_arg(ap, long), L(0), 0);
    mask |= DIFF(va_arg(ap, __int128), WIDE(1), 1);
    mask |= DIFF(va_arg(ap, long), L(2), 2);
    mask |= DIFF(va_arg(ap, __int128), WIDE(3), 3);
    mask |= DIFF(va_arg(ap, int), (int)L(4), 4);
    mask |= DIFF(va_arg(ap, __int128), WIDE(5), 5);
    va_end(ap);
    return mask;
}
