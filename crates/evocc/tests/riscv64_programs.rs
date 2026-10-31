//! C programs through the driver on RISC-V64 (`docs/design/riscv64-linux.md`,
//! Section 6, M2 and M3): data and addresses, memory copies and unaligned
//! accesses, volatile accesses, dynamic frames, block addresses, atomics, the
//! stack protector, scalar and binary128 floating point, the strict
//! environment and variadic functions. GCC 14 compiles each program too, and
//! both builds must end with the exit status the program states, so that the
//! number is GCC's and not EvoCC's. Each EvoCC unit is assembled by GNU as and
//! by the LLVM assembler.

#[path = "../../evocc-mir/tests/support/riscv64_lane.rs"]
mod lane;

use std::process::Command;

/// The RISC-V64 assembly the driver writes for `source`.
fn assembly(source: &std::path::Path, options: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_evocc"))
        .env_remove("EVOCC_SYSROOT")
        .args([
            "--error-format=short",
            "--emit=asm",
            "-nostdinc",
            "--target=riscv64-unknown-linux-gnu",
        ])
        .args(options)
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

/// One program: its units (the first is EvoCC's), the options for EvoCC, the
/// link flags and what the run ends with.
struct Program {
    name: &'static str,
    units: &'static [&'static str],
    options: &'static [&'static str],
    link: &'static [&'static str],
    expect: &'static str,
}

const PROGRAMS: [Program; 11] = [
    Program {
        name: "globals",
        units: &["globals.c", "globals_extern.c"],
        options: &[],
        link: &[],
        expect: "{\"exit\": 161}",
    },
    Program {
        name: "memory",
        units: &["memory.c"],
        options: &[],
        link: &[],
        expect: "{\"exit\": 30}",
    },
    Program {
        name: "frames",
        units: &["frames.c", "frames_extern.c"],
        options: &[],
        link: &[],
        expect: "{\"exit\": 61}",
    },
    Program {
        name: "control",
        units: &["control.c"],
        options: &[],
        link: &[],
        expect: "{\"exit\": 60}",
    },
    Program {
        name: "control-protected",
        units: &["control.c"],
        options: &["-fstack-protector-strong"],
        link: &[],
        expect: "{\"exit\": 60}",
    },
    Program {
        name: "atomics",
        units: &["atomics.c"],
        options: &[],
        link: &[],
        expect: "{\"exit\": 17}",
    },
    Program {
        name: "floats",
        units: &["floats.c", "floats_extern.c"],
        options: &[],
        link: &["-lm"],
        expect: "{\"exit\": 225}",
    },
    Program {
        name: "fenv",
        units: &["fenv.c"],
        options: &[],
        link: &["-lm"],
        expect: "{\"exit\": 209}",
    },
    Program {
        name: "varargs",
        units: &["varargs.c"],
        options: &[],
        link: &[],
        expect: "{\"exit\": 234}",
    },
    Program {
        name: "quad",
        units: &["quad.c"],
        options: &["-O0"],
        link: &["-lm"],
        expect: "{\"exit\": 54}",
    },
    // glibc ends the program with SIGABRT when the canary is gone.
    Program {
        name: "smash",
        units: &["smash.c"],
        options: &["-fstack-protector-strong"],
        link: &[],
        expect: "{\"signal\": \"SIGABRT\"}",
    },
];

#[test]
fn programs_end_as_gcc_14_ends_them() {
    if let Some(reason) = lane::unavailable() {
        println!("skipped={reason}");
        return;
    }
    let lane = lane::Lane::new("programs");
    let root = lane::root();
    let mut cases = Vec::new();
    for program in &PROGRAMS {
        let path = |file: &str| lane.repository(&format!("tests/riscv64/programs/{file}"));
        // GCC compiles every unit of the reference build, with the options of
        // EvoCC that GCC spells the same way.
        let flags: Vec<String> = program
            .options
            .iter()
            .map(|flag| lane::json(flag))
            .collect();
        let sources: Vec<String> = program
            .units
            .iter()
            .map(|file| {
                format!(
                    "{{\"path\": {}, \"flags\": [{}]}}",
                    lane::json(&path(file)),
                    flags.join(", ")
                )
            })
            .collect();
        cases.push(lane::case_linked(
            &format!("{}-gcc", program.name),
            (&sources, &[]),
            program.link,
            program.expect,
        ));
        let first = root.join(format!("tests/riscv64/programs/{}", program.units[0]));
        let unit = lane.write(
            &format!("{}.s", program.name),
            &assembly(&first, program.options),
        );
        for assembler in ["gnu", "llvm"] {
            let mut units = vec![lane::unit(&unit, assembler, true)];
            units.extend(
                program.units[1..]
                    .iter()
                    .map(|file| lane::json(&path(file))),
            );
            cases.push(lane::case_linked(
                &format!("{}-evocc-{assembler}", program.name),
                (&units, &[]),
                program.link,
                program.expect,
            ));
        }
    }
    if let Err(output) = lane.run(&cases) {
        panic!("{}", lane::excerpt(&output, 20_000));
    }
}
