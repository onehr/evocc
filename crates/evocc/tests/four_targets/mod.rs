//! Programs that run on the four targets (M6b). One C source is built by EvoCC
//! at each level and by the oracle: GCC 14 for the three Linux targets,
//! Apple clang for `aarch64-apple-darwin`. The Linux programs run in the
//! sealed images (`evo-nexlab:sealed` natively for AArch64, `qemu-riscv64` and
//! `qemu-x86_64 -cpu qemu64` in the probe image, with GCC 14 of the amd64
//! image linking the x86-64 programs). The Darwin programs run on the host.

// Each test crate that includes this module uses some of the functions.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const CONTAINER: &str = "/usr/local/bin/container";
const AARCH64_IMAGE: &str = "evo-nexlab:sealed";
const AMD64_IMAGE: &str = "evo-nexlab-amd64:sealed";
const PROBE_IMAGE: &str = "evo-riscv64-probe:20261028";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Aarch64Linux,
    Aarch64Darwin,
    Riscv64,
    X86_64,
}

impl Target {
    pub const LINUX: [Target; 3] = [Target::Aarch64Linux, Target::Riscv64, Target::X86_64];
    pub const ALL: [Target; 4] = [
        Target::Aarch64Linux,
        Target::Aarch64Darwin,
        Target::Riscv64,
        Target::X86_64,
    ];

    pub fn triple(self) -> &'static str {
        match self {
            Target::Aarch64Linux => "aarch64-unknown-linux-gnu",
            Target::Aarch64Darwin => "aarch64-apple-darwin",
            Target::Riscv64 => "riscv64-unknown-linux-gnu",
            Target::X86_64 => "x86_64-unknown-linux-gnu",
        }
    }
}

/// What one target printed for the oracle and for EvoCC at one level.
#[derive(Debug)]
pub struct Outcome {
    pub target: Target,
    pub level: &'static str,
    pub oracle: String,
    pub evocc: String,
}

impl Outcome {
    pub fn agrees(&self) -> bool {
        self.oracle == self.evocc && self.oracle.contains("rc=0")
    }
}

fn container(platform: &str, image: &str, directory: &Path, script: &str) -> Output {
    Command::new(CONTAINER)
        .args([
            "run",
            "--rm",
            "--platform",
            platform,
            "--network",
            "none",
            "--cpus",
            "2",
            "--memory",
            "2G",
            "-v",
        ])
        .arg(format!("{}:/work", directory.display()))
        .args(["-w", "/work", image, "sh", "-c", script])
        .output()
        .unwrap()
}

/// A new directory for one test.
pub fn directory(label: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("evocc-m6b-{label}-{}", std::process::id()));
    assert!(!directory.exists());
    std::fs::create_dir(&directory).unwrap();
    directory
}

/// EvoCC's assembly for `source`, or the text of its refusal.
pub fn evocc_assembly(
    directory: &Path,
    target: Target,
    level: &str,
    source: &str,
    name: &str,
) -> Result<(), String> {
    let input = directory.join(format!("{name}.c"));
    std::fs::write(&input, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_evocc"))
        .arg(format!("--target={}", target.triple()))
        .args(["-S", level])
        .arg(&input)
        .arg("-o")
        .arg(directory.join(format!("{name}.s")))
        .env_remove("EVOCC_SYSROOT")
        .env_remove("EVOCC_BENCH_SYSROOT")
        .output()
        .unwrap();
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

fn read(directory: &Path, file: &str) -> String {
    std::fs::read_to_string(directory.join(file)).unwrap_or_else(|_| format!("<no {file}>"))
}

/// Run `source_for(target)` on each of `targets` at each of `levels`.
pub fn run(
    label: &str,
    targets: &[Target],
    levels: &[&'static str],
    source_for: &dyn Fn(Target) -> String,
) -> Vec<Outcome> {
    run_with(label, targets, levels, source_for, &|_| None)
}

/// As [`run`], with the printed text that the oracle would give for a target
/// whose oracle compiler refuses the program (`fixed` returns it, ending in a
/// newline).
pub fn run_with(
    label: &str,
    targets: &[Target],
    levels: &[&'static str],
    source_for: &dyn Fn(Target) -> String,
    fixed: &dyn Fn(Target) -> Option<String>,
) -> Vec<Outcome> {
    let directory = directory(label);
    let mut outcomes = Vec::new();
    for &target in targets {
        let work = directory.join(target.triple());
        std::fs::create_dir(&work).unwrap();
        let source = source_for(target);
        std::fs::write(work.join("src.c"), &source).unwrap();
        let mut built = Vec::new();
        for (index, &level) in levels.iter().enumerate() {
            let name = format!("evo{index}");
            let status = evocc_assembly(&work, target, level, &source, &name);
            if let Err(error) = &status {
                std::fs::write(
                    work.join(format!("{name}.out")),
                    format!("refused: {error}"),
                )
                .unwrap();
            }
            built.push((index, status.is_ok()));
        }
        execute(&work, target, &built);
        for (index, &level) in levels.iter().enumerate() {
            outcomes.push(Outcome {
                target,
                level,
                oracle: fixed(target)
                    .map_or_else(|| read(&work, "oracle.out"), |text| format!("{text}rc=0\n")),
                evocc: read(&work, &format!("evo{index}.out")),
            });
        }
    }
    if outcomes.iter().all(Outcome::agrees) {
        std::fs::remove_dir_all(directory).unwrap();
    } else {
        eprintln!("retained {}", directory.display());
    }
    outcomes
}

/// Build and run the oracle and the EvoCC programs of one target. Each
/// program leaves `NAME.out`: what it printed and `rc=STATUS`.
fn execute(work: &Path, target: Target, built: &[(usize, bool)]) {
    let ok: Vec<usize> = built.iter().filter(|b| b.1).map(|b| b.0).collect();
    let run_each = |runner: &str, link: &str, oracle: &str| -> String {
        let mut script = String::from("set +e\n");
        script.push_str(&format!(
            "{oracle} src.c -o oracle.bin 2> oracle.err\n{runner} ./oracle.bin > oracle.out 2>&1\necho rc=$? >> oracle.out\n"
        ));
        for index in &ok {
            script.push_str(&format!(
                "{link} evo{index}.s -o evo{index}.bin 2> evo{index}.err\n{runner} ./evo{index}.bin > evo{index}.out 2>&1\necho rc=$? >> evo{index}.out\n"
            ));
        }
        script.push_str("true\n");
        script
    };
    match target {
        Target::Aarch64Linux => {
            let script = run_each("", "gcc", "gcc -O0 -w");
            container("linux/arm64", AARCH64_IMAGE, work, &script);
        }
        Target::Riscv64 => {
            let isa = "-march=rv64gc -mabi=lp64d";
            let script = run_each(
                "qemu-riscv64",
                &format!("riscv64-linux-gnu-gcc-14 {isa} -static"),
                &format!("riscv64-linux-gnu-gcc-14 {isa} -static -O0 -w"),
            );
            container("linux/arm64", PROBE_IMAGE, work, &script);
        }
        Target::X86_64 => {
            let mut build =
                String::from("set +e\ngcc -O0 -w -static src.c -o oracle.bin 2> oracle.err\n");
            for index in &ok {
                build.push_str(&format!(
                    "gcc -static evo{index}.s -o evo{index}.bin 2> evo{index}.err\n"
                ));
            }
            build.push_str("true\n");
            container("linux/amd64", AMD64_IMAGE, work, &build);
            let mut script = String::from("set +e\nqemu-x86_64 -cpu qemu64 ./oracle.bin > oracle.out 2>&1\necho rc=$? >> oracle.out\n");
            for index in &ok {
                script.push_str(&format!(
                    "qemu-x86_64 -cpu qemu64 ./evo{index}.bin > evo{index}.out 2>&1\necho rc=$? >> evo{index}.out\n"
                ));
            }
            script.push_str("true\n");
            container("linux/arm64", PROBE_IMAGE, work, &script);
        }
        Target::Aarch64Darwin => {
            let shell = |script: &str| {
                Command::new("sh")
                    .arg("-c")
                    .arg(script)
                    .current_dir(work)
                    .output()
                    .unwrap()
            };
            shell(&run_each(
                "",
                "clang -arch arm64",
                "clang -arch arm64 -O0 -w",
            ));
        }
    }
}

/// Assert that every outcome agrees, with a message that names each one that does not.
pub fn expect_agreement(outcomes: &[Outcome]) {
    let bad: Vec<String> = outcomes
        .iter()
        .filter(|outcome| !outcome.agrees())
        .map(|outcome| {
            format!(
                "{:?} {}:\n  oracle: {:?}\n  evocc:  {:?}",
                outcome.target, outcome.level, outcome.oracle, outcome.evocc
            )
        })
        .collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
