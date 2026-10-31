/* Variadic functions that call libc: anonymous doubles, integers and a
 * __int128 through snprintf and vsnprintf, a list forwarded and copied, and a
 * variadic function whose named parameters fill the registers. The unit
 * includes no header. */
typedef __builtin_va_list va_list;
#define va_start(ap, last) __builtin_va_start(ap, last)
#define va_arg(ap, type) __builtin_va_arg(ap, type)
#define va_end(ap) __builtin_va_end(ap)
#define va_copy(to, from) __builtin_va_copy(to, from)

int snprintf(char *, unsigned long, const char *, ...);
int vsnprintf(char *, unsigned long, const char *, va_list);

typedef struct { long a, b; } Pair;
typedef struct { double d; long l; } Mixed;

static unsigned long checksum(const char *text)
{
    unsigned long h = 5381;
    for (; *text; text++)
        h = h * 33 + (unsigned char)*text;
    return h;
}

/* Format through a forwarded list. */
static int forward(char *buffer, unsigned long size, const char *format, ...)
{
    va_list ap;
    va_start(ap, format);
    int n = vsnprintf(buffer, size, format, ap);
    va_end(ap);
    return n;
}

/* Sum every kind of argument; 'i', 'l', 'd', 'p', 'q', 's' and 'm'. */
static double walk(const char *kinds, ...)
{
    va_list ap, copy;
    va_start(ap, kinds);
    va_copy(copy, ap);
    double total = 0.0;
    for (const char *k = kinds; *k; k++) {
        switch (*k) {
        case 'i': total += va_arg(ap, int); break;
        case 'l': total += (double)va_arg(ap, long); break;
        case 'd': total += va_arg(ap, double); break;
        case 'p': total += (double)(unsigned long)va_arg(ap, void *) * 0.0 + 1.0; break;
        case 'q': total += (double)(__int128)va_arg(ap, __int128); break;
        case 's': {
            Pair p = va_arg(ap, Pair);
            total += (double)(p.a + 2 * p.b);
            break;
        }
        case 'm': {
            Mixed m = va_arg(ap, Mixed);
            total += m.d + (double)m.l;
            break;
        }
        }
    }
    va_end(ap);
    /* The copy starts at the first anonymous argument again. */
    int first = *kinds == 'i' ? va_arg(copy, int) : 0;
    va_end(copy);
    return total + first;
}

/* Eight named integers: the anonymous arguments are all on the stack. */
static long stack_only(long a, long b, long c, long d, long e, long f, long g, long h, ...)
{
    va_list ap;
    va_start(ap, h);
    long first = va_arg(ap, long);
    double second = va_arg(ap, double);
    long third = va_arg(ap, long);
    va_end(ap);
    return a + b + c + d + e + f + g + h + first + (long)second + third;
}

/* Seven named integers: one saved register, then the stack. */
static long one_saved(long a, long b, long c, long d, long e, long f, long g, ...)
{
    va_list ap;
    va_start(ap, g);
    long x = va_arg(ap, long);
    long y = va_arg(ap, long);
    double z = va_arg(ap, double);
    va_end(ap);
    return a + b + c + d + e + f + g + x + y + (long)z;
}

int main(void)
{
    char buffer[200];
    unsigned long status = 0;
    snprintf(buffer, sizeof buffer, "%d %ld %.3f %s %c %5.1f %x", -42, 1234567890123L, 3.14159, "text", 'z', 2.5, 255u);
    status += checksum(buffer);
    forward(buffer, sizeof buffer, "[%s|%d|%.2f|%lu|%g]", "fw", 7, 0.125, 99UL, 1.5e10);
    status += checksum(buffer);
    Pair pair = { 10, 20 };
    Mixed mixed = { 0.5, 3 };
    __int128 wide = ((__int128)1 << 40) + 5;
    status += (unsigned long)walk("ildpqsm", 1, 2L, 3.5, buffer, wide, pair, mixed) & 0xffff;
    status += (unsigned long)walk("ddddddddddd", 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0);
    status += (unsigned long)stack_only(1, 2, 3, 4, 5, 6, 7, 8, 9L, 10.5, 11L);
    status += (unsigned long)one_saved(1, 2, 3, 4, 5, 6, 7, 8L, 9L, 10.75);
    return (int)(status & 0xff);
}
