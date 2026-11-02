//! The programs of the M5b lanes: C built by EvoCC and by GCC 14, run under
//! Rosetta (the amd64 image) and under `qemu-x86_64 -cpu qemu64` (the arm64
//! probe image). GCC 14 is the oracle: every build of a program prints the
//! same bytes.

// Each test crate that includes this module uses some of the functions.
#![allow(dead_code)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

pub const TARGET: &str = "--target=x86_64-unknown-linux-gnu";
const CONTAINER: &str = "/usr/local/bin/container";
const AMD64: &str = "evo-nexlab-amd64:sealed";
const QEMU: &str = "evo-riscv64-probe:20261028";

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
    let directory = std::env::temp_dir().join(format!("evocc-x86-{label}-{}", std::process::id()));
    assert!(!directory.exists());
    std::fs::create_dir(&directory).unwrap();
    directory
}

/// Compile `source` to assembly for x86-64 and write it to `directory/name.s`.
/// The driver runs as a C compiler, so the headers of the sysroot are found.
/// The assembly passes the LLVM assembler of the host too.
pub fn compile(directory: &Path, name: &str, options: &[&str], source: &str) {
    let input = directory.join(format!("{name}.c"));
    let assembly = directory.join(format!("{name}.s"));
    std::fs::write(&input, source).unwrap();
    let mut args = vec![TARGET.to_owned(), "-S".to_owned()];
    args.extend(options.iter().map(|option| (*option).to_owned()));
    args.push(input.display().to_string());
    args.push("-o".to_owned());
    args.push(assembly.display().to_string());
    let build = || {
        Command::new(env!("CARGO_BIN_EXE_evocc"))
            .args(&args)
            .env_remove("EVOCC_SYSROOT")
            .env_remove("EVOCC_BENCH_SYSROOT")
            .output()
            .unwrap()
    };
    let output = build();
    assert!(
        output.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let first = std::fs::read(&assembly).unwrap();
    assert!(build().status.success());
    assert_eq!(
        std::fs::read(&assembly).unwrap(),
        first,
        "{name}: determinism"
    );
    let llvm = Command::new("clang")
        .args(["-target", "x86_64-unknown-linux-gnu", "-c"])
        .arg(&assembly)
        .arg("-o")
        .arg(directory.join(format!("{name}.llvm.o")))
        .output()
        .unwrap();
    assert!(
        llvm.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&llvm.stderr)
    );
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

/// Run `script` in the amd64 image (Rosetta), which holds GCC 14.
pub fn amd64(directory: &Path, script: &str) -> Output {
    container("linux/amd64", AMD64, directory, script)
}

/// Run `script` in the arm64 image that holds `qemu-x86_64`.
pub fn qemu(directory: &Path, script: &str) -> Output {
    container("linux/arm64", QEMU, directory, script)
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
