//! An over-aligned object in a function that also has a variable-length array
//! (M6a). Both RISC-V64 and x86-64 refused the pair. A frame that is
//! over-aligned and dynamic addresses its fixed slots from a base that is
//! computed from the frame pointer, as AArch64 does. Each function below
//! checks the alignment of its objects and computes a value that does not
//! depend on an address; the output of EvoCC at -O0 and -O2 equals that of
//! GCC 14, under QEMU on both targets and under Rosetta on x86-64.

#[path = "riscv64_lane/mod.rs"]
mod riscv64;
#[path = "x86_64_lane/mod.rs"]
mod x86_64;

const PROGRAM: &str = r#"
#include <alloca.h>
#include <stdarg.h>
#include <stdio.h>
typedef unsigned long u64;
#define OK(p, a) ((((u64)(p)) & ((a) - 1)) == 0)
__attribute__((noinline)) void fill(char *p, unsigned long n, int seed) { for (unsigned long i = 0; i < n; i++) p[i] = (char)(i * 7 + seed); }
__attribute__((noinline)) unsigned sum(const char *p, unsigned long n) { unsigned s = 17; for (unsigned long i = 0; i < n; i++) s = s * 31 + (unsigned char)p[i]; return s; }
__attribute__((noinline)) long id(long x) { return x; }

__attribute__((noinline)) unsigned one(int n)
{
    _Alignas(32) char buf[48];
    char vla[n];
    fill(buf, sizeof buf, 1);
    fill(vla, n, 2);
    return sum(buf, sizeof buf) * 3 + sum(vla, n) + 1000000u * OK(buf, 32) + 100000u * OK(vla, 16);
}
__attribute__((noinline)) unsigned sixty_four(int n)
{
    _Alignas(64) char buf[64];
    char vla[n];
    fill(buf, sizeof buf, 3);
    fill(vla, n, 4);
    return sum(buf, sizeof buf) * 5 + sum(vla, n) + 1000000u * OK(buf, 64) + 100000u * OK(vla, 16);
}
__attribute__((noinline)) unsigned big(int n)
{
    _Alignas(256) char buf[300];
    char vla[n];
    fill(buf, sizeof buf, 5);
    fill(vla, n, 6);
    return sum(buf, sizeof buf) * 7 + sum(vla, n) + 1000000u * OK(buf, 256) + 100000u * OK(vla, 16);
}
__attribute__((noinline)) unsigned two(int n, int m)
{
    _Alignas(64) char buf[64];
    _Alignas(32) char small[32];
    char a[n];
    fill(buf, sizeof buf, 7);
    char b[m];
    fill(small, sizeof small, 8);
    fill(a, n, 9);
    fill(b, m, 10);
    return sum(buf, 64) + sum(small, 32) * 3 + sum(a, n) * 5 + sum(b, m) * 7 + 1000000u * (OK(buf, 64) + OK(small, 32)) + 100000u * (OK(a, 16) + OK(b, 16));
}
__attribute__((noinline)) unsigned loop(int n)
{
    _Alignas(64) char buf[64];
    unsigned total = 0;
    fill(buf, sizeof buf, 11);
    for (int i = 1; i <= 4; i++) {
        char vla[n + i];
        fill(vla, n + i, i);
        total += sum(vla, n + i) + 1000000u * OK(vla, 16) + 10000000u * OK(buf, 64);
    }
    return total + sum(buf, sizeof buf);
}
__attribute__((noinline)) unsigned with_alloca(int n)
{
    _Alignas(32) char buf[32];
    char *p = alloca(n);
    fill(buf, sizeof buf, 12);
    fill(p, n, 13);
    return sum(buf, sizeof buf) + sum(p, n) * 3 + 1000000u * OK(buf, 32) + 100000u * OK(p, 16);
}
__attribute__((noinline)) unsigned many(long a, long b, long c, long d, long e, long f, long g, long h, long i, long j, int n)
{
    _Alignas(64) long buf[8];
    long vla[n];
    for (int k = 0; k < 8; k++) buf[k] = a + b + k;
    for (int k = 0; k < n; k++) vla[k] = id(c + d + e + f + g + h + i + j + k);
    unsigned long t = 0;
    for (int k = 0; k < 8; k++) t += (unsigned long)buf[k] * (k + 1);
    for (int k = 0; k < n; k++) t += (unsigned long)vla[k] * 3;
    return (unsigned)t + 1000000u * OK(buf, 64);
}
__attribute__((noinline)) unsigned variadic(int n, ...)
{
    _Alignas(64) int buf[4];
    char vla[n];
    va_list ap;
    unsigned s = 0;
    va_start(ap, n);
    for (int k = 0; k < n; k++) { buf[k & 3] = va_arg(ap, int); vla[k] = (char)buf[k & 3]; s = s * 33 + (unsigned)buf[k & 3]; }
    va_end(ap);
    return s + sum(vla, n) + 1000000u * OK(buf, 64);
}
__attribute__((noinline)) double floats(int n, double x)
{
    _Alignas(32) double buf[4] = { x, x * 2, x * 3, x * 4 };
    double vla[n];
    double keep = x * 0.5;
    for (int k = 0; k < n; k++) vla[k] = (double)id(k) * keep + buf[k & 3];
    double t = 0;
    for (int k = 0; k < n; k++) t += vla[k] + (double)id(k);
    return t + keep + OK(buf, 32);
}
__attribute__((noinline)) unsigned pressure(long a, long b, long c, long d, int n)
{
    _Alignas(64) char buf[64];
    char vla[n];
    long x1 = a * 3, x2 = b * 5, x3 = c * 7, x4 = d * 11, x5 = a + b, x6 = c + d, x7 = a ^ d, x8 = b ^ c;
    long y1 = id(x1) + x2, y2 = id(x3) + x4, y3 = id(x5) + x6, y4 = id(x7) + x8;
    fill(buf, sizeof buf, 14);
    fill(vla, n, 15);
    return (unsigned)(x1 + x2 + x3 + x4 + x5 + x6 + x7 + x8 + y1 + y2 + y3 + y4) + sum(buf, 64) + sum(vla, n) + 1000000u * OK(buf, 64);
}
static unsigned recurse(int depth, int n)
{
    _Alignas(32) char buf[32];
    char vla[n + depth];
    fill(buf, sizeof buf, depth);
    fill(vla, n + depth, depth + 1);
    unsigned below = depth ? recurse(depth - 1, n) : 0;
    return below * 3 + sum(buf, sizeof buf) + sum(vla, n + depth) + 1000000u * OK(buf, 32);
}
int main(void)
{
    printf("one %u %u\n", one(5), one(33));
    printf("sixty_four %u %u\n", sixty_four(1), sixty_four(100));
    printf("big %u %u\n", big(3), big(257));
    printf("two %u %u\n", two(7, 9), two(40, 1));
    printf("loop %u\n", loop(6));
    printf("alloca %u\n", with_alloca(21));
    printf("many %u %u\n", many(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 3), many(10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 12));
    printf("variadic %u %u\n", variadic(5, 1, 2, 3, 4, 5), variadic(1, 99));
    printf("floats %g %g\n", floats(6, 1.5), floats(3, -2.25));
    printf("pressure %u\n", pressure(1, 2, 3, 4, 9));
    printf("recurse %u\n", recurse(5, 7));
    return 0;
}
"#;

#[test]
fn an_over_aligned_object_and_a_vla_share_a_frame_on_riscv64() {
    let directory = riscv64::directory("alignvla");
    std::fs::write(directory.join("prog.c"), PROGRAM).unwrap();
    for level in ["-O0", "-O2"] {
        riscv64::compile(&directory, &format!("evo{level}"), &[level], PROGRAM);
    }
    let mut script = String::from(riscv64::TOOLS);
    script.push_str(
        "$GCC -O0 -static prog.c -o gcc0\n$GCC -O2 -static prog.c -o gcc2\n\
         $CLANG -O2 -c prog.c -o clang2.o\n$GCC -static clang2.o -o clang2\n\
         qemu-riscv64 ./gcc0 > gcc0.out\nqemu-riscv64 ./gcc2 > gcc2.out\nqemu-riscv64 ./clang2 > clang2.out\n\
         for l in -O0 -O2; do\n\
           $AS evo$l.s -o evo$l.o\n$GCC -static evo$l.o -o evo$l\n$CLANG -c evo$l.s -o evo$l.llvm.o\n\
           qemu-riscv64 ./evo$l > evo$l.out\n\
         done\n",
    );
    riscv64::expect_success("RISC-V64", &riscv64::qemu(&directory, &script), &directory);
    let oracle = riscv64::printed(&directory, "gcc0.out");
    assert!(
        oracle.contains("one ") && oracle.contains("recurse "),
        "{oracle}"
    );
    for other in ["gcc2.out", "clang2.out", "evo-O0.out", "evo-O2.out"] {
        assert_eq!(
            riscv64::printed(&directory, other),
            oracle,
            "{other}; retained {}",
            directory.display()
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn an_over_aligned_object_and_a_vla_share_a_frame_on_x86_64() {
    let directory = x86_64::directory("alignvla");
    std::fs::write(directory.join("prog.c"), PROGRAM).unwrap();
    for level in ["-O0", "-O2"] {
        x86_64::compile(&directory, &format!("evo{level}"), &[level], PROGRAM);
    }
    let build = "set -e\ngcc-14 -O0 prog.c -o gcc0\ngcc-14 -O2 prog.c -o gcc2\nclang-19 -O2 prog.c -o clang2\n\
                 gcc-14 -O0 -static prog.c -o gcc0.static\n\
                 for l in -O0 -O2; do gcc-14 evo$l.s -o evo$l; gcc-14 -static evo$l.s -o evo$l.static; done\n\
                 ./gcc0 > gcc0.out\n./gcc2 > gcc2.out\n./clang2 > clang2.out\n\
                 ./evo-O0 > evo-O0.out\n./evo-O2 > evo-O2.out\n";
    x86_64::expect_success("Rosetta", &x86_64::amd64(&directory, build), &directory);
    let qemu_script = "set -e\nqemu-x86_64 -cpu qemu64 ./gcc0.static > gcc0.qemu\n\
                       qemu-x86_64 -cpu qemu64 ./evo-O0.static > evo-O0.qemu\n\
                       qemu-x86_64 -cpu qemu64 ./evo-O2.static > evo-O2.qemu\n";
    x86_64::expect_success("QEMU", &x86_64::qemu(&directory, qemu_script), &directory);
    let oracle = x86_64::printed(&directory, "gcc0.out");
    assert!(
        oracle.contains("one ") && oracle.contains("recurse "),
        "{oracle}"
    );
    for other in ["gcc2.out", "clang2.out", "evo-O0.out", "evo-O2.out"] {
        assert_eq!(
            x86_64::printed(&directory, other),
            oracle,
            "{other}; retained {}",
            directory.display()
        );
    }
    let qemu_oracle = x86_64::printed(&directory, "gcc0.qemu");
    assert_eq!(qemu_oracle, oracle, "QEMU and Rosetta agree on GCC");
    for other in ["evo-O0.qemu", "evo-O2.qemu"] {
        assert_eq!(
            x86_64::printed(&directory, other),
            oracle,
            "{other}; retained {}",
            directory.display()
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}
