//! A file-scope register variable keeps its register out of allocation (M6b).
//! GCC 14 reserves the register in every function of the unit. EvoCC handed a
//! callee-saved register to a temporary, so a read of the variable gave the
//! temporary, and a write was lost when the epilogue restored the register.
//! `f` reads the variable while twelve values live across calls, `g` writes it
//! under the same pressure, and `main` prints both results and the variable.
//! Apple clang refuses a global register variable, so the Darwin lane checks
//! the text that the C rule gives.

mod four_targets;
use four_targets::{expect_agreement, run_with, Target};

const PROGRAM: &str = r#"
#include <stdio.h>
register long r __asm__(REG);
long (*volatile idp)(long);
static long id(long x) { return x; }
long f(long a)
{
    long t0 = idp(a), t1 = idp(a + 1), t2 = idp(a + 2), t3 = idp(a + 3), t4 = idp(a + 4), t5 = idp(a + 5),
         t6 = idp(a + 6), t7 = idp(a + 7), t8 = idp(a + 8), t9 = idp(a + 9), t10 = idp(a + 10), t11 = idp(a + 11);
    return t0 + t1 + t2 + t3 + t4 + t5 + t6 + t7 + t8 + t9 + t10 + t11 + r;
}
long g(long v)
{
    long t0 = idp(v), t1 = idp(v + 1), t2 = idp(v + 2), t3 = idp(v + 3), t4 = idp(v + 4), t5 = idp(v + 5),
         t6 = idp(v + 6), t7 = idp(v + 7), t8 = idp(v + 8), t9 = idp(v + 9), t10 = idp(v + 10), t11 = idp(v + 11);
    r = v;
    return t0 + t1 + t2 + t3 + t4 + t5 + t6 + t7 + t8 + t9 + t10 + t11;
}
void setr(long v) { r = v; }
int main(void)
{
    idp = id;
    setr(1000);
    long a = f(1);
    long b = g(7);
    long c = r;
    printf("f=%ld g=%ld r=%ld\n", a, b, c);
    return 0;
}
"#;

fn register(target: Target) -> &'static str {
    match target {
        Target::Aarch64Linux | Target::Aarch64Darwin => "x28",
        Target::X86_64 => "r15",
        Target::Riscv64 => "s11",
    }
}

fn source(target: Target) -> String {
    format!("#define REG \"{}\"\n{PROGRAM}", register(target))
}

#[test]
fn a_file_scope_register_variable_keeps_its_register_out_of_allocation() {
    let outcomes = run_with(
        "global-register",
        &Target::ALL,
        &["-O0", "-O2"],
        &source,
        &|target| (target == Target::Aarch64Darwin).then(|| "f=1078 g=150 r=7\n".to_owned()),
    );
    expect_agreement(&outcomes);
}

fn refusal(target: &str, source: &str) -> String {
    let directory = std::env::temp_dir().join(format!("evocc-m6b-refusal-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("refusal.c");
    std::fs::write(&input, source).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_evocc"))
        .arg(format!("--target={target}"))
        .args(["-S", "-o", "/dev/null"])
        .arg(&input)
        .env_remove("EVOCC_SYSROOT")
        .env_remove("EVOCC_BENCH_SYSROOT")
        .output()
        .unwrap();
    std::fs::remove_dir_all(directory).unwrap();
    assert!(!output.status.success(), "{source}");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A register that carries an argument cannot be reserved, and an `asm`
/// operand cannot bind a register that a variable reserves.
#[test]
fn a_reservation_that_would_break_the_convention_or_a_binding_is_refused() {
    for (target, name) in [
        ("aarch64-unknown-linux-gnu", "x0"),
        ("x86_64-unknown-linux-gnu", "rdi"),
        ("riscv64-unknown-linux-gnu", "a0"),
    ] {
        let error = refusal(
            target,
            &format!("register long r __asm__(\"{name}\");\nlong f(long a) {{ return a + r; }}\n"),
        );
        assert!(
            error.contains("error[E4009]") && error.contains("argument or a result"),
            "{target}: {error}"
        );
    }
    for (target, name) in [
        ("aarch64-unknown-linux-gnu", "x28"),
        ("x86_64-unknown-linux-gnu", "r15"),
        ("riscv64-unknown-linux-gnu", "s11"),
    ] {
        let error = refusal(
            target,
            &format!(
                "register long r __asm__(\"{name}\");\n\
                 long f(long a) {{ register long l __asm__(\"{name}\") = a; __asm__ volatile(\"\" : \"+r\"(l)); return l + r; }}\n"
            ),
        );
        assert!(
            error.contains("error[E3021]") && error.contains("reserved"),
            "{target}: {error}"
        );
    }
}
