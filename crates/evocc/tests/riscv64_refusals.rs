//! The RISC-V64 M1 scope in the driver (`docs/design/riscv64-linux.md`,
//! Section 6): a C source with a form outside M1 stops before emission with a
//! named refusal, and an option that M1 does not implement is refused by name.

use std::io::Write;
use std::process::{Command, Output, Stdio};

const TARGET: &str = "--target=riscv64-unknown-linux-gnu";

fn compile(options: &[&str], source: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_evocc"))
        .env_remove("EVOCC_SYSROOT")
        .env_remove("EVOCC_AS")
        .env_remove("EVOCC_CC")
        .args(["--error-format=short", "--emit=asm", "-nostdinc", TARGET])
        .args(options)
        .arg("/dev/stdin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(source.as_bytes());
    child.wait_with_output().unwrap()
}

fn assert_refused(options: &[&str], source: &str, code: &str, subject: &str) {
    let output = compile(options, source);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{subject}: {stderr}");
    assert!(output.stdout.is_empty(), "{subject}: assembly was written");
    assert!(
        stderr.lines().any(|line| line.contains(code)
            && line.contains(subject)
            && line.contains("RISC-V64 M1")),
        "expected {code} naming {subject}:\n{stderr}"
    );
}

#[test]
fn source_forms_outside_m1_are_refused_by_name() {
    let cases = [
        ("double twice(double x) { return x * 2.0; }", "E4009", "floating point"),
        ("long double same(long double x) { return x; }", "E4009", "floating point"),
        ("int counter; int bump(void) { return ++counter; }", "E4009", "global data"),
        (
            "struct pair { long a, b; }; long sum(struct pair p) { return p.a + p.b; }",
            "E4009",
            "record",
        ),
        ("int first(int n, ...) { return n; }", "E4009", "varargs"),
        (
            "int load(int *p) { return __atomic_load_n(p, __ATOMIC_SEQ_CST); }",
            "E4009",
            "atomics",
        ),
        ("_Thread_local int t; int get(void) { return t; }", "E4009", "thread-local storage"),
        (
            "int fence(int x) { __asm__ volatile(\"\" ::: \"memory\"); return x; }",
            "E4009",
            "inline assembly",
        ),
        (
            "typedef int v4 __attribute__((vector_size(16)));\nv4 add(v4 a, v4 b) { return a + b; }",
            "E4002",
            "vectors",
        ),
        (
            "int last(int n) { int a[n]; a[n - 1] = n; return a[n - 1]; }",
            "E4009",
            "dynamic stack allocation",
        ),
        (
            "struct big { long x[4]; };\nvoid copy(struct big *d, struct big *s) { *d = *s; }",
            "E4009",
            "memory copies",
        ),
        ("int peek(volatile int *p) { return *p; }", "E4009", "volatile"),
        (
            "struct __attribute__((packed)) p { char c; int i; };\n\
             int get(int x) { struct p v; v.i = x; return v.i; }",
            "E4009",
            "unaligned accesses",
        ),
        ("int answer(void); int (*pick(void))(void) { return answer; }", "E4009", "function addresses"),
    ];
    for (source, code, subject) in cases {
        assert_refused(&[], source, code, subject);
    }
}

const BUFFER: &str = "int pick(int i) { char buf[16]; buf[i & 15] = (char)i; return buf[3]; }\n";

#[test]
fn the_stack_protector_and_patchable_entries_are_refused_by_name() {
    assert_refused(
        &["-fstack-protector-strong"],
        BUFFER,
        "E4009",
        "stack protector",
    );
    assert_refused(
        &["-fpatchable-function-entry=2"],
        "int same(int x) { return x; }\n",
        "E4009",
        "patchable function entry",
    );
}

#[test]
fn options_outside_m1_are_refused_by_name() {
    let source = "int same(int x) { return x; }\n";
    for (option, subject) in [
        ("-ffunction-sections", "function sections"),
        ("-fdata-sections", "data sections"),
        ("-funwind-tables", "unwind tables"),
        ("-fasynchronous-unwind-tables", "unwind tables"),
    ] {
        assert_refused(&[option], source, "E4009", subject);
    }
}

#[test]
fn debug_information_is_refused_by_name() {
    for option in ["-g", "-gdwarf-4"] {
        let output = compile(&[option], "int same(int x) { return x; }\n");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{option}: {stderr}");
        assert!(output.stdout.is_empty(), "{option}: assembly was written");
        assert!(
            stderr.contains(&format!("`{option}`")) && stderr.contains("RISC-V64 M1"),
            "{option}: {stderr}"
        );
    }
    assert!(compile(&["-g0"], "int same(int x) { return x; }\n")
        .status
        .success());
}

/// The text of a successful compilation.
fn assembly(options: &[&str], source: &str) -> String {
    let output = compile(options, source);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn an_m1_source_compiles_to_rv64gc_assembly() {
    // Integer arithmetic, a local array, a call with a stack argument and a
    // checked division: every form is inside M1.
    let source = "long callee(long a, long b, long c, long d, long e, long f, long g, long h, int i);\n\
                  int pick(int i, int j) { char buf[16]; buf[i & 15] = (char)j; return buf[3] / (j | 1); }\n\
                  long nine(int i) { return callee(1, 2, 3, 4, 5, 6, 7, 8, i) + pick(i, i); }\n";
    for options in [&[][..], &["-fno-stack-protector"][..]] {
        let text = assembly(options, source);
        for line in [
            ".option norvc\n",
            ".globl pick\n",
            "pick:\n",
            "nine:\n",
            "    call callee\n",
        ] {
            assert!(text.contains(line), "{line:?} in\n{text}");
        }
        // The ninth argument is the first stack slot of the outgoing area.
        assert!(text.contains("    sd "), "{text}");
        assert!(!text.contains("//") && !text.contains(".xword"), "{text}");
    }
}

#[test]
fn a_used_static_function_is_emitted_or_refused_and_never_dropped() {
    let text = assembly(
        &[],
        "static __attribute__((used)) int kept(int x) { return x + 1; }\n\
         static int dropped(int x) { return x - 1; }\n\
         int visible(int x) { return x; }\n",
    );
    assert!(
        text.contains("\nkept:\n") && !text.contains(".globl kept"),
        "{text}"
    );
    assert!(!text.contains("dropped"), "{text}");
    assert_refused(
        &[],
        "static __attribute__((used)) double scaled(double x) { return x * 2.0; }\n",
        "E4009",
        "floating point",
    );
}
