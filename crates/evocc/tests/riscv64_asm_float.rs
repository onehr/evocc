//! The `f` constraint of an `asm` operand on RISC-V64 (M6b): a `float` or a
//! `double` in a floating-point register, with the output and read-write
//! forms, a register variable on `fa1` that an operand uses, and a clobber of a
//! floating-point register. AArch64 admits `"+w"` with `d1` and x86-64 admits
//! `"+x"` with `xmm1`. GCC 14 is the oracle: every build prints the same bytes.
//! `w`, which is no RISC-V letter, stays refused.

mod riscv64_lane;
use riscv64_lane as lane;

const FLOATS: &str = r#"
#include <stdio.h>
double sq(double x) { __asm__("fsqrt.d %0, %1" : "=f"(x) : "f"(x)); return x; }
double inc(double x) { double one = 1.0; __asm__("fadd.d %0, %0, %1" : "+f"(x) : "f"(one)); return x; }
float addf(float a, float b) { float r; __asm__("fadd.s %0, %1, %2" : "=f"(r) : "f"(a), "f"(b)); return r; }
double reg(double x)
{
    register double d __asm__("fa1") = x;
    __asm__ volatile("fneg.d %0, %0" : "+f"(d));
    return d;
}
double clob(double x) { __asm__ volatile("fmv.d ft0, %0" : : "f"(x) : "ft0"); return x + 1.0; }
double mixed(long a, double b, float c)
{
    double r;
    __asm__("fcvt.d.l %0, %1\n\tfadd.d %0, %0, %2" : "=&f"(r) : "r"(a), "f"(b));
    return r + c;
}
double across(double x, double y)
{
    double a = x * 2.0, b = y * 3.0;
    __asm__("fmul.d %0, %0, %1" : "+f"(a) : "f"(b));
    return a + b + x + y;
}
int main(void)
{
    printf("%.17g %.17g %.17g %.17g %.17g %.17g %.17g\n", sq(2.0), inc(41.5), (double)addf(1.5f, 2.25f), reg(3.5),
           clob(4.0), mixed(7, 0.5, 0.25f), across(1.5, 2.5));
    return 0;
}
"#;

#[test]
fn a_floating_point_operand_runs_as_gcc_14_runs_it() {
    let directory = lane::directory("asm-float");
    std::fs::write(directory.join("floats.c"), FLOATS).unwrap();
    for level in ["-O0", "-O2"] {
        lane::compile(&directory, &format!("floats{level}"), &[level], FLOATS);
    }
    let mut script = String::from(lane::TOOLS);
    script.push_str(
        "$GCC -O0 -static floats.c -o floats.gcc0\n$GCC -O2 -static floats.c -o floats.gcc2\n\
         for b in gcc0 gcc2; do qemu-riscv64 ./floats.$b > floats.$b.out; done\n\
         for l in -O0 -O2; do\n\
           $AS floats$l.s -o floats$l.o\n$GCC -static floats$l.o -o floats$l\n\
           $CLANG -c floats$l.s -o floats$l.llvm.o\n\
           qemu-riscv64 ./floats$l > floats$l.out\n\
         done\n",
    );
    lane::expect_success("RISC-V64", &lane::qemu(&directory, &script), &directory);
    let oracle = lane::printed(&directory, "floats.gcc0.out");
    assert!(oracle.contains(' '), "GCC printed {oracle:?}");
    assert_eq!(lane::printed(&directory, "floats.gcc2.out"), oracle);
    for level in ["-O0", "-O2"] {
        assert_eq!(
            lane::printed(&directory, &format!("floats{level}.out")),
            oracle,
            "{level}; retained {}",
            directory.display()
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

/// `w` belongs to AArch64, and a `long double` and a half have no
/// floating-point register of RISC-V64 under `f`.
#[test]
fn an_operand_that_f_cannot_hold_is_refused() {
    for source in [
        "double g(double x) { __asm__(\"\" : \"+w\"(x)); return x; }\n",
        "long double g(long double x) { __asm__(\"\" : \"+f\"(x)); return x; }\n",
        "_Float16 g(_Float16 x) { __asm__(\"\" : \"+f\"(x)); return x; }\n",
    ] {
        let output = lane::evocc(&[lane::TARGET, "--emit=asm", "/dev/stdin"], source);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{source}: {stderr}");
        assert!(stderr.contains("error[E3021]"), "{source}: {stderr}");
    }
}
