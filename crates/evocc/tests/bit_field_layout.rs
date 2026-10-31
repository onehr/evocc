//! Bit-field layout on the four targets (EvoIR 10.1.3). Every value below is
//! what a reference compiler prints for the shape: Apple clang 21 for
//! `aarch64-apple-darwin`, and GCC 14 and Clang 19, which agree, for the three
//! Linux targets. Apple clang, x86-64 GCC and RISC-V GCC give one table. On
//! `aarch64-unknown-linux-gnu` alone, an unnamed bit-field raises the alignment
//! of its record.
//!
//! The call tests pass records with unnamed bit-fields across a call in both
//! directions: EvoCC compiles the callee, which also calls back into the
//! driver, and the reference compiler builds the driver.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const DARWIN: usize = 0;
const AARCH64_LINUX: usize = 1;
const X86_64: usize = 2;
const RISCV64: usize = 3;

const TRIPLES: [&str; 4] = [
    "aarch64-apple-darwin",
    "aarch64-unknown-linux-gnu",
    "x86_64-unknown-linux-gnu",
    "riscv64-unknown-linux-gnu",
];

struct Shape {
    id: &'static str,
    ty: &'static str,
    /// Size and alignment on the targets of `TRIPLES`.
    layout: [(u64, u32); 4],
    /// Byte offsets of the members that follow a bit-field. They are equal on
    /// the four targets.
    offsets: &'static [(&'static str, u64)],
}

const fn shape(
    id: &'static str,
    ty: &'static str,
    layout: [(u64, u32); 4],
    offsets: &'static [(&'static str, u64)],
) -> Shape {
    Shape {
        id,
        ty,
        layout,
        offsets,
    }
}

#[rustfmt::skip]
const SHAPES: [Shape; 30] = [
    shape("s01", "struct { char a; int : 3; }", [(2, 1), (4, 4), (2, 1), (2, 1)], &[]),
    shape("s02", "struct { int : 3; }", [(1, 1), (4, 4), (1, 1), (1, 1)], &[]),
    shape("s03", "struct { char a; long long : 5; char b; }", [(3, 1), (8, 8), (3, 1), (3, 1)], &[("b", 2)]),
    shape("s04", "struct { char a; int : 0; char b; }", [(5, 1), (8, 4), (5, 1), (5, 1)], &[("b", 4)]),
    shape("s05", "struct { unsigned :0; }", [(0, 1), (0, 4), (0, 1), (0, 1)], &[]),
    shape("s06", "struct { double a; unsigned :0; }", [(8, 8), (8, 8), (8, 8), (8, 8)], &[]),
    shape("s07", "struct { unsigned a:3; unsigned b:5; }", [(4, 4), (4, 4), (4, 4), (4, 4)], &[]),
    shape("s08", "struct { unsigned :3; }", [(1, 1), (4, 4), (1, 1), (1, 1)], &[]),
    shape("s09", "struct { char a; unsigned :3 __attribute__((aligned(16))); char b; }", [(18, 1), (32, 16), (18, 1), (18, 1)], &[("b", 17)]),
    shape("s10", "struct { char a; unsigned b:3 __attribute__((aligned(16))); char c; }", [(32, 16), (32, 16), (32, 16), (32, 16)], &[("c", 17)]),
    shape("s11", "struct { char a; unsigned b:3; char c; }", [(4, 4), (4, 4), (4, 4), (4, 4)], &[("c", 2)]),
    shape("s12", "struct { char a; int : 20; char b; }", [(5, 1), (8, 4), (5, 1), (5, 1)], &[("b", 4)]),
    shape("s13", "struct { char a; int b : 20; char c; }", [(8, 4), (8, 4), (8, 4), (8, 4)], &[("c", 4)]),
    shape("s14", "struct __attribute__((packed)) { char a; unsigned b:3; }", [(2, 1), (2, 1), (2, 1), (2, 1)], &[]),
    shape("s15", "struct __attribute__((packed)) { char a; int : 3; char b; }", [(3, 1), (3, 1), (3, 1), (3, 1)], &[("b", 2)]),
    shape("s16", "struct { float f; int : 3; }", [(8, 4), (8, 4), (8, 4), (8, 4)], &[]),
    shape("s17", "struct { int : 3; float f; }", [(8, 4), (8, 4), (8, 4), (8, 4)], &[("f", 4)]),
    shape("s18", "struct { char a; short : 9; short b; }", [(6, 2), (6, 2), (6, 2), (6, 2)], &[("b", 4)]),
    shape("u01", "union { char a; int : 3; }", [(1, 1), (4, 4), (1, 1), (1, 1)], &[]),
    shape("u02", "union { unsigned :0; }", [(0, 1), (0, 4), (0, 1), (0, 1)], &[]),
    shape("u03", "union { unsigned :3; }", [(1, 1), (4, 4), (1, 1), (1, 1)], &[]),
    shape("u04", "union { unsigned a:3; }", [(4, 4), (4, 4), (4, 4), (4, 4)], &[]),
    shape("u05", "union __attribute__((packed)) { unsigned a:3; }", [(1, 1), (1, 1), (1, 1), (1, 1)], &[]),
    shape("u06", "union { char a; unsigned :17; }", [(3, 1), (4, 4), (3, 1), (3, 1)], &[]),
    shape("u07", "union { char a; unsigned b:17; }", [(4, 4), (4, 4), (4, 4), (4, 4)], &[]),
    shape("u08", "union { char a; unsigned :3 __attribute__((aligned(8))); }", [(1, 1), (8, 8), (1, 1), (1, 1)], &[]),
    shape("u09", "union { char a; unsigned b:3 __attribute__((aligned(8))); }", [(8, 8), (8, 8), (8, 8), (8, 8)], &[]),
    shape("u10", "union { long long a; int : 3; }", [(8, 8), (8, 8), (8, 8), (8, 8)], &[]),
    shape("u11", "union { char a[3]; int : 3; }", [(3, 1), (4, 4), (3, 1), (3, 1)], &[]),
    shape("u12", "union __attribute__((packed)) { char a; unsigned b:12; }", [(2, 1), (2, 1), (2, 1), (2, 1)], &[]),
];

fn evocc() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_evocc"));
    command
        .env_remove("EVOCC_SYSROOT")
        .env_remove("EVOCC_AS")
        .env_remove("EVOCC_CC")
        .arg("--error-format=short");
    command
}

fn run(args: &[&str], input: &str) -> Output {
    let mut child = evocc()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

/// The assertions of one shape on one target.
fn assertions(shape: &Shape, target: usize) -> String {
    let (size, align) = shape.layout[target];
    let id = shape.id;
    let mut text = format!(
        "typedef {} {id}_t;\n_Static_assert(sizeof({id}_t) == {size} && _Alignof({id}_t) == {align}, \"{id}\");\n",
        shape.ty
    );
    for (member, offset) in shape.offsets {
        writeln!(
            text,
            "_Static_assert(__builtin_offsetof({id}_t, {member}) == {offset}, \"{id}.{member}\");"
        )
        .unwrap();
    }
    text
}

fn accepts(target: usize, source: &str) -> bool {
    let triple = format!("--target={}", TRIPLES[target]);
    run(&["--parse-only", &triple, "/dev/stdin"], source)
        .status
        .success()
}

/// The value of `expression` as the C-HIR interpreter evaluates it.
fn evaluate(target: usize, shape: &Shape, expression: &str) -> i64 {
    let triple = format!("--target={}", TRIPLES[target]);
    let source = format!(
        "int main(void) {{ typedef {} T; return {expression}; }}\n",
        shape.ty
    );
    let output = run(&["--interpret-c-hir", &triple, "/dev/stdin"], &source);
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap_or(-1)
}

/// Every shape agrees with the reference. A failure names each shape that
/// differs with both layouts.
fn check(target: usize) {
    let everything: String = SHAPES.iter().map(|s| assertions(s, target)).collect();
    if accepts(target, &everything) {
        return;
    }
    let mut differences = Vec::new();
    for shape in SHAPES
        .iter()
        .filter(|s| !accepts(target, &assertions(s, target)))
    {
        let got = evaluate(target, shape, "sizeof(T) * 32 + _Alignof(T)");
        let (size, align) = shape.layout[target];
        let mut line = format!(
            "{} {}: reference {size}/{align}, EvoCC {}/{}",
            shape.id,
            shape.ty,
            got / 32,
            got % 32
        );
        for (member, offset) in shape.offsets {
            let at = evaluate(target, shape, &format!("__builtin_offsetof(T, {member})"));
            write!(line, "; {member} at {offset}, EvoCC {at}").unwrap();
        }
        differences.push(line);
    }
    panic!(
        "{} of {} shapes differ on {}:\n{}",
        differences.len(),
        SHAPES.len(),
        TRIPLES[target],
        differences.join("\n")
    );
}

#[test]
fn aarch64_apple_darwin_lays_out_bit_fields_as_apple_clang_21() {
    check(DARWIN);
}

#[test]
fn aarch64_unknown_linux_gnu_lays_out_bit_fields_as_gcc_14_and_clang_19() {
    check(AARCH64_LINUX);
}

#[test]
fn x86_64_unknown_linux_gnu_lays_out_bit_fields_as_gcc_14_and_clang_19() {
    check(X86_64);
}

#[test]
fn riscv64_unknown_linux_gnu_lays_out_bit_fields_as_gcc_14_and_clang_19() {
    check(RISCV64);
}

fn abi_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/riscv64/abi")
}

/// A fresh directory with the unit and the driver of the shared ABI shape
/// `bitfields`. It is removed unless the test panics.
struct Work(PathBuf);

impl Work {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "evocc-bit-field-layout-{label}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        for name in [
            "bitfields.h",
            "bitfields_callee.c",
            "bitfields_driver.c",
            "bitfields.expected",
        ] {
            std::fs::copy(abi_directory().join(name), path.join(name)).unwrap();
        }
        Self(path)
    }

    /// The assembly that EvoCC writes for the callee.
    fn callee(&self, triple: &str) {
        let output = evocc()
            .current_dir(&self.0)
            .args([
                "--emit=asm",
                "-nostdinc",
                &format!("--target={triple}"),
                "bitfields_callee.c",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{triple}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::fs::write(self.0.join("callee.s"), output.stdout).unwrap();
    }

    fn expected(&self) -> String {
        std::fs::read_to_string(self.0.join("bitfields.expected")).unwrap()
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("retained: {}", self.0.display());
        } else {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// Apple clang builds the driver, and the EvoCC callee reaches it and is
/// reached from it. The reference pair of the driver alone fixes the output.
#[cfg(target_os = "macos")]
#[test]
fn unnamed_bit_field_records_cross_calls_with_apple_clang() {
    let work = Work::new("darwin");
    work.callee(TRIPLES[DARWIN]);
    let mut failures = Vec::new();
    for level in ["-O0", "-O2"] {
        let built = Command::new("clang")
            .current_dir(&work.0)
            .args([level, "-o", "bitfields", "bitfields_driver.c", "callee.s"])
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "clang {level}: {}",
            String::from_utf8_lossy(&built.stderr)
        );
        let ran = Command::new(work.0.join("bitfields")).output().unwrap();
        let stdout = String::from_utf8_lossy(&ran.stdout).into_owned();
        if stdout != work.expected() || ran.status.code() != Some(0) {
            let bad: Vec<_> = stdout.lines().filter(|l| !l.ends_with(" ok")).collect();
            failures.push(format!(
                "Apple clang {level}: status {:?}\n{}",
                ran.status.code(),
                bad.join("\n")
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

const CONTAINER: &str = "/usr/local/bin/container";
const PROBE_IMAGE: &str = "evo-riscv64-probe:20261028";

/// Why the AArch64 Linux compilers cannot run on this host.
fn unavailable() -> Option<String> {
    let listing = Command::new(CONTAINER).args(["image", "list"]).output();
    let Ok(listing) = listing else {
        return Some(format!("{CONTAINER} is absent"));
    };
    let (name, tag) = PROBE_IMAGE.split_once(':').unwrap();
    let present = listing.status.success()
        && String::from_utf8_lossy(&listing.stdout)
            .lines()
            .any(|line| {
                let mut columns = line.split_whitespace();
                columns.next() == Some(name) && columns.next() == Some(tag)
            });
    (!present).then(|| format!("{PROBE_IMAGE} is absent"))
}

/// GCC 14 and Clang 19 build the driver at -O0 and -O2 and assemble the EvoCC
/// callee, in the image whose native architecture is AArch64.
#[test]
fn unnamed_bit_field_records_cross_calls_with_gcc_14_and_clang_19_on_aarch64_linux() {
    if let Some(reason) = unavailable() {
        println!("skipped={reason}");
        return;
    }
    let work = Work::new("aarch64-linux");
    work.callee(TRIPLES[AARCH64_LINUX]);
    std::fs::write(
        work.0.join("runner.sh"),
        "#!/bin/sh\ncd /work || exit 2\n\
         for cc in gcc-14 clang-19; do for level in -O0 -O2; do\n\
         echo \"== $cc $level\"\n\
         $cc $level -o prog bitfields_driver.c callee.s 2>build.err || { head -c 400 build.err; continue; }\n\
         ./prog; echo \"status $?\"\n\
         done; done\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(
            work.0.join("runner.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    let output = Command::new(CONTAINER)
        .args([
            "run",
            "--rm",
            "--platform",
            "linux/arm64",
            "--network",
            "none",
        ])
        .arg("--volume")
        .arg(format!("{}:/work", work.0.display()))
        .args([PROBE_IMAGE, "/work/runner.sh"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let expected = work.expected();
    let mut failures = Vec::new();
    for section in stdout.split("== ").skip(1) {
        let (heading, body) = section.split_once('\n').unwrap_or((section, ""));
        let (lines, status) = body.rsplit_once("status ").unwrap_or((body, "missing"));
        if lines != expected || status.trim() != "0" {
            let bad: Vec<_> = lines.lines().filter(|l| !l.ends_with(" ok")).collect();
            failures.push(format!(
                "{heading}: status {}\n{}",
                status.trim(),
                bad.join("\n")
            ));
        }
    }
    assert_eq!(stdout.matches("== ").count(), 4, "{stdout}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
