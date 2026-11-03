//! The programs of the RISC-V64 forms that M6a closes: C built by EvoCC, by
//! GCC 14 and by Clang 19, linked in the probe image and run under
//! `qemu-riscv64`. GCC 14 is the oracle: every build of a program prints the
//! same bytes. The image is `evo-riscv64-probe:20261028` (platform
//! linux/arm64); nothing RISC-V runs on the host.

// Each test crate that includes this module uses some of the functions.
#![allow(dead_code)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

pub const TARGET: &str = "--target=riscv64-unknown-linux-gnu";
const CONTAINER: &str = "/usr/local/bin/container";
const IMAGE: &str = "evo-riscv64-probe:20261028";

/// The shell variables of the scripts: the compilers and the assembler of the
/// image with the ISA of the target.
pub const TOOLS: &str = "set -e\n\
    ISA='-march=rv64gc -mabi=lp64d'\n\
    GCC=\"riscv64-linux-gnu-gcc-14 $ISA\"\n\
    CLANG=\"clang-19 --target=riscv64-linux-gnu $ISA\"\n\
    AS=\"riscv64-linux-gnu-as $ISA\"\n";

/// Run EvoCC with `source` on the standard input.
pub fn evocc(args: &[&str], source: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_evocc"))
        .args(args)
        .env_remove("EVOCC_SYSROOT")
        .env_remove("EVOCC_BENCH_SYSROOT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(source.as_bytes());
    child.wait_with_output().unwrap()
}

/// A new directory for one test.
pub fn directory(label: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("evocc-rv64-{label}-{}", std::process::id()));
    assert!(!directory.exists());
    std::fs::create_dir(&directory).unwrap();
    directory
}

/// Compile `source` to assembly for RISC-V64 and write it to
/// `directory/name.s`. The driver runs as a C compiler, so the headers of the
/// sysroot are found. Two runs write the same bytes.
pub fn compile(directory: &Path, name: &str, options: &[&str], source: &str) {
    let output = compile_output(directory, name, options, source);
    assert!(
        output.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let assembly = directory.join(format!("{name}.s"));
    let first = std::fs::read(&assembly).unwrap();
    assert!(compile_output(directory, name, options, source)
        .status
        .success());
    assert_eq!(
        std::fs::read(&assembly).unwrap(),
        first,
        "{name}: determinism"
    );
}

/// The output of one EvoCC run that writes `directory/name.s`.
pub fn compile_output(directory: &Path, name: &str, options: &[&str], source: &str) -> Output {
    let input = directory.join(format!("{name}.c"));
    let assembly = directory.join(format!("{name}.s"));
    std::fs::write(&input, source).unwrap();
    let mut args = vec![TARGET.to_owned(), "-S".to_owned()];
    args.extend(options.iter().map(|option| (*option).to_owned()));
    args.push(input.display().to_string());
    args.push("-o".to_owned());
    args.push(assembly.display().to_string());
    Command::new(env!("CARGO_BIN_EXE_evocc"))
        .args(&args)
        .env_remove("EVOCC_SYSROOT")
        .env_remove("EVOCC_BENCH_SYSROOT")
        .output()
        .unwrap()
}

/// Run `script` in the probe image with `directory` mounted at `/work`.
pub fn qemu(directory: &Path, script: &str) -> Output {
    Command::new(CONTAINER)
        .args([
            "run",
            "--rm",
            "--platform",
            "linux/arm64",
            "--network",
            "none",
            "--cpus",
            "2",
            "--memory",
            "2G",
            "-v",
        ])
        .arg(format!("{}:/work", directory.display()))
        .args(["-w", "/work", IMAGE, "sh", "-c", script])
        .output()
        .unwrap()
}

/// Assert that a container step ended with status 0; show its output if not.
pub fn expect_success(step: &str, output: &Output, directory: &Path) {
    assert!(
        output.status.success(),
        "{step}: {}\n{}\nretained {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
        directory.display()
    );
}

/// The text a program printed, from `directory/file`.
pub fn printed(directory: &Path, file: &str) -> String {
    std::fs::read_to_string(directory.join(file)).unwrap_or_else(|_| format!("<no {file}>"))
}
