//! `asm goto` on the Linux targets (M6c). AArch64 Linux admitted it before;
//! x86-64 and RISC-V64 refused it with E4009. The fixture holds 36 forms:
//! label operands by name and by number, several labels, input and output
//! operands, clobbers, a label that is the fallthrough block, labels in loops,
//! the form inlined, a frame that grows, a label whose address is taken, a
//! floating output, and a template that never branches. Each form runs with
//! the arguments that take the fallthrough and every label. GCC 14 is the
//! oracle: every build prints the same lines at -O0 and -O2.

mod four_targets;
use four_targets::{directory, evocc_assembly, expect_agreement, run, Target};

const PROGRAM: &str = include_str!("fixtures/asm_goto_forms.c");

/// The macros of the fixture followed by one form, without `main`.
fn unit(form: &str) -> String {
    let marker = format!("/* FORM {form}:");
    let start = PROGRAM
        .find(&marker)
        .unwrap_or_else(|| panic!("no form {form}"));
    let end = PROGRAM[start + 1..]
        .find("/* FORM ")
        .or_else(|| PROGRAM[start + 1..].find("/* MAIN */"))
        .map_or(PROGRAM.len(), |at| start + 1 + at);
    let preamble = &PROGRAM[..PROGRAM.find("/* FORM ").unwrap()];
    format!("{preamble}{}", &PROGRAM[start..end])
}

fn forms() -> Vec<&'static str> {
    PROGRAM
        .lines()
        .filter_map(|line| line.strip_prefix("/* FORM "))
        .filter_map(|rest| rest.split(':').next())
        .collect()
}

fn admitted(form: &str) {
    let work = directory(&format!("asm-goto-{form}"));
    let source = unit(form);
    let mut refused = Vec::new();
    for target in [Target::Aarch64Linux, Target::Riscv64, Target::X86_64] {
        for level in ["-O0", "-O2"] {
            let name = format!("{}{level}", target.triple());
            if let Err(error) = evocc_assembly(&work, target, level, &source, &name) {
                refused.push(format!(
                    "{:?} {level}: {}",
                    target,
                    error.lines().next().unwrap_or("")
                ));
            }
        }
    }
    assert!(refused.is_empty(), "{form}: {}", refused.join("\n"));
    std::fs::remove_dir_all(work).unwrap();
}

macro_rules! admitted_forms {
    ($($name:ident),* $(,)?) => {
        $(#[test] fn $name() { admitted(stringify!($name)); })*
        #[test]
        fn the_fixture_holds_these_forms_and_no_other() {
            let named: Vec<&str> = vec![$(stringify!($name)),*];
            assert_eq!(forms(), named);
        }
    };
}

mod every_form_compiles_on_the_three_linux_targets {
    use super::*;
    admitted_forms!(
        by_name,
        by_number,
        named_input,
        no_operand,
        two_labels_names,
        two_labels_numbers,
        four_labels,
        out_write_first,
        out_fall_only,
        out_readwrite,
        out_tied,
        out_two,
        out_named,
        mem_operands,
        immediate,
        clobber_memory,
        clobber_cc,
        clobber_register,
        label_is_fallthrough,
        loop_back,
        loop_exit,
        loop_carried,
        many_live,
        qualifiers,
        inlined,
        in_switch,
        clobber_saved,
        fixed_register,
        dynamic_frame,
        address_taken,
        float_output,
        many_outputs,
        nested_exit,
        pointer_output,
        long_values,
        static_key,
    );
}

fn runs(label: &str, target: Target) {
    let outcomes = run(label, &[target], &["-O0", "-O2"], &|_| PROGRAM.to_owned());
    for outcome in &outcomes {
        assert_eq!(
            outcome.oracle.lines().count(),
            37,
            "{:?}: {}",
            outcome.target,
            outcome.oracle
        );
    }
    expect_agreement(&outcomes);
}

#[test]
fn aarch64_linux_runs_the_asm_goto_forms_as_gcc_14_runs_them() {
    runs("asm-goto-a64", Target::Aarch64Linux);
}

#[test]
fn riscv64_runs_the_asm_goto_forms_as_gcc_14_runs_them() {
    runs("asm-goto-rv64", Target::Riscv64);
}

#[test]
fn x86_64_runs_the_asm_goto_forms_as_gcc_14_runs_them() {
    runs("asm-goto-x86", Target::X86_64);
}
