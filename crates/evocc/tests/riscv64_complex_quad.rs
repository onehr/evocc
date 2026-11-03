//! The product and the quotient of `_Complex long double` on RISC-V64 (M6a).
//! GCC 14 and Clang 19 call libgcc's `__multc3` and `__divtc3`, which return
//! the 32-byte result through memory: the hidden pointer is `a0`, the four
//! halves of the operands take `a1` to `a7` and the stack. EvoCC does the same.
//! Six builds of a callee (GCC 14, Clang 19 and EvoCC at -O0 and -O2) meet six
//! builds of a driver in all 36 pairs, over operands that include zeros,
//! infinities, NaNs, subnormals and values that scale. Every pair prints what
//! the pair of GCC 14 at -O0 prints.

mod riscv64_lane;
use riscv64_lane as lane;

const CALLEE: &str = r#"
typedef long double _Complex cl;
typedef long double ld;
cl f_mul(cl a, cl b) { return a * b; }
cl f_div(cl a, cl b) { return a / b; }
cl f_mulr(cl a, ld b) { return a * b; }
cl f_rmul(ld a, cl b) { return a * b; }
cl f_divr(cl a, ld b) { return a / b; }
cl f_rdiv(ld a, cl b) { return a / b; }
cl f_muleq(cl a, cl b) { a *= b; return a; }
cl f_diveq(cl a, cl b) { a /= b; return a; }
cl f_mulreq(cl a, ld b) { a *= b; return a; }
cl f_chain(cl a, cl b, cl c) { return a * b / c + a; }
void f_store(cl *p, cl a, cl b) { p[0] = a * b; p[1] = a / b; }
ld f_parts(cl a, cl b) { return __real__ (a * b) + __imag__ (a / b); }
cl f_const(cl a) { return a * (3.0L + 4.0Li) / (1.0L - 2.0Li); }
cl f_many(cl a, cl b, cl c, cl d, cl e) { return a * b + c * d - e / a; }
"#;

const DRIVER: &str = r#"
#include <stdio.h>
#include <string.h>
typedef long double _Complex cl;
typedef long double ld;
extern cl f_mul(cl, cl);
extern cl f_div(cl, cl);
extern cl f_mulr(cl, ld);
extern cl f_rmul(ld, cl);
extern cl f_divr(cl, ld);
extern cl f_rdiv(ld, cl);
extern cl f_muleq(cl, cl);
extern cl f_diveq(cl, cl);
extern cl f_mulreq(cl, ld);
extern cl f_chain(cl, cl, cl);
extern void f_store(cl *, cl, cl);
extern ld f_parts(cl, cl);
extern cl f_const(cl);
extern cl f_many(cl, cl, cl, cl, cl);
static ld quad(unsigned long long high, unsigned long long low)
{
    unsigned long long w[2] = { low, high };
    ld x;
    memcpy(&x, w, 16);
    return x;
}
static const unsigned long long VALUES[][2] = {
    { 0x0000000000000000ULL, 0 }, { 0x8000000000000000ULL, 0 }, { 0x3fff000000000000ULL, 0 }, { 0xbfff000000000000ULL, 0 },
    { 0x4000800000000000ULL, 0 }, { 0x0001000000000000ULL, 0 }, { 0x0000000000000000ULL, 1 }, { 0x7ffe000000000000ULL, 0 },
    { 0x7fff000000000000ULL, 0 }, { 0xffff000000000000ULL, 0 }, { 0x7fff800000000000ULL, 0 }, { 0x7fff800000000000ULL, 0x123 },
    { 0x2000000000000000ULL, 0 }, { 0x5ffe000000000000ULL, 0x5555555555555555ULL }, { 0x3ffe123456789abcULL, 0xdef0123456789abcULL },
};
enum { COUNT = sizeof VALUES / sizeof VALUES[0], FUNCTIONS = 14 };
static unsigned long long mix(unsigned long long acc, ld part)
{
    unsigned long long w[2];
    memcpy(w, &part, 16);
    return ((acc ^ w[0]) * 1099511628211ULL ^ w[1]) * 1099511628211ULL;
}
static unsigned long long fold(unsigned long long acc, cl z) { return mix(mix(acc, __real__ z), __imag__ z); }
int main(void)
{
    unsigned long long acc[FUNCTIONS];
    for (int k = 0; k < FUNCTIONS; k++) acc[k] = 14695981039346656037ULL;
    for (int i = 0; i < COUNT; i++)
        for (int j = 0; j < COUNT; j++)
            for (int k = 0; k < COUNT; k++)
                for (int l = 0; l < COUNT; l++) {
                    ld ar = quad(VALUES[i][0], VALUES[i][1]), ai = quad(VALUES[j][0], VALUES[j][1]);
                    ld br = quad(VALUES[k][0], VALUES[k][1]), bi = quad(VALUES[l][0], VALUES[l][1]);
                    cl a, b;
                    __real__ a = ar; __imag__ a = ai; __real__ b = br; __imag__ b = bi;
                    cl pair[2];
                    acc[0] = fold(acc[0], f_mul(a, b));
                    acc[1] = fold(acc[1], f_div(a, b));
                    acc[2] = fold(acc[2], f_mulr(a, br));
                    acc[3] = fold(acc[3], f_rmul(ar, b));
                    acc[4] = fold(acc[4], f_divr(a, br));
                    acc[5] = fold(acc[5], f_rdiv(ar, b));
                    acc[6] = fold(acc[6], f_muleq(a, b));
                    acc[7] = fold(acc[7], f_diveq(a, b));
                    acc[8] = fold(acc[8], f_mulreq(a, bi));
                    acc[9] = fold(acc[9], f_chain(a, b, a));
                    f_store(pair, a, b);
                    acc[10] = fold(fold(acc[10], pair[0]), pair[1]);
                    acc[11] = mix(acc[11], f_parts(a, b));
                    acc[12] = fold(acc[12], f_const(a));
                    acc[13] = fold(acc[13], f_many(a, b, a, b, b));
                }
    const char *names[FUNCTIONS] = { "mul", "div", "mulr", "rmul", "divr", "rdiv", "muleq", "diveq", "mulreq", "chain", "store", "parts", "const", "many" };
    for (int k = 0; k < FUNCTIONS; k++) printf("%s %016llx\n", names[k], acc[k]);
    return 0;
}
"#;

const BUILDS: [&str; 6] = ["gcc0", "gcc2", "clang0", "clang2", "evo0", "evo2"];

fn objects(unit: &str) -> String {
    format!(
        "$GCC -O0 -c {unit}.c -o {unit}.gcc0.o\n$GCC -O2 -c {unit}.c -o {unit}.gcc2.o\n\
         $CLANG -O0 -c {unit}.c -o {unit}.clang0.o\n$CLANG -O2 -c {unit}.c -o {unit}.clang2.o\n\
         $AS {unit}-evo0.s -o {unit}.evo0.o\n$AS {unit}-evo2.s -o {unit}.evo2.o\n\
         $CLANG -c {unit}-evo0.s -o {unit}.evo0.llvm.o\n$CLANG -c {unit}-evo2.s -o {unit}.evo2.llvm.o\n"
    )
}

#[test]
fn a_complex_long_double_product_and_quotient_call_the_helpers_as_gcc_14_does() {
    let directory = lane::directory("complex-quad");
    for (unit, source) in [("callee", CALLEE), ("driver", DRIVER)] {
        std::fs::write(directory.join(format!("{unit}.c")), source).unwrap();
        for (suffix, level) in [("evo0", "-O0"), ("evo2", "-O2")] {
            lane::compile(&directory, &format!("{unit}-{suffix}"), &[level], source);
        }
    }
    // The calls of the helpers are in the assembly text of the callee.
    for suffix in ["evo0", "evo2"] {
        let assembly =
            std::fs::read_to_string(directory.join(format!("callee-{suffix}.s"))).unwrap();
        assert!(
            assembly.contains("__multc3") && assembly.contains("__divtc3"),
            "{suffix}"
        );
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
