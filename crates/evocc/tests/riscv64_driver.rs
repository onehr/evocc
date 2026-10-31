//! The RISC-V64 Linux target in the driver (`docs/design/riscv64-linux.md`):
//! target admission, the layout and macro profile, the RV64GC/LP64D options,
//! the proof-required refusal of decision D11 and the explicit RISC-V tools.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

const TRIPLE: &str = "riscv64-unknown-linux-gnu";
const TARGET: &str = "--target=riscv64-unknown-linux-gnu";
const IMAGE: &str = "evo-riscv64-probe:20261028";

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
    // A refused command line can close the pipe before reading the source.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

struct Work(PathBuf);

impl Work {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "evocc-riscv64-driver-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
        path
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_target_is_reported_by_version_and_dumpmachine() {
    let output = evocc().args(["--version", TARGET]).output().unwrap();
    assert!(output.status.success());
    assert!(text(&output.stdout).contains(&format!("Target: {TRIPLE}\n")));
    let output = evocc().args([TARGET, "-dumpmachine"]).output().unwrap();
    assert_eq!(text(&output.stdout), format!("{TRIPLE}\n"));
}

#[test]
fn preprocessing_uses_the_riscv64_profile() {
    let source = concat!(
        "__riscv __riscv_xlen __riscv_float_abi_double __riscv_cmodel_medany ",
        "__CHAR_UNSIGNED__ __WCHAR_TYPE__ __SIZEOF_LONG_DOUBLE__ __PIE__ ",
        "__aarch64__ __ARM_SIZEOF_WCHAR_T __ARM_FEATURE_PAC_DEFAULT\n",
        "#if L'\\xffffffff' < 0 && '\\xff' > 0\nsigned_wide_unsigned_char\n#endif\n",
        "#if __has_builtin(__builtin_clz) && !__has_builtin(__builtin_riscv_pause)\n",
        "front_end_builtins\n#endif\n",
    );
    let output = run(&["-E", "-nostdinc", TARGET, "/dev/stdin"], source);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let words = text(&output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(
        words,
        "1 64 1 1 1 int 16 2 __aarch64__ __ARM_SIZEOF_WCHAR_T __ARM_FEATURE_PAC_DEFAULT \
         signed_wide_unsigned_char front_end_builtins"
    );
}

#[test]
fn short_wide_characters_have_the_gcc_14_macros() {
    let output = run(
        &["-E", "-nostdinc", "-fshort-wchar", TARGET, "/dev/stdin"],
        "__WCHAR_TYPE__ __WCHAR_MIN__ __WCHAR_MAX__ __SIZEOF_WCHAR_T__\n",
    );
    assert!(output.status.success(), "{}", text(&output.stderr));
    let words = text(&output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(words, "short unsigned int 0 0xffff 2");
}

/// The sizes and alignments of `layout.txt`, the probe of design Section 3.2,
/// and of records with unnamed and packed bit-fields.
const LAYOUT: &str = r#"
typedef __WCHAR_TYPE__ wchar;
typedef struct {
    long long a __attribute__((__aligned__(__alignof__(long long))));
    long double b __attribute__((__aligned__(__alignof__(long double))));
} max_align;
#define LAYOUT(T, S, A) _Static_assert(sizeof(T) == S && _Alignof(T) == A, #T);
LAYOUT(_Bool, 1, 1) LAYOUT(char, 1, 1) LAYOUT(short, 2, 2) LAYOUT(int, 4, 4)
LAYOUT(float, 4, 4) LAYOUT(wchar, 4, 4) LAYOUT(long, 8, 8) LAYOUT(long long, 8, 8)
LAYOUT(void *, 8, 8) LAYOUT(__SIZE_TYPE__, 8, 8) LAYOUT(__PTRDIFF_TYPE__, 8, 8)
LAYOUT(double, 8, 8) LAYOUT(__int128, 16, 16) LAYOUT(long double, 16, 16)
LAYOUT(__builtin_va_list, 8, 8) LAYOUT(max_align, 32, 16)
/* Sizes and alignments that riscv64-linux-gnu-gcc-14 gives. An unnamed
 * bit-field does not raise the alignment of its record. An alignment attribute
 * on a bit-field sets its position. A packed or unnamed union bit-field takes
 * its width in bytes. */
LAYOUT(struct { char a; int : 3; }, 2, 1)
LAYOUT(struct { int : 3; }, 1, 1)
LAYOUT(struct { char a; long long : 5; char b; }, 3, 1)
LAYOUT(struct { char a; int : 0; char b; }, 5, 1)
LAYOUT(struct { unsigned :0; }, 0, 1)
LAYOUT(struct { double a; unsigned :0; }, 8, 8)
LAYOUT(struct { unsigned a:3; unsigned b:5; }, 4, 4)
LAYOUT(struct { unsigned :3; }, 1, 1)
LAYOUT(struct { char a; unsigned :3 __attribute__((aligned(16))); char b; }, 18, 1)
LAYOUT(struct { char a; unsigned b:3 __attribute__((aligned(16))); char c; }, 32, 16)
LAYOUT(struct { char a; unsigned b:3; char c; }, 4, 4)
LAYOUT(struct { char a; int : 20; char b; }, 5, 1)
LAYOUT(struct { char a; int b : 20; char c; }, 8, 4)
LAYOUT(struct __attribute__((packed)) { char a; unsigned b:3; }, 2, 1)
LAYOUT(struct __attribute__((packed)) { char a; int : 3; char b; }, 3, 1)
LAYOUT(struct { float f; int : 3; }, 8, 4)
LAYOUT(struct { int : 3; float f; }, 8, 4)
LAYOUT(struct { char a; short : 9; short b; }, 6, 2)
LAYOUT(union { char a; int : 3; }, 1, 1)
LAYOUT(union { unsigned :0; }, 0, 1)
LAYOUT(union { unsigned :3; }, 1, 1)
LAYOUT(union { unsigned a:3; }, 4, 4)
LAYOUT(union __attribute__((packed)) { unsigned a:3; }, 1, 1)
LAYOUT(union { char a; unsigned :17; }, 3, 1)
LAYOUT(union { char a; unsigned b:17; }, 4, 4)
LAYOUT(union { char a; unsigned :3 __attribute__((aligned(8))); }, 1, 1)
LAYOUT(union { char a; unsigned b:3 __attribute__((aligned(8))); }, 8, 8)
LAYOUT(union { long long a; int : 3; }, 8, 8)
LAYOUT(union { char a[3]; int : 3; }, 3, 1)
LAYOUT(union __attribute__((packed)) { char a; unsigned b:12; }, 2, 1)
_Static_assert((char)-1 > 0, "plain char is unsigned");
_Static_assert((wchar)-1 < 0, "wchar_t is signed");
_Static_assert(__LDBL_MANT_DIG__ == 113 && __FLT_EVAL_METHOD__ == 0, "binary128");
"#;

#[test]
fn the_front_end_lays_out_types_as_gcc_14_measures_riscv64() {
    let output = run(&["--parse-only", TARGET, "/dev/stdin"], LAYOUT);
    assert!(output.status.success(), "{}", text(&output.stderr));
    // The same assertions fail for AArch64 Linux: its wchar_t is unsigned and
    // its va_list is a 32-byte record.
    let output = run(
        &[
            "--parse-only",
            "--target=aarch64-unknown-linux-gnu",
            "/dev/stdin",
        ],
        LAYOUT,
    );
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn both_interpreters_run_with_the_riscv64_layout() {
    let source = "int main(void) { return sizeof(long double) + 32 * ((char)-1 > 0) \
                  + 64 * (L'\\xffffffff' < 0); }\n";
    for mode in ["--interpret-c-hir", "--interpret-evoir"] {
        let output = run(&[mode, TARGET, "/dev/stdin"], source);
        assert!(output.status.success(), "{mode}: {}", text(&output.stderr));
        assert_eq!(text(&output.stdout), "112\n", "{mode}");
    }
}

#[test]
fn evoir_text_names_the_riscv64_target() {
    let output = run(
        &["--emit=evoir", TARGET, "/dev/stdin"],
        "int increment(int x) { return x + 1; }\n",
    );
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(text(&output.stdout).starts_with(&format!("target {TRIPLE}\n\nfunc @increment")));
}

#[test]
fn proof_required_riscv64_exits_6_before_any_export() {
    let work = Work::new();
    let source = work.file("abs.c", "int abs_value(int x) { return x < 0 ? -x : x; }\n");
    let directory = work.0.join("proof");
    let output = evocc()
        .args([
            "--emit=asm",
            TARGET,
            &format!("--proof-required={}", directory.display()),
            "--proof-checker=/nonexistent/evoir-sem",
            "--core-entry=abs_value",
            "-O0",
            "-fno-builtin",
        ])
        .arg(&source)
        .output()
        .unwrap();
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(6), "{stderr}");
    assert!(output.stdout.is_empty());
    assert!(
        !directory.exists(),
        "no stage export or certificate directory"
    );
    assert!(stderr.contains("no output was written"), "{stderr}");
    assert!(stderr.contains(TRIPLE), "{stderr}");
}

const AARCH64_OPTIONS: &[&str] = &[
    "-mgeneral-regs-only",
    "-mno-general-regs-only",
    "-mbranch-protection=pac-ret",
    "-mbranch-protection=none",
    "-mcmodel=tiny",
    "-mcmodel=small",
    "-mstrict-align",
    "-mno-strict-align",
    "-ffixed-x18",
    "-mstack-protector-guard=sysreg",
    "-mstack-protector-guard=global",
    "--isel-opt=constants",
    "--frame-opt=paired-saves",
    "--regalloc-opt=copy-hints",
];

#[test]
fn aarch64_options_are_refused_for_riscv64() {
    for option in AARCH64_OPTIONS {
        let output = run(
            &["--emit=evoir", TARGET, option, "/dev/stdin"],
            "int f(void) { return 0; }\n",
        );
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{option}: {stderr}");
        assert!(
            stderr.contains(option) && stderr.contains(TRIPLE),
            "{option}: {stderr}"
        );
        assert!(output.stdout.is_empty(), "{option}");
    }
    // The cc command line refuses them too, under every warning level.
    let work = Work::new();
    let source = work.file("f.c", "int f(void) { return 0; }\n");
    for option in ["-mgeneral-regs-only", "-ffixed-x18", "-mcmodel=small"] {
        let output = evocc()
            .args([TARGET, "-w", "-nostdinc", "-fsyntax-only", option])
            .arg(&source)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{option}");
        assert!(text(&output.stderr).contains(option), "{option}");
    }
}

#[test]
fn only_the_rv64gc_lp64d_medany_profile_is_admitted() {
    let work = Work::new();
    let source = work.file("f.c", "int f(void) { return 0; }\n");
    let strict = |options: &[&str]| {
        let mut args = vec!["--emit=evoir", TARGET];
        args.extend_from_slice(options);
        args.push("/dev/stdin");
        run(&args, "int f(void) { return 0; }\n")
    };
    let cc = |options: &[&str]| {
        evocc()
            .args([TARGET, "-w", "-nostdinc", "-fsyntax-only"])
            .args(options)
            .arg(&source)
            .output()
            .unwrap()
    };
    let admitted = ["-march=rv64gc", "-mabi=lp64d", "-mcmodel=medany"];
    for output in [strict(&admitted), cc(&admitted)] {
        assert!(output.status.success(), "{}", text(&output.stderr));
    }
    for option in [
        "-mabi=lp64",
        "-mabi=lp64f",
        "-mabi=ilp32d",
        "-march=rv64imac",
        "-march=rv32gc",
        "-march=rv64gcv",
        "-mcmodel=medlow",
    ] {
        for output in [strict(&[option]), cc(&[option])] {
            let stderr = text(&output.stderr);
            assert_eq!(output.status.code(), Some(1), "{option}: {stderr}");
            assert!(stderr.contains(option), "{option}: {stderr}");
        }
    }
}

const ASSEMBLY: &str = "\t.option norvc\n\t.text\n\t.globl f\nf:\n\tret\n";

/// Autoconf passes `-g -O2` by default, so a build with `CC=evocc` meets `-g`
/// at once. The cc command line takes it as an option with no effect and says
/// so, as it does for other options that change no result; the assembly has
/// no debug information. `-Werror` makes the warning a refusal, `-w` silences
/// it, and the development interface still refuses the option by name.
#[test]
fn the_cc_command_line_takes_g_and_says_that_it_has_no_effect() {
    let work = Work::new();
    let input = work.file("f.c", "int twice(int x) { return x << 1; }\n");
    let assembly = work.0.join("f.s");
    let compile = |options: &[&str]| {
        let _ = std::fs::remove_file(&assembly);
        evocc()
            .args([TARGET, "-nostdinc", "-S", "-O2"])
            .args(options)
            .arg(&input)
            .arg("-o")
            .arg(&assembly)
            .output()
            .unwrap()
    };
    let warning = "option `-g` is not supported and has no effect";
    for option in ["-g", "-gdwarf-4"] {
        let output = compile(&[option]);
        let stderr = text(&output.stderr);
        assert!(output.status.success(), "{option}: {stderr}");
        assert!(stderr.contains(warning), "{option}: {stderr}");
        let source = std::fs::read_to_string(&assembly).unwrap();
        assert!(source.contains("twice:"), "{source}");
        assert!(
            !source.contains(".debug") && !source.contains(".loc "),
            "{source}"
        );
    }
    let output = compile(&["-g", "-w"]);
    assert!(output.status.success() && text(&output.stderr).is_empty());
    let output = compile(&["-g", "-Werror"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        text(&output.stderr).contains(warning),
        "{}",
        text(&output.stderr)
    );
    assert!(!assembly.exists());
    let output = run(
        &["--emit=asm", "-nostdinc", TARGET, "-g", "/dev/stdin"],
        "int x;\n",
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("requests debug information"));
}

fn image_available() -> bool {
    Command::new("/usr/local/bin/container")
        .args(["image", "list"])
        .output()
        .is_ok_and(|output| {
            let (name, tag) = IMAGE.split_once(':').unwrap();
            output.status.success()
                && text(&output.stdout).lines().any(|line| {
                    let mut columns = line.split_whitespace();
                    columns.next() == Some(name) && columns.next() == Some(tag)
                })
        })
}

#[test]
fn the_riscv64_assembler_is_never_a_host_tool() {
    let work = Work::new();
    let input = work.file("f.s", ASSEMBLY);
    let object = work.0.join("f.o");
    // Without the container runtime on the path the tool cannot start. The
    // trace still shows the command, which names only RISC-V tools.
    let output = evocc()
        .current_dir(&work.0)
        .env("PATH", work.0.join("empty-path"))
        .args([TARGET, "-v", "-c"])
        .arg(&input)
        .arg("-o")
        .arg(&object)
        .output()
        .unwrap();
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(!object.exists());
    if cfg!(target_os = "macos") {
        let trace = stderr
            .lines()
            .find(|line| line.starts_with(" container run"))
            .unwrap_or_else(|| panic!("no tool trace: {stderr}"));
        assert!(
            trace.contains(&format!(
                "{IMAGE} riscv64-linux-gnu-gcc-14 -march=rv64gc -mabi=lp64d -c -x assembler"
            )),
            "{trace}"
        );
    } else if !cfg!(target_arch = "riscv64") {
        // A Linux host without a cross driver on the path has no RISC-V64 tool.
        assert!(stderr.contains("no RISC-V64 assembler"), "{stderr}");
    }
    assert!(!stderr.contains("-arch arm64"), "{stderr}");
    assert!(!stderr
        .lines()
        .any(|line| line.starts_with(" cc ") || line.starts_with(" gcc ")));
}

#[test]
fn an_assembled_object_is_an_lp64d_riscv_elf_file() {
    if !image_available() {
        println!("skipped=the container runtime or {IMAGE} is absent");
        return;
    }
    let work = Work::new();
    let input = work.file("f.s", ASSEMBLY);
    let object = work.0.join("f.o");
    let output = evocc()
        .current_dir(&work.0)
        .args([TARGET, "-c"])
        .arg(&input)
        .arg("-o")
        .arg(&object)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output.stderr));
    let bytes = std::fs::read(&object).unwrap();
    assert_eq!(&bytes[..4], b"\x7fELF");
    // ELFCLASS64, little-endian, EM_RISCV, and the double-float ABI flag.
    assert_eq!((bytes[4], bytes[5]), (2, 1));
    assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), 243);
    let flags = u32::from_le_bytes([bytes[48], bytes[49], bytes[50], bytes[51]]);
    assert_eq!(flags & 0x6, 0x4, "e_flags {flags:#x}");
}

#[test]
fn a_c_source_becomes_an_lp64d_object() {
    if !image_available() {
        println!("skipped=the container runtime or {IMAGE} is absent");
        return;
    }
    let work = Work::new();
    let input = work.file("f.c", "int twice(int x) { return x << 1; }\n");
    let object = work.0.join("f.o");
    let output = evocc()
        .current_dir(&work.0)
        .args([TARGET, "-nostdinc", "-c"])
        .arg(&input)
        .arg("-o")
        .arg(&object)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output.stderr));
    let bytes = std::fs::read(&object).unwrap();
    assert_eq!(&bytes[..4], b"\x7fELF");
    assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), 243);
    let flags = u32::from_le_bytes([bytes[48], bytes[49], bytes[50], bytes[51]]);
    // EF_RISCV_FLOAT_ABI_DOUBLE. EF_RISCV_RVC follows -march=rv64gc; the lane
    // audit reads the instructions themselves.
    assert_eq!(flags & 0x6, 0x4, "e_flags {flags:#x}");
}

#[cfg(not(target_os = "linux"))]
#[test]
fn linking_for_riscv64_on_this_host_requires_a_named_linker() {
    let work = Work::new();
    let object = work.file("f.o", "");
    let output = evocc()
        .current_dir(&work.0)
        .args([TARGET])
        .arg(&object)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("requires --linker"));
}

fn fake_root(work: &Work, name: &str, value: u32) -> PathBuf {
    work.file(
        &format!("{name}/usr/include/stdio.h"),
        &format!("#define SELECTED_ROOT {value}\n"),
    );
    work.0.join(name)
}

#[test]
fn riscv64_headers_come_from_a_riscv64_root_only() {
    let work = Work::new();
    let source = work.file(
        "probe.c",
        "#include <stdio.h>\nint selected = SELECTED_ROOT;\n",
    );
    let aarch64 = fake_root(&work, "aarch64", 1);
    let riscv64 = fake_root(&work, "riscv64", 2);
    // A copy outside the checkout finds no bundled or source-checkout root.
    let copy = work.0.join("bin/evocc");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_evocc"), &copy).unwrap();
    let compile = |extra: &[&str], environment: Option<&Path>| {
        let mut command = Command::new(&copy);
        command
            .current_dir(&work.0)
            .env_remove("EVOCC_SYSROOT")
            .args(["--error-format=short", TARGET, "-v", "-E"]);
        if let Some(root) = environment {
            command.env("EVOCC_SYSROOT", root);
        }
        command.args(extra).arg(&source).output().unwrap()
    };
    // The AArch64 header root of EVOCC_SYSROOT never serves RISC-V. A
    // RISC-V64 Linux host would use its own root instead.
    if !cfg!(all(target_os = "linux", target_arch = "riscv64")) {
        let output = compile(&[], Some(&aarch64));
        assert_eq!(output.status.code(), Some(1), "{}", text(&output.stdout));
        assert!(text(&output.stderr).contains("sysroot"));
    }
    let explicit = format!("--sysroot={}", riscv64.display());
    let output = compile(&[&explicit], Some(&aarch64));
    let stderr = text(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(text(&output.stdout)
        .replace(' ', "")
        .contains("intselected=2;"));
    assert!(stderr.contains(&format!(
        "Sysroot: {}",
        riscv64.canonicalize().unwrap().display()
    )));
}

/// The checkout's exported sysroot (`tools/export-sysroot.sh --target
/// riscv64-unknown-linux-gnu`) serves the C library and GCC headers to a
/// binary that runs from the checkout. The tree is not tracked, so the test
/// stops when it is absent.
#[test]
fn the_exported_riscv64_sysroot_serves_the_system_headers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../sysroot/riscv64-unknown-linux-gnu")
        .canonicalize()
        .ok()
        .filter(|root| root.join("usr/include/stdio.h").is_file());
    let Some(root) = root else {
        println!("skipped=the RISC-V64 sysroot is not exported");
        return;
    };
    let source = "#include <stddef.h>\n#include <limits.h>\n#include <stdint.h>\n\
                  #include <stdio.h>\n\
                  size_t size = sizeof(long);\nint largest = INT_MAX;\n\
                  int64_t wide = INT64_MIN;\nint (*print)(const char *, ...) = printf;\n";
    let output = run(&["-E", "-v", TARGET, "/dev/stdin"], source);
    let stderr = text(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr.contains(&format!("Sysroot: {}", root.display())),
        "{stderr}"
    );
    // The tail is the four declarations of the source, after every header.
    let stdout = text(&output.stdout);
    let tail = stdout
        .split("extern int __overflow(FILE*,int);")
        .last()
        .unwrap();
    assert_eq!(
        tail.split_whitespace().collect::<String>(),
        "size_tsize=sizeof(long);intlargest=0x7fffffff;\
         int64_twide=(-9223372036854775807L-1);int(*print)(constchar*,...)=printf;"
    );
    assert!(stdout.contains("extern int printf(const char*__restrict __format,...);"));
}
