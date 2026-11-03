//! `_Float16` on x86-64 (M6b). GCC 14 and Clang 19 pass a half in the low 16
//! bits of an SSE register (`xmm0` to `xmm7`) and in an 8-byte stack slot once
//! those are used; a variadic half is not promoted, and the count in `%al`
//! includes it. A result is in `xmm0`. A conversion calls `__extendhfsf2`,
//! `__extendhfdf2`, `__truncsfhf2` or `__truncdfhf2`. Six builds of a callee
//! (GCC 14, Clang 19 and EvoCC at -O0 and -O2) meet six builds of a driver in
//! all 36 pairs, and every pair prints what the pair of GCC 14 at -O0 prints,
//! over all 65,536 half values, so that EvoCC is tested as a caller, as a
//! callee and as both. A second program holds the records with halves.

mod x86_64_lane;
use x86_64_lane as lane;

const CALLEE: &str = r#"
#include <stdarg.h>
typedef _Float16 h;
extern h h_back(h, h, h, h, h, h, h, h, h, h);
h h_id(h x) { return x; }
h h_add(h a, h b) { return (h)((float)a + (float)b); }
float h_tof(h x) { return (float)x; }
h h_fromf(float x) { return (h)x; }
h h_fromd(double x) { return (h)x; }
long double h_tol(h x) { return (long double)x; }
h h_froml(long double x) { return (h)x; }
h h_mix(int i, h a, double d, h b) { return (h)((float)a * 2.0f + (float)b + (float)d + (float)i); }
h h_many(h a, h b, h c, h d, h e, h f, h g, h q, h i, h j)
{
    return (h)((float)a + 2 * (float)b + 3 * (float)c + 4 * (float)d + 5 * (float)e + 6 * (float)f + 7 * (float)g + 8 * (float)q + 9 * (float)i + 10 * (float)j);
}
h h_ints(long a, long b, long c, long d, long e, long f, long g, long q, h x, h y) { return (h)((float)x - (float)y + (float)(a + b + c + d + e + f + g + q)); }
h h_floats(double d0, double d1, double d2, double d3, double d4, double d5, double d6, double d7, h x, h y)
{
    return (h)((float)x + (float)y * 2 + (float)(d0 + d1 + d2 + d3 + d4 + d5 + d6 + d7));
}
h h_stack(double d0, double d1, double d2, double d3, double d4, double d5, double d6, double d7,
          long a0, long a1, long a2, long a3, long a4, long a5, long a6, long a7, h x, h y, h z)
{
    return (h)((float)x + (float)y * 2 + (float)z * 3 + (float)(d0 + d7) + (float)(a0 + a7));
}
h h_call(h (*f)(h, h), h a, h b) { return f(b, a); }
h h_calls_back(h a, h b) { return h_back(b, a, a, b, a, b, a, b, a, b); }
h h_chain(h a) { return h_id(h_add(a, h_id(a))); }
unsigned h_va(int n, ...)
{
    va_list ap;
    unsigned s = 0;
    va_start(ap, n);
    for (int i = 0; i < n; i++) { h v = va_arg(ap, h); unsigned short b; __builtin_memcpy(&b, &v, 2); s = s * 31 + b; }
    va_end(ap);
    return s;
}
"#;

const DRIVER: &str = r#"
#include <stdio.h>
#include <string.h>
typedef _Float16 h;
extern h h_id(h);
extern h h_add(h, h);
extern float h_tof(h);
extern h h_fromf(float);
extern h h_fromd(double);
extern long double h_tol(h);
extern h h_froml(long double);
extern h h_mix(int, h, double, h);
extern h h_many(h, h, h, h, h, h, h, h, h, h);
extern h h_ints(long, long, long, long, long, long, long, long, h, h);
extern h h_floats(double, double, double, double, double, double, double, double, h, h);
extern h h_stack(double, double, double, double, double, double, double, double, long, long, long, long, long, long, long, long, h, h, h);
extern h h_call(h (*)(h, h), h, h);
extern h h_calls_back(h, h);
extern h h_chain(h);
extern unsigned h_va(int, ...);
static h from_bits(unsigned b) { unsigned short s = (unsigned short)b; h x; memcpy(&x, &s, 2); return x; }
static unsigned bits(h x) { unsigned short s; memcpy(&s, &x, 2); return s; }
static unsigned fbits(float f) { unsigned u; memcpy(&u, &f, 4); return u; }
static unsigned long long lbits(long double v)
{
    unsigned char b[16] = { 0 };
    unsigned long long a = 0;
    memcpy(b, &v, 10);
    for (int i = 0; i < 10; i++) a = a * 131 + b[i];
    return a;
}
static unsigned long long mix(unsigned long long acc, unsigned v) { return (acc ^ v) * 1099511628211ULL; }
h h_back(h a, h b, h c, h d, h e, h f, h g, h q, h i, h j)
{
    return (h)((float)a - (float)b + 3 * (float)c - (float)d + (float)e + 2 * (float)f - (float)g + (float)q + (float)i - (float)j);
}
static h sub(h a, h b) { return (h)((float)a - 3 * (float)b); }
int main(void)
{
    enum { N = 16 };
    unsigned long long acc[N];
    for (int k = 0; k < N; k++) acc[k] = 14695981039346656037ULL;
    for (unsigned i = 0; i < 65536; i++) {
        h x = from_bits(i), y = from_bits((i * 31 + 7) & 0xffff), z = from_bits((i * 17 + 3) & 0xffff);
        acc[0] = mix(acc[0], bits(h_id(x)));
        acc[1] = mix(acc[1], bits(h_add(x, y)));
        acc[2] = mix(acc[2], fbits(h_tof(x)));
        acc[3] = mix(acc[3], bits(h_fromf((float)((int)i * 37 - 500000) * 0.01f)));
        acc[4] = mix(acc[4], bits(h_fromd((double)((int)i * 37 - 500000) * 0.01)));
        acc[5] = mix(acc[5], bits(h_mix((int)i - 30000, x, (double)y, z)));
        acc[6] = mix(acc[6], bits(h_many(x, y, z, x, y, z, x, y, z, x)));
        acc[7] = mix(acc[7], bits(h_ints(1, 2, 3, 4, 5, 6, 7, (long)i, x, y)));
        acc[8] = mix(acc[8], bits(h_floats(1, 2, 3, 4, 5, 6, 7, 8.5, x, y)));
        acc[9] = mix(acc[9], bits(h_stack(1, 2, 3, 4, 5, 6, 7, 8, 11, 12, 13, 14, 15, 16, 17, 18, x, y, z)));
        acc[10] = mix(acc[10], bits(h_call(sub, x, y)));
        acc[11] = mix(acc[11], bits(h_calls_back(x, y)));
        acc[12] = mix(acc[12], bits(h_chain(x)));
        acc[13] = mix(acc[13], h_va(3, x, y, z));
        acc[14] = mix(acc[14], (unsigned)lbits(h_tol(x)));
        acc[15] = mix(acc[15], bits(h_froml((long double)((int)i * 37 - 500000) * 0.01L)));
    }
    const char *names[N] = { "id", "add", "tof", "fromf", "fromd", "mix", "many", "ints", "floats", "stack", "call", "back", "chain", "va", "tol", "froml" };
    for (int k = 0; k < N; k++) printf("%s %016llx\n", names[k], acc[k]);
    return 0;
}
"#;

const RECORD_SHAPES: &str = r#"
typedef _Float16 h;
struct R1 { h a; };
struct R2 { h a, b; };
struct R3 { h a; float b; };
struct R4 { h a; int b; };
struct R5 { h a, b, c, d; };
struct R6 { h a, b; double c; };
struct R7 { float a; h b; };
struct R8 { h a; double b; };
struct R9 { double a; h b; };
struct R10 { int a; h b; };
struct R11 { h a[2]; };
struct R12 { struct R1 x; h y; };
struct R13 { h a; char c; };
struct R14 { h a; long b; };
"#;

const RECORD_CALLEE: &str = r#"
#define ID(N) struct N N##_id(struct N x) { return x; }
#define TWO(N) struct N N##_two(int i, struct N x, double d, struct N y) { return i % 2 ? x : y; }
#define MANY(N) struct N N##_many(double d0, double d1, double d2, double d3, double d4, double d5, double d6, struct N x, struct N y) { return y; }
#define STK(N) struct N N##_stk(long a, long b, long c, long d, long e, long f, long g, long k, struct N x, struct N y) { return x; }
#define BACK(N) extern struct N N##_back(struct N, struct N, int); struct N N##_call(struct N x, struct N y) { return N##_back(y, x, 3); }
#define ALL(N) ID(N) TWO(N) MANY(N) STK(N) BACK(N)
ALL(R1) ALL(R2) ALL(R3) ALL(R4) ALL(R5) ALL(R6) ALL(R7) ALL(R8) ALL(R9) ALL(R10) ALL(R11) ALL(R12) ALL(R13) ALL(R14)
"#;

const RECORD_DRIVER: &str = r#"
#include <stdio.h>
#include <string.h>
#define DECL(N) extern struct N N##_id(struct N); extern struct N N##_two(int, struct N, double, struct N); \
    extern struct N N##_many(double, double, double, double, double, double, double, struct N, struct N); \
    extern struct N N##_stk(long, long, long, long, long, long, long, long, struct N, struct N); \
    extern struct N N##_call(struct N, struct N);
DECL(R1) DECL(R2) DECL(R3) DECL(R4) DECL(R5) DECL(R6) DECL(R7) DECL(R8) DECL(R9) DECL(R10) DECL(R11) DECL(R12) DECL(R13) DECL(R14)
#define BACK(N) struct N N##_back(struct N x, struct N y, int k) { return k & 1 ? x : y; }
BACK(R1) BACK(R2) BACK(R3) BACK(R4) BACK(R5) BACK(R6) BACK(R7) BACK(R8) BACK(R9) BACK(R10) BACK(R11) BACK(R12) BACK(R13) BACK(R14)
static unsigned long long seed = 88172645463325252ULL;
static unsigned next(void) { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; return (unsigned)(seed >> 24); }
static unsigned long long mix(unsigned long long acc, const void *p, unsigned n)
{
    const unsigned char *q = p;
    for (unsigned i = 0; i < n; i++) acc = (acc ^ q[i]) * 1099511628211ULL;
    return acc;
}
/* The members only: the padding of a record is unspecified. */
#define F(acc, m) acc = mix(acc, &(m), sizeof(m))
#define HASH_R1(acc, v) F(acc, v.a)
#define HASH_R2(acc, v) F(acc, v.a); F(acc, v.b)
#define HASH_R3(acc, v) F(acc, v.a); F(acc, v.b)
#define HASH_R4(acc, v) F(acc, v.a); F(acc, v.b)
#define HASH_R5(acc, v) F(acc, v.a); F(acc, v.b); F(acc, v.c); F(acc, v.d)
#define HASH_R6(acc, v) F(acc, v.a); F(acc, v.b); F(acc, v.c)
#define HASH_R7(acc, v) F(acc, v.a); F(acc, v.b)
#define HASH_R8(acc, v) F(acc, v.a); F(acc, v.b)
#define HASH_R9(acc, v) F(acc, v.a); F(acc, v.b)
#define HASH_R10(acc, v) F(acc, v.a); F(acc, v.b)
#define HASH_R11(acc, v) F(acc, v.a[0]); F(acc, v.a[1])
#define HASH_R12(acc, v) F(acc, v.x.a); F(acc, v.y)
#define HASH_R13(acc, v) F(acc, v.a); F(acc, v.c)
#define HASH_R14(acc, v) F(acc, v.a); F(acc, v.b)
#define FILL(x) do { unsigned char b[sizeof x]; for (unsigned k = 0; k < sizeof b; k++) b[k] = (unsigned char)next(); memcpy(&x, b, sizeof b); } while (0)
#define RUN(N, acc) do { \
    struct N x, y; FILL(x); FILL(y); \
    struct N r1 = N##_id(x), r2 = N##_two((int)next(), x, 2.5, y), r3 = N##_many(1, 2, 3, 4, 5, 6, 7, x, y); \
    struct N r4 = N##_stk(1, 2, 3, 4, 5, 6, 7, 8, x, y), r5 = N##_call(x, y); \
    HASH_##N(acc, r1); HASH_##N(acc, r2); HASH_##N(acc, r3); HASH_##N(acc, r4); HASH_##N(acc, r5); } while (0)
int main(void)
{
    unsigned long long acc[14];
    for (int k = 0; k < 14; k++) acc[k] = 14695981039346656037ULL;
    for (int i = 0; i < 4000; i++) {
        RUN(R1, acc[0]); RUN(R2, acc[1]); RUN(R3, acc[2]); RUN(R4, acc[3]); RUN(R5, acc[4]); RUN(R6, acc[5]);
        RUN(R7, acc[6]); RUN(R8, acc[7]); RUN(R9, acc[8]); RUN(R10, acc[9]); RUN(R11, acc[10]); RUN(R12, acc[11]);
        RUN(R13, acc[12]); RUN(R14, acc[13]);
    }
    for (int k = 0; k < 14; k++) printf("R%d %016llx\n", k + 1, acc[k]);
    return 0;
}
"#;

const BUILDS: [&str; 6] = ["gcc0", "gcc2", "clang0", "clang2", "evo0", "evo2"];

/// The commands that make `unit.COMPILER.o` from `unit.c` (or from the
/// assembly that EvoCC wrote for it).
fn objects(unit: &str) -> String {
    format!(
        "$GCC -O0 -w -c {unit}.c -o {unit}.gcc0.o\n$GCC -O2 -w -c {unit}.c -o {unit}.gcc2.o\n\
         $CLANG -O0 -w -c {unit}.c -o {unit}.clang0.o\n$CLANG -O2 -w -c {unit}.c -o {unit}.clang2.o\n\
         $AS {unit}-evo0.s -o {unit}.evo0.o\n$AS {unit}-evo2.s -o {unit}.evo2.o\n"
    )
}

#[test]
fn a_half_crosses_a_call_on_x86_64_as_gcc_14_and_clang_19_pass_it() {
    let directory = lane::directory("half");
    for (unit, source) in [("callee", CALLEE), ("driver", DRIVER)] {
        std::fs::write(directory.join(format!("{unit}.c")), source).unwrap();
        for (suffix, level) in [("evo0", "-O0"), ("evo2", "-O2")] {
            lane::compile(&directory, &format!("{unit}-{suffix}"), &[level], source);
        }
    }
    let mut build = String::from("set -e\nGCC=gcc\nCLANG=clang-19\nAS='gcc -c'\n");
    build.push_str(&objects("callee"));
    build.push_str(&objects("driver"));
    build.push_str("set +e\nfail=0\n");
    let mut run = String::from("set +e\n");
    for driver in BUILDS {
        for callee in BUILDS {
            build.push_str(&format!(
                "gcc -static driver.{driver}.o callee.{callee}.o -o pair.{driver}.{callee} 2> pair.{driver}.{callee}.err || fail=1\n"
            ));
            run.push_str(&format!(
                "qemu-x86_64 -cpu qemu64 ./pair.{driver}.{callee} > pair.{driver}.{callee}.out 2>&1\n"
            ));
        }
    }
    build.push_str("exit $fail\n");
    run.push_str("true\n");
    lane::expect_success("x86-64 build", &lane::amd64(&directory, &build), &directory);
    lane::expect_success("x86-64 QEMU", &lane::qemu(&directory, &run), &directory);
    let oracle = lane::printed(&directory, "pair.gcc0.gcc0.out");
    assert_eq!(oracle.lines().count(), 16, "{oracle}");
    for driver in BUILDS {
        for callee in BUILDS {
            assert_eq!(
                lane::printed(&directory, &format!("pair.{driver}.{callee}.out")),
                oracle,
                "driver {driver} with callee {callee}; retained {}",
                directory.display()
            );
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_record_with_a_half_crosses_a_call_on_x86_64_as_gcc_14_and_clang_19_pass_it() {
    let directory = lane::directory("half-records");
    for (unit, text) in [("callee", RECORD_CALLEE), ("driver", RECORD_DRIVER)] {
        let source = format!("{RECORD_SHAPES}{text}");
        std::fs::write(directory.join(format!("{unit}.c")), &source).unwrap();
        for (suffix, level) in [("evo0", "-O0"), ("evo2", "-O2")] {
            lane::compile(&directory, &format!("{unit}-{suffix}"), &[level], &source);
        }
    }
    let mut build = String::from("set -e\nGCC=gcc\nCLANG=clang-19\nAS='gcc -c'\n");
    build.push_str(&objects("callee"));
    build.push_str(&objects("driver"));
    build.push_str("set +e\nfail=0\n");
    let mut run = String::from("set +e\n");
    for driver in BUILDS {
        for callee in BUILDS {
            build.push_str(&format!(
                "gcc -static driver.{driver}.o callee.{callee}.o -o pair.{driver}.{callee} 2> pair.{driver}.{callee}.err || fail=1\n"
            ));
            run.push_str(&format!(
                "qemu-x86_64 -cpu qemu64 ./pair.{driver}.{callee} > pair.{driver}.{callee}.out 2>&1\n"
            ));
        }
    }
    build.push_str("exit $fail\n");
    run.push_str("true\n");
    lane::expect_success("x86-64 build", &lane::amd64(&directory, &build), &directory);
    lane::expect_success("x86-64 QEMU", &lane::qemu(&directory, &run), &directory);
    let oracle = lane::printed(&directory, "pair.gcc0.gcc0.out");
    assert_eq!(oracle.lines().count(), 14, "{oracle}");
    for driver in BUILDS {
        for callee in BUILDS {
            assert_eq!(
                lane::printed(&directory, &format!("pair.{driver}.{callee}.out")),
                oracle,
                "driver {driver} with callee {callee}; retained {}",
                directory.display()
            );
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}
