//! A record with a `_Float16` member on RISC-V64 (M6b). GCC 14 and Clang 19
//! flatten a record of at most two scalars, and a half among them travels
//! NaN-boxed in `fa0`/`fa1`; with an integer scalar the integer goes to `a0`;
//! more than two scalars use the integer registers. EvoCC refused the record
//! with E3049. Six builds of a callee (GCC 14, Clang 19 and EvoCC at -O0 and
//! -O2) meet six builds of a driver in all 36 pairs, and every pair prints what
//! the pair of GCC 14 at -O0 prints. The records hold arbitrary bit patterns,
//! signaling NaNs included, so a move that changes a bit shows.

mod riscv64_lane;
use riscv64_lane as lane;

const SHAPES: &str = r#"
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

const CALLEE: &str = r#"
#define ID(N) struct N N##_id(struct N x) { return x; }
#define TWO(N) struct N N##_two(int i, struct N x, double d, struct N y) { return i % 2 ? x : y; }
#define MANY(N) struct N N##_many(double d0, double d1, double d2, double d3, double d4, double d5, double d6, struct N x, struct N y) { return y; }
#define STK(N) struct N N##_stk(long a, long b, long c, long d, long e, long f, long g, long k, struct N x, struct N y) { return x; }
#define BACK(N) extern struct N N##_back(struct N, struct N, int); struct N N##_call(struct N x, struct N y) { return N##_back(y, x, 3); }
#define ALL(N) ID(N) TWO(N) MANY(N) STK(N) BACK(N)
ALL(R1) ALL(R2) ALL(R3) ALL(R4) ALL(R5) ALL(R6) ALL(R7) ALL(R8) ALL(R9) ALL(R10) ALL(R11) ALL(R12) ALL(R13) ALL(R14)
"#;

const DRIVER: &str = r#"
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

fn objects(unit: &str) -> String {
    format!(
        "$GCC -O0 -c {unit}.c -o {unit}.gcc0.o\n$GCC -O2 -c {unit}.c -o {unit}.gcc2.o\n\
         $CLANG -O0 -c {unit}.c -o {unit}.clang0.o\n$CLANG -O2 -c {unit}.c -o {unit}.clang2.o\n\
         $AS {unit}-evo0.s -o {unit}.evo0.o\n$AS {unit}-evo2.s -o {unit}.evo2.o\n"
    )
}

#[test]
fn a_record_with_a_half_crosses_a_call_as_gcc_14_and_clang_19_pass_it() {
    let directory = lane::directory("half-records");
    for (unit, body) in [("callee", CALLEE), ("driver", DRIVER)] {
        let source = format!("{SHAPES}{body}");
        std::fs::write(directory.join(format!("{unit}.c")), &source).unwrap();
        for (suffix, level) in [("evo0", "-O0"), ("evo2", "-O2")] {
            lane::compile(&directory, &format!("{unit}-{suffix}"), &[level], &source);
        }
    }
    let mut script = String::from(lane::TOOLS);
    script.push_str(&objects("callee"));
    script.push_str(&objects("driver"));
    script.push_str("set +e\nfail=0\n");
    for driver in BUILDS {
        for callee in BUILDS {
            script.push_str(&format!(
                "$GCC -static driver.{driver}.o callee.{callee}.o -o pair.{driver}.{callee} || fail=1\n\
                 qemu-riscv64 ./pair.{driver}.{callee} > pair.{driver}.{callee}.out 2>&1 || fail=1\n"
            ));
        }
    }
    script.push_str("exit $fail\n");
    lane::expect_success("RISC-V64", &lane::qemu(&directory, &script), &directory);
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
