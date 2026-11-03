//! GNU vector forms on the Linux targets (M6b). One C program runs about
//! forty vector types of 1 to 64 bytes through arithmetic, comparison,
//! bitwise and shift operations, element access, initializers, casts,
//! `__builtin_convertvector`, `__builtin_shuffle` and `__builtin_shufflevector`,
//! and through the call boundary (parameters, results, record members and
//! variadic arguments). Each result is hashed and printed. GCC 14 is the
//! oracle: every build prints the same lines at -O0 and -O2. AArch64 Linux
//! admitted these forms before, and its test guards that.

mod four_targets;
use four_targets::{expect_agreement, run, Target};

const PROGRAM: &str = include_str!("fixtures/vector_forms.c");

fn forms(label: &str, target: Target) {
    let outcomes = run(label, &[target], &["-O0", "-O2"], &|_| PROGRAM.to_owned());
    for outcome in &outcomes {
        assert_eq!(
            outcome.oracle.lines().count(),
            95,
            "{:?}: {}",
            outcome.target,
            outcome.oracle
        );
    }
    expect_agreement(&outcomes);
}

#[test]
fn aarch64_linux_runs_the_vector_forms_as_gcc_14_runs_them() {
    forms("vector-forms-a64", Target::Aarch64Linux);
}

#[test]
fn riscv64_runs_the_vector_forms_as_gcc_14_runs_them() {
    forms("vector-forms-rv64", Target::Riscv64);
}

#[test]
fn x86_64_runs_the_vector_forms_as_gcc_14_runs_them() {
    forms("vector-forms-x86", Target::X86_64);
}
