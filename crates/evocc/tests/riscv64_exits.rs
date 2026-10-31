//! The M1 exits that run C through the driver (`docs/design/riscv64-linux.md`,
//! Section 6): the integer ABI cross-calls with GCC 14 in both directions, and
//! a checked UB trap that QEMU reports as SIGTRAP, status 133, against a
//! `main` that returns 133. Each EvoCC unit is assembled by GNU as and by the
//! LLVM assembler.

#[path = "../../evocc-mir/tests/support/riscv64_lane.rs"]
mod lane;

use std::process::Command;

/// The RISC-V64 assembly the driver writes for `source`.
fn assembly(source: &std::path::Path) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_evocc"))
        .env_remove("EVOCC_SYSROOT")
        .args([
            "--error-format=short",
            "--emit=asm",
            "-nostdinc",
            "--target=riscv64-unknown-linux-gnu",
        ])
        .arg(source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}: {}",
        source.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// The callee of each shape is EvoCC's and the driver GCC's. Each callee also
/// calls back into functions of the driver, so both directions cross. The
/// programs are linked static, as a PIE, and with the callee in a shared
/// object that the PIE driver loads.
#[test]
fn integer_abi_cross_calls_agree_with_gcc_14_in_both_directions() {
    if let Some(reason) = lane::unavailable() {
        println!("skipped={reason}");
        return;
    }
    let lane = lane::Lane::new("abi-cross-calls");
    let root = lane::root();
    let mut cases = Vec::new();
    for shape in [
        "args",
        "narrow",
        "wide",
        "saved",
        "records",
        "floats",
        "mixed",
        "varargs",
        "quad",
        "bitfields",
        "lifecycle",
        "tls",
        "cplx",
        "asm",
        "half",
    ] {
        let callee = root.join(format!("tests/riscv64/abi/{shape}_callee.c"));
        let unit = lane.write(&format!("{shape}_callee.s"), &assembly(&callee));
        // The header of a shape and the files it includes.
        let mut headers = vec![lane.repository(&format!("tests/riscv64/abi/{shape}.h"))];
        if matches!(shape, "records" | "mixed" | "varargs") {
            for include in ["checks", "decl", "calls"] {
                headers.push(lane.repository(&format!("tests/riscv64/abi/{shape}_{include}.inc")));
            }
        }
        let driver = lane::json(&lane.repository(&format!("tests/riscv64/abi/{shape}_driver.c")));
        let expect = format!(
            "{{\"stdout_file\": {}}}",
            lane::json(&lane.repository(&format!("tests/riscv64/abi/{shape}.expected")))
        );
        for (mode, suffix) in [("static", ""), ("pie", "-pie"), ("shared", "-shared")] {
            for assembler in ["gnu", "llvm"] {
                let callee = if mode == "shared" {
                    lane::shared_unit(&unit, assembler)
                } else {
                    lane::unit(&unit, assembler, true)
                };
                cases.push(lane::case_in_mode(
                    &format!("{shape}-evocc-{assembler}{suffix}"),
                    mode,
                    (&[callee, driver.clone()], &headers),
                    (&["-pthread"], &expect, 30),
                ));
            }
        }
    }
    if let Err(output) = lane.run(&cases) {
        panic!("{}", lane::excerpt(&output, 20_000));
    }
}

/// EvoCC's side of an indirect call: it calls GCC functions through
/// pointers, extends narrow arguments by the pointer's signature and keeps
/// values across the calls.
const INDIRECT_CALLEE: &str = "typedef long (*unary)(long);\n\
    typedef int (*narrow)(signed char, unsigned short);\n\
    long apply(unary f, long x) { long kept = x * 3; return f(x) + kept; }\n\
    long apply_twice(unary f, unary g, long x) { return f(g(x)) - g(f(x)); }\n\
    int apply_narrow(narrow h, int v) { return h((signed char)v, (unsigned short)v) + v; }\n";

/// GCC's side: the functions it passes and the checks.
const INDIRECT_DRIVER: &str = "#include <stdio.h>\n\
    long apply(long (*)(long), long);\n\
    long apply_twice(long (*)(long), long (*)(long), long);\n\
    int apply_narrow(int (*)(signed char, unsigned short), int);\n\
    static long twice(long x) { return 2 * x; }\n\
    static long plus7(long x) { return x + 7; }\n\
    static int mix(signed char a, unsigned short b) { return a * 100000 + b; }\n\
    int main(void) {\n\
        printf(\"%ld %ld %d %d\\n\", apply(twice, 21), apply_twice(twice, plus7, 5),\n\
               apply_narrow(mix, -1), apply_narrow(mix, 0x1ff80));\n\
        return 0;\n\
    }\n";

/// 21 * 2 + 63; (5 + 7) * 2 - (5 * 2 + 7); -1 * 100000 + 0xffff - 1;
/// (signed char)0x80 * 100000 + 0xff80 + 0x1ff80.
const INDIRECT_OUTPUT: &str = "105 7 -34466 -12603648\n";

#[test]
fn indirect_calls_reach_gcc_functions_with_extended_arguments() {
    if let Some(reason) = lane::unavailable() {
        println!("skipped={reason}");
        return;
    }
    let lane = lane::Lane::new("indirect-calls");
    let path = lane.dir.join("indirect_callee.c");
    std::fs::write(&path, INDIRECT_CALLEE).unwrap();
    let text = assembly(&path);
    assert!(text.contains("    jalr ra, 0("), "{text}");
    let unit = lane.write("indirect_callee.s", &text);
    let driver = lane.write("indirect_driver.c", INDIRECT_DRIVER);
    let cases: Vec<String> = ["gnu", "llvm"]
        .iter()
        .map(|assembler| {
            lane::case(
                &format!("indirect-{assembler}"),
                &[lane::unit(&unit, assembler, true), lane::json(&driver)],
                &[],
                &format!("{{\"stdout\": {}}}", lane::json(INDIRECT_OUTPUT)),
                10,
            )
        })
        .collect();
    if let Err(output) = lane.run(&cases) {
        panic!("{}", lane::excerpt(&output, 20_000));
    }
}

/// `argc + INT_MAX` overflows when the program runs with no arguments.
const TRAP: &str = "static int add(int a, int b) { return a + b; }\n\
                    int main(int argc, char **argv) { (void)argv; return add(argc, 2147483647); }\n";
const MAIN_133: &str = "int main(void) { return 133; }\n";

#[test]
fn a_checked_trap_is_sigtrap_and_main_returning_133_is_exit_133() {
    if let Some(reason) = lane::unavailable() {
        println!("skipped={reason}");
        return;
    }
    let lane = lane::Lane::new("trap-status");
    let mut cases = Vec::new();
    for (name, source, expect) in [
        ("trap", TRAP, "{\"signal\": \"SIGTRAP\"}"),
        ("main133", MAIN_133, "{\"exit\": 133}"),
    ] {
        let path = lane.dir.join(format!("{name}.c"));
        std::fs::write(&path, source).unwrap();
        let text = assembly(&path);
        if name == "trap" {
            // The reason stays in t0 before `ebreak` (design Section 3.12).
            assert!(text.contains("    ebreak\n"), "{text}");
        }
        let unit = lane.write(&format!("{name}.s"), &text);
        for assembler in ["gnu", "llvm"] {
            cases.push(lane::case(
                &format!("{name}-{assembler}"),
                &[lane::unit(&unit, assembler, true)],
                &[],
                expect,
                10,
            ));
        }
    }
    if let Err(output) = lane.run(&cases) {
        panic!("{}", lane::excerpt(&output, 20_000));
    }
}

/// A call that returns twice. `kept` and `env` live across `setjmp`, so the
/// second return must see the values of the first (design Section 4.8, `Bl`).
/// `setjmp` and `longjmp` come from the C library.
const RETURNS_TWICE: &str = "int setjmp(long *) __attribute__((returns_twice));\n\
    void longjmp(long *, int) __attribute__((noreturn));\n\
    static int jump(long *env, int value) { longjmp(env, value); }\n\
    int main(int argc, char **argv) {\n\
        (void)argv;\n\
        long env[64];\n\
        int kept = argc + 41;\n\
        int again = setjmp(env);\n\
        if (again == 0) jump(env, 7);\n\
        return kept + again;\n\
    }\n";

#[test]
fn a_call_that_returns_twice_keeps_its_live_values() {
    if let Some(reason) = lane::unavailable() {
        println!("skipped={reason}");
        return;
    }
    let lane = lane::Lane::new("returns-twice");
    let path = lane.dir.join("twice.c");
    std::fs::write(&path, RETURNS_TWICE).unwrap();
    let text = assembly(&path);
    assert!(text.contains("    call setjmp\n"), "{text}");
    let unit = lane.write("twice.s", &text);
    // argc is 1 and `again` is 7 after the jump: 42 + 7.
    let cases: Vec<String> = ["gnu", "llvm"]
        .iter()
        .map(|assembler| {
            lane::case(
                &format!("twice-{assembler}"),
                &[lane::unit(&unit, assembler, true)],
                &[],
                "{\"exit\": 49}",
                10,
            )
        })
        .collect();
    if let Err(output) = lane.run(&cases) {
        panic!("{}", lane::excerpt(&output, 20_000));
    }
}
