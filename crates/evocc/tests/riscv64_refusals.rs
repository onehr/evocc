//! The RISC-V64 scope in the driver (`docs/design/riscv64-linux.md`,
//! Section 6): a C source with a form outside the admitted scope stops before
//! emission with a named refusal, and an option that the backend does not
//! implement is refused by name.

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
            && line.contains("outside the RISC-V64 scope")),
        "expected {code} naming {subject}:\n{stderr}"
    );
}

#[test]
fn source_forms_outside_the_scope_are_refused_by_name() {
    let cases = [
        (
            "long double _Complex product(long double _Complex a, long double _Complex b) { return a * b; }",
            "E4009",
            "complex long double multiplication and division",
        ),
        (
            "typedef int v4 __attribute__((vector_size(16)));\nv4 add(v4 a, v4 b) { return a + b; }",
            "E4002",
            "vectors",
        ),
        (
            "int clobber(int x) { __asm__ volatile(\"nop\" ::: \"x10\"); return x; }",
            "E4009",
            "inline assembly that clobbers a register",
        ),
        (
            "int fixed(int x) { register int r __asm__(\"x10\") = x; __asm__ volatile(\"nop\" : \"+r\"(r)); return r; }",
            "E4009",
            "inline assembly with a register variable",
        ),
        (
            "double lane(double x) { __asm__ volatile(\"fmv.d %0, %0\" : \"+w\"(x)); return x; }",
            "E4009",
            "a floating-point or vector register in Asm",
        ),
        (
            "_Float16 identity(_Float16 x) { return x; }",
            "E4009",
            "half-precision floating point in a parameter, a result or a call",
        ),
        (
            "volatile long double v;\nlong double get(void) { return v; }",
            "E4009",
            "volatile pair accesses",
        ),
        (
            "char byte(char *p) { return __atomic_fetch_add(p, 1, __ATOMIC_SEQ_CST); }",
            "E4009",
            "atomic read-modify-write of fewer than four bytes",
        ),
        (
            "struct __attribute__((packed)) p { char c; volatile int i; };\nint get(struct p *x) { return x->i; }",
            "E4009",
            "unaligned volatile accesses",
        ),
        (
            "__asm__(\".text\");\nint same(int x) { return x; }",
            "E4009",
            "file-scope assembly",
        ),
        (
            "void use(void **p) { __asm__ goto(\"\" :::: out); out: *p = 0; }",
            "E4009",
            "asm goto",
        ),
    ];
    for (source, code, subject) in cases {
        assert_refused(&[], source, code, subject);
    }
}

/// A record that LP64D passes in floating-point registers, a record of
/// integers, a union with a floating member, a pointer to a record and a
/// binary128 value are inside M3.
#[test]
fn records_with_floating_members_and_long_double_are_admitted() {
    for source in [
        "struct mix { double d; long l; };\nlong take(struct mix m) { return m.l; }",
        "struct pair { float a, b; };\nstruct pair make(float x) { struct pair p = { x, x }; return p; }",
        "struct ints { long a, b, c; };\nstruct ints make(long x) { struct ints r = { x, x, x }; return r; }",
        "struct mix { double d; long l; };\nlong take(struct mix *m) { return m->l; }",
        "union num { double d; long l; };\nlong take(union num n) { return n.l; }",
        "struct three { float a, b, c; };\nlong take(struct three t) { return (long)sizeof t; }",
        "double _Complex twice(double _Complex z) { return z + z; }",
        "long double same(long double x) { return x; }",
        "long double scaled(long double x) { return x * 2.0L + (long double)(int)x; }",
    ] {
        assert!(compile(&[], source).status.success(), "{source}");
    }
}

/// Thread-local storage is general dynamic in every link mode.
#[test]
fn thread_local_storage_is_admitted_as_general_dynamic() {
    let text = assembly(
        &[],
        "_Thread_local int t = 3;\nint get(void) { return t; }\nint *where(void) { return &t; }\n",
    );
    assert!(text.contains(".section .tdata,\"awT\",%progbits"), "{text}");
    assert!(text.contains("%tls_gd_pcrel_hi(t)"), "{text}");
    assert!(text.contains("    call __tls_get_addr\n"), "{text}");
}

/// A half in memory converts with libgcc's helpers, NaN-boxed in a
/// floating-point register; a half in a parameter or a call stays refused.
#[test]
fn half_precision_memory_and_conversions_are_admitted() {
    let text = assembly(
        &[],
        "void f(const _Float16 *h, float *s, double *d, _Float16 *o, int i) {\n\
         s[0] = h[0]; d[0] = h[1]; o[0] = (_Float16)s[1]; o[1] = (_Float16)d[1]; o[2] = (_Float16)i; }\n",
    );
    for line in [
        "    call __extendhfsf2\n",
        "    call __truncsfhf2\n",
        "    call __truncdfhf2\n",
        "    fmv.w.x fa0, ",
    ] {
        assert!(text.contains(line), "{line:?} in\n{text}");
    }
}

/// An `asm` with general-register, immediate and memory operands, and with
/// the memory clobber, is emitted with its operands replaced.
#[test]
fn inline_assembly_with_operands_is_admitted_and_rendered() {
    let text = assembly(
        &[],
        "long f(long a, long b, long *p) { long r;\n\
         __asm__ volatile(\"add %0, %1, %2 # 100%%\\n\\tsd %0, %3\" : \"=&r\"(r) : \"r\"(a), \"r\"(b), \"m\"(*p) : \"memory\");\n\
         return r; }\n",
    );
    assert!(text.contains("# 100%\n"), "{text}");
    assert!(text.contains("0("), "a memory operand is 0(reg): {text}");
    assert!(!text.contains("%0") && !text.contains("%1"), "{text}");
}

/// A constructor or a destructor is an entry of `.init_array` or
/// `.fini_array`, with its priority; the default priority is 65535.
#[test]
fn constructors_and_destructors_are_admitted_as_array_entries() {
    let text = assembly(
        &[],
        "static void up(void) __attribute__((constructor(101)));\n\
         static void plain(void) __attribute__((constructor));\n\
         static void down(void) __attribute__((destructor(102)));\n\
         static void up(void) {}\nstatic void plain(void) {}\nstatic void down(void) {}\n",
    );
    for line in [
        ".section .init_array.00101,\"aw\",%init_array\n.p2align 3\n.quad up\n",
        ".section .init_array.65535,\"aw\",%init_array\n.p2align 3\n.quad plain\n",
        ".section .fini_array.00102,\"aw\",%fini_array\n.p2align 3\n.quad down\n",
    ] {
        assert!(text.contains(line), "{line:?} in\n{text}");
    }
}

const BUFFER: &str = "int pick(int i) { char buf[16]; buf[i & 15] = (char)i; return buf[3]; }\n";

#[test]
fn the_stack_protector_is_admitted_and_patchable_entries_are_refused_by_name() {
    let text = assembly(&["-fstack-protector-strong"], BUFFER);
    assert!(text.contains("%got_pcrel_hi(__stack_chk_guard)"), "{text}");
    assert!(text.contains("    call __stack_chk_fail\n"), "{text}");
    let text = assembly(&["-fno-stack-protector"], BUFFER);
    assert!(!text.contains("__stack_chk"), "{text}");
    assert_refused(
        &["-fpatchable-function-entry=2"],
        "int same(int x) { return x; }\n",
        "E4009",
        "patchable function entry",
    );
}

#[test]
fn options_outside_the_scope_are_refused_by_name() {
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
            stderr.contains(&format!("`{option}`"))
                && stderr.contains("which RISC-V64 does not emit"),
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
        "static __attribute__((used)) long double _Complex product(long double _Complex a, long double _Complex b) { return a * b; }\n",
        "E4009",
        "complex long double multiplication and division",
    );
}
