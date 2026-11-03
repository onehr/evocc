//! `_Float16` as a parameter and as a result on RISC-V64 (M6a). GCC 14 and
//! Clang 19 pass a half NaN-boxed in a floating-point register (`fa0` to
//! `fa7`), and in an integer register or on the stack once those are used.
//! Six builds of a callee (GCC 14, Clang 19 and EvoCC at -O0 and -O2) meet six
//! builds of a driver in all 36 pairs. Every pair prints what the pair of
//! GCC 14 at -O0 prints, over all 65,536 half values, so that EvoCC is
//! tested as a caller, as a callee and as both.

mod riscv64_lane;
use riscv64_lane as lane;

const CALLEE: &str = r#"
#include <stdarg.h>
typedef _Float16 h;
extern h h_back(h, h, h, h, h, h, h, h, h, h);
h h_id(h x) { return x; }
h h_add(h a, h b) { return (h)((float)a + (float)b); }
float h_tof(h x) { return (float)x; }
h h_fromf(float x) { return (h)x; }
h h_fromd(double x) { return (h)x; }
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
    for (int i = 0; i < n; i++) s = s * 31 + ((unsigned)va_arg(ap, int) & 0xffff);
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
static unsigned long long mix(unsigned long long acc, unsigned v) { return (acc ^ v) * 1099511628211ULL; }
h h_back(h a, h b, h c, h d, h e, h f, h g, h q, h i, h j)
{
    return (h)((float)a - (float)b + 3 * (float)c - (float)d + (float)e + 2 * (float)f - (float)g + (float)q + (float)i - (float)j);
}
static h sub(h a, h b) { return (h)((float)a - 3 * (float)b); }
int main(void)
{
    enum { N = 14 };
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
    }
    const char *names[N] = { "id", "add", "tof", "fromf", "fromd", "mix", "many", "ints", "floats", "stack", "call", "back", "chain", "va" };
    for (int k = 0; k < N; k++) printf("%s %016llx\n", names[k], acc[k]);
    return 0;
}
"#;

const BUILDS: [&str; 6] = ["gcc0", "gcc2", "clang0", "clang2", "evo0", "evo2"];

/// The commands that make `unit.COMPILER.o` from `unit.c` (or from the
/// assembly that EvoCC wrote for it).
fn objects(unit: &str) -> String {
    format!(
        "$GCC -O0 -c {unit}.c -o {unit}.gcc0.o\n$GCC -O2 -c {unit}.c -o {unit}.gcc2.o\n\
         $CLANG -O0 -c {unit}.c -o {unit}.clang0.o\n$CLANG -O2 -c {unit}.c -o {unit}.clang2.o\n\
         $AS {unit}-evo0.s -o {unit}.evo0.o\n$AS {unit}-evo2.s -o {unit}.evo2.o\n\
         $CLANG -c {unit}-evo0.s -o {unit}.evo0.llvm.o\n$CLANG -c {unit}-evo2.s -o {unit}.evo2.llvm.o\n"
    )
}

#[test]
fn a_half_crosses_a_call_as_gcc_14_and_clang_19_pass_it() {
    let directory = lane::directory("half");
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
