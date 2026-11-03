//! A record whose last integer piece runs past the end of the record, on
//! RISC-V64 (M6a). GCC 14 flattens a packed `{ double; int m : 22; }` into a
//! `double` at 0 and an `int` at 8, though the record has 11 bytes, and passes
//! the two in `fa0` and a general register; the load of the second piece stops
//! at the end of the record, and the store of an incoming piece does too. The
//! random record differential of M6a found the shape (seed 20261108): EvoCC
//! refused it with E3101, because the mark did not admit a piece that leaves
//! the record. Four builds of a callee (GCC 14 and EvoCC at -O0 and -O2) meet four
//! builds of a driver in all 16 pairs, with the record first in
//! the list, after seven integers, after eight integers and after eight
//! doubles, and as a result. Every pair prints what the pair of GCC 14 at -O0
//! prints.

mod riscv64_lane;
use riscv64_lane as lane;

const CALLEE: &str = r#"
#define PACKED __attribute__((packed))
struct PACKED p1 { double d; int m : 22; };
struct PACKED p2 { double d; int m : 17; };
struct PACKED p3 { float f; int m : 20; };
struct PACKED p4 { double d; long m : 40; };
struct PACKED p5 { float f; short s : 9; };
struct PACKED p6 { double d; char c; };
#define SHAPE(N, T, VALUE) \
    long first_##N(struct T r) { return (long)(r.d * 4) + VALUE; } \
    long late_##N(long a0, long a1, long a2, long a3, long a4, long a5, long a6, struct T r) { return a0 + a1 + a2 + a3 + a4 + a5 + a6 + (long)(r.d * 4) + VALUE; } \
    long full_##N(long a0, long a1, long a2, long a3, long a4, long a5, long a6, long a7, struct T r) { return a0 + a7 + (long)(r.d * 4) + VALUE; } \
    long float_##N(double f0, double f1, double f2, double f3, double f4, double f5, double f6, double f7, struct T r) { return (long)(f0 + f7) + (long)(r.d * 4) + VALUE; } \
    struct T same_##N(struct T r) { return r; } \
    struct T make_##N(double d, long m) { struct T r; __builtin_memset(&r, 0, sizeof r); r.d = d; r.m = m; return r; }
SHAPE(1, p1, r.m)
SHAPE(2, p2, r.m)
SHAPE(4, p4, r.m)
long first_3(struct p3 r) { return (long)(r.f * 4) + r.m; }
long late_3(long a0, long a1, long a2, long a3, long a4, long a5, long a6, struct p3 r) { return a0 + a6 + (long)(r.f * 4) + r.m; }
long full_3(long a0, long a1, long a2, long a3, long a4, long a5, long a6, long a7, struct p3 r) { return a0 + a7 + (long)(r.f * 4) + r.m; }
struct p3 same_3(struct p3 r) { return r; }
struct p3 make_3(double d, long m) { struct p3 r; __builtin_memset(&r, 0, sizeof r); r.f = (float)d; r.m = m; return r; }
long first_5(struct p5 r) { return (long)(r.f * 4) + r.s; }
struct p5 same_5(struct p5 r) { return r; }
struct p5 make_5(double d, long m) { struct p5 r; __builtin_memset(&r, 0, sizeof r); r.f = (float)d; r.s = m; return r; }
long first_6(struct p6 r) { return (long)(r.d * 4) + r.c; }
struct p6 same_6(struct p6 r) { return r; }
struct p6 make_6(double d, long m) { struct p6 r; __builtin_memset(&r, 0, sizeof r); r.d = d; r.c = m; return r; }
"#;

const DRIVER: &str = r#"
#include <stdio.h>
#define PACKED __attribute__((packed))
struct PACKED p1 { double d; int m : 22; };
struct PACKED p2 { double d; int m : 17; };
struct PACKED p3 { float f; int m : 20; };
struct PACKED p4 { double d; long m : 40; };
struct PACKED p5 { float f; short s : 9; };
struct PACKED p6 { double d; char c; };
#define DECLARE(N, T) \
    long first_##N(struct T); \
    long late_##N(long, long, long, long, long, long, long, struct T); \
    long full_##N(long, long, long, long, long, long, long, long, struct T); \
    long float_##N(double, double, double, double, double, double, double, double, struct T); \
    struct T same_##N(struct T); \
    struct T make_##N(double, long);
DECLARE(1, p1)
DECLARE(2, p2)
DECLARE(4, p4)
long first_3(struct p3);
long late_3(long, long, long, long, long, long, long, struct p3);
long full_3(long, long, long, long, long, long, long, long, struct p3);
struct p3 same_3(struct p3);
struct p3 make_3(double, long);
long first_5(struct p5);
struct p5 same_5(struct p5);
struct p5 make_5(double, long);
long first_6(struct p6);
struct p6 same_6(struct p6);
struct p6 make_6(double, long);
static unsigned long long mix(unsigned long long acc, long v) { return (acc ^ (unsigned long long)v) * 1099511628211ULL; }
static const double D[] = { 0.0, 1.5, -2.25, 100.75, -1000.5 };
static const long M[] = { 0, 1, -1, 5, -77, 1000, -1000, 65535, -65536, 100000, -100000, 4194303 };
int main(void)
{
    unsigned long long a1 = 14695981039346656037ULL, a2 = a1, a3 = a1, a4 = a1, a5 = a1, a6 = a1;
    for (unsigned i = 0; i < sizeof D / sizeof D[0]; i++)
        for (unsigned j = 0; j < sizeof M / sizeof M[0]; j++) {
            double d = D[i];
            long m = M[j];
            struct p1 r1 = make_1(d, m & 0xfffff);
            struct p2 r2 = make_2(d, m & 0xffff);
            struct p3 r3 = make_3(d, m & 0x3ffff);
            struct p4 r4 = make_4(d, m * 1000);
            struct p5 r5 = make_5(d, m & 0xff);
            struct p6 r6 = make_6(d, m & 0x3f);
            struct p1 s1 = same_1(r1);
            struct p2 s2 = same_2(r2);
            struct p3 s3 = same_3(r3);
            struct p4 s4 = same_4(r4);
            struct p5 s5 = same_5(r5);
            struct p6 s6 = same_6(r6);
            a1 = mix(mix(mix(a1, first_1(r1)), late_1(1, 2, 3, 4, 5, 6, 7, r1)), full_1(1, 2, 3, 4, 5, 6, 7, 8, r1));
            a1 = mix(mix(a1, float_1(1, 2, 3, 4, 5, 6, 7, 8, r1)), first_1(s1) + s1.m);
            a2 = mix(mix(mix(a2, first_2(r2)), late_2(1, 2, 3, 4, 5, 6, 7, r2)), full_2(1, 2, 3, 4, 5, 6, 7, 8, r2));
            a2 = mix(mix(a2, float_2(1, 2, 3, 4, 5, 6, 7, 8, r2)), first_2(s2) + s2.m);
            a3 = mix(mix(mix(a3, first_3(r3)), late_3(1, 2, 3, 4, 5, 6, 7, r3)), full_3(1, 2, 3, 4, 5, 6, 7, 8, r3));
            a3 = mix(a3, first_3(s3) + s3.m);
            a4 = mix(mix(mix(a4, first_4(r4)), late_4(1, 2, 3, 4, 5, 6, 7, r4)), full_4(1, 2, 3, 4, 5, 6, 7, 8, r4));
            a4 = mix(mix(a4, float_4(1, 2, 3, 4, 5, 6, 7, 8, r4)), first_4(s4) + s4.m);
            a5 = mix(mix(a5, first_5(r5)), first_5(s5) + s5.s);
            a6 = mix(mix(a6, first_6(r6)), first_6(s6) + s6.c);
        }
    printf("p1 %016llx\np2 %016llx\np3 %016llx\np4 %016llx\np5 %016llx\np6 %016llx\n", a1, a2, a3, a4, a5, a6);
    printf("sizes %zu %zu %zu %zu %zu %zu\n", sizeof(struct p1), sizeof(struct p2), sizeof(struct p3), sizeof(struct p4), sizeof(struct p5), sizeof(struct p6));
    return 0;
}
"#;

/// GCC 14 decides the placement of these shapes. Clang 19 passes a packed
/// record with a bit-field differently, and a program of Clang 19 alone
/// crashes on them (`clang0` with `clang0`), so Clang 19 takes no part.
const BUILDS: [&str; 4] = ["gcc0", "gcc2", "evo0", "evo2"];

fn objects(unit: &str) -> String {
    format!(
        "$GCC -O0 -c {unit}.c -o {unit}.gcc0.o\n$GCC -O2 -c {unit}.c -o {unit}.gcc2.o\n\
         $AS {unit}-evo0.s -o {unit}.evo0.o\n$AS {unit}-evo2.s -o {unit}.evo2.o\n\
         $CLANG -c {unit}-evo0.s -o {unit}.evo0.llvm.o\n$CLANG -c {unit}-evo2.s -o {unit}.evo2.llvm.o\n"
    )
}

#[test]
fn a_record_whose_last_piece_leaves_the_record_crosses_calls_as_gcc_14_passes_it() {
    let directory = lane::directory("record-pieces");
    for (unit, source) in [("callee", CALLEE), ("driver", DRIVER)] {
        std::fs::write(directory.join(format!("{unit}.c")), source).unwrap();
        for (suffix, level) in [("evo0", "-O0"), ("evo2", "-O2")] {
            lane::compile(&directory, &format!("{unit}-{suffix}"), &[level], source);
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
    assert!(oracle.contains("sizes 11 11 7 13 6 9"), "{oracle}");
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
