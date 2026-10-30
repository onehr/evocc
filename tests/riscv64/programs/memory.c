/* Memory copies of every size class, packed members at odd offsets, volatile
 * accesses, __int128 pairs, variable-length arrays and nested allocation. */
typedef unsigned long u64; typedef unsigned char u8;
struct s3 { char a, b, c; };
struct s12 { int a, b, c; };
struct s24 { long a, b, c; };
struct big { long v[40]; };
struct odd { char t[1001]; };
struct __attribute__((packed)) pk { char c; int i; long l; short h; };
volatile int vglobal;
volatile long vlong;

static unsigned checksum(const void *p, unsigned n) {
    const u8 *b = p; unsigned h = 5381;
    while (n--) h = h * 33 + *b++;
    return h;
}
int main(void) {
    struct s3 a3 = { 1, 2, 3 }, b3; b3 = a3;
    struct s12 a12 = { 10, 20, 30 }, b12; b12 = a12;
    struct s24 a24 = { 100, 200, 300 }, b24; b24 = a24;
    struct big x, y; for (int i = 0; i < 40; i++) x.v[i] = i * 7; y = x;
    struct odd o1, o2; for (int i = 0; i < 1001; i++) o1.t[i] = (char)(i * 3); o2 = o1;
    struct pk p; p.c = 1; p.i = -5; p.l = 0x1122334455667788L; p.h = 0x7bcd;
    struct pk q = p;
    long r = q.i + q.l + q.h + q.c;
    vglobal = 3; vglobal += 4; vlong = 77; vlong = vlong * 2;
    __int128 w = ((__int128)1 << 100) + 12345; __int128 z = w * 3;
    int n = vglobal + 3;
    int vla[n]; for (int i = 0; i < n; i++) vla[i] = i * i;
    int s = 0; for (int i = 0; i < n; i++) s += vla[i];
    {
        char buf[n * 5]; for (int i = 0; i < n * 5; i++) buf[i] = (char)i;
        s += (int)checksum(buf, n * 5);
    }
    unsigned t = (unsigned)(b3.a + b3.c + b12.b + b24.c + (int)y.v[39] + (int)r + (int)(z >> 98) + s + (int)vlong);
    t += checksum(&y, sizeof y) + checksum(&o2, sizeof o2) + checksum(&q, sizeof q);
    return t & 0xff;
}
