/* Over-aligned locals, a call with a large outgoing area after variable-length
 * storage, and scopes that must give their storage back: three hundred
 * thousand iterations of 200 bytes would overflow the stack otherwise. */
long sink(long, long, long, long, long, long, long, long, long, long, long, long, long, long,
          long, long, long, long, long, long, long, long, long, long, long, long, long, long,
          long, long);

static long at(int n)
{
    _Alignas(64) char a[64];
    _Alignas(32) long b = n;
    a[0] = (char)n;
    return (long)((unsigned long)a & 63) + (long)((unsigned long)&b & 31) + a[0] + b;
}

static long after_storage(int n)
{
    int v[n];
    v[0] = n;
    v[n - 1] = 2 * n;
    return sink(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
                24, 25, 26, 27, 28, 29, v[0] + v[n - 1]);
}

static long scoped(int n)
{
    long total = 0;
    for (int i = 0; i < n; i++) {
        char buf[i % 7 + 200];
        buf[0] = (char)i;
        total += buf[0] + (long)sizeof buf;
    }
    return total;
}

int main(void)
{
    long r = 0;
    for (int i = 1; i < 5; i++)
        r += at(i);
    r += after_storage(5);
    r += scoped(300000) & 0xffff;
    return (int)r & 0xff;
}
