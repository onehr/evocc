//! The LP64D record marks the front end writes on RISC-V64 (EvoIR Section
//! 10.1.3). The expected pieces are the placements that GCC 14 and Clang 19
//! produce in `tests/riscv64/abi` and in the probe of
//! `docs/design/riscv64-linux.md`, Section 3.3.

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn compile(target: &str, source: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_evocc"))
        .env_remove("EVOCC_SYSROOT")
        .env_remove("EVOCC_AS")
        .env_remove("EVOCC_CC")
        .args(["--error-format=short", "--emit=evoir", "-nostdinc", target])
        .arg("/dev/stdin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(source.as_bytes());
    child.wait_with_output().unwrap()
}

/// The `byval` mark of the first parameter of `take`, with a record of the
/// given type, and the mark of the result of `make`.
fn marks(target: &str, declarations: &str, ty: &str) -> (String, String) {
    let source = format!(
        "{declarations}\nlong take({ty} r);\n{ty} make(void);\nlong use(void) {{ return take(make()); }}\n"
    );
    let output = compile(target, &source);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{ty}: {stderr}");
    let text = String::from_utf8(output.stdout).unwrap();
    let mark = |keyword: &str| {
        let start = text
            .lines()
            .find_map(|line| line.find(keyword).map(|at| &line[at..]))
            .unwrap_or_else(|| panic!("{ty}: no {keyword} in\n{text}"));
        start[..start.find(')').unwrap() + 1].to_owned()
    };
    (mark("byval("), mark("sret("))
}

const RISCV64: &str = "--target=riscv64-unknown-linux-gnu";

#[test]
fn records_that_flatten_to_a_float_carry_their_pieces() {
    for (declarations, ty, pieces) in [
        (
            "struct t { double d; long l; };",
            "struct t",
            "(16, 8, lp64d=f64@0+i64@8)",
        ),
        (
            "struct t { long l; double d; };",
            "struct t",
            "(16, 8, lp64d=i64@0+f64@8)",
        ),
        (
            "struct t { float a, b; };",
            "struct t",
            "(8, 4, lp64d=f32@0+f32@4)",
        ),
        (
            "struct t { float f[2]; };",
            "struct t",
            "(8, 4, lp64d=f32@0+f32@4)",
        ),
        ("struct t { double d; };", "struct t", "(8, 8, lp64d=f64@0)"),
        ("struct t { float f; };", "struct t", "(4, 4, lp64d=f32@0)"),
        (
            "struct t { float f; _Bool b; };",
            "struct t",
            "(8, 4, lp64d=f32@0+i8@4)",
        ),
        (
            "struct t { float f; unsigned char c; };",
            "struct t",
            "(8, 4, lp64d=f32@0+i8@4)",
        ),
        // A bit-field is an integer piece of its smallest unit, named or not.
        (
            "struct t { float f; int i : 5; };",
            "struct t",
            "(8, 4, lp64d=f32@0+i8@4)",
        ),
        (
            "struct t { float f; int : 3; };",
            "struct t",
            "(8, 4, lp64d=f32@0+i8@4)",
        ),
        (
            "struct t { double d; char : 4; };",
            "struct t",
            "(16, 8, lp64d=f64@0+i8@8)",
        ),
        // A zero-width bit-field is ignored, as GCC 10 and later do.
        (
            "struct t { float f; int : 0; int i; };",
            "struct t",
            "(8, 4, lp64d=f32@0+i32@4)",
        ),
        // A nested record and an array of records flatten in member order.
        (
            "struct t { struct { int a; } x; double d; };",
            "struct t",
            "(16, 8, lp64d=i32@0+f64@8)",
        ),
        (
            "struct t { float a[1]; double b[1]; };",
            "struct t",
            "(16, 8, lp64d=f32@0+f64@8)",
        ),
        (
            "struct p { float x, y; }; struct t { struct p q[1]; };",
            "struct t",
            "(8, 4, lp64d=f32@0+f32@4)",
        ),
        // A packed member keeps its unaligned offset.
        (
            "struct __attribute__((packed)) t { char c; double d; };",
            "struct t",
            "(9, 1, lp64d=i8@0+f64@1)",
        ),
        // A complex type opens the record or is the whole argument.
        ("", "double _Complex", "(16, 8, lp64d=f64@0+f64@8)"),
        ("", "float _Complex", "(8, 4, lp64d=f32@0+f32@4)"),
        (
            "struct t { double _Complex z; };",
            "struct t",
            "(16, 8, lp64d=f64@0+f64@8)",
        ),
        // An alignment attribute adds size, not pieces.
        (
            "struct __attribute__((aligned(32))) t { float f; int i; };",
            "struct t",
            "(32, 32, lp64d=f32@0+i32@4)",
        ),
    ] {
        let (byval, sret) = marks(RISCV64, declarations, ty);
        assert_eq!(byval, format!("byval{pieces}"), "{declarations} {ty}");
        assert_eq!(sret, format!("sret{pieces}"), "{declarations} {ty}");
    }
}

#[test]
fn records_that_do_not_flatten_to_a_float_carry_no_pieces() {
    for (declarations, ty, mark) in [
        // Three scalars, or a pointer, a union or a wider float: integer
        // registers.
        ("struct t { float f[3]; };", "struct t", "(12, 4)"),
        ("struct t { float f[2]; int i; };", "struct t", "(12, 4)"),
        ("struct t { char c[3]; double d; };", "struct t", "(16, 8)"),
        (
            "struct t { double d; int i : 5; int j : 7; };",
            "struct t",
            "(16, 8)",
        ),
        // An unnamed bit-field is a scalar too: three of them.
        (
            "struct t { float f; int : 3; float g; };",
            "struct t",
            "(12, 4)",
        ),
        ("struct t { void *p; double d; };", "struct t", "(16, 8)"),
        ("struct t { double d; void *p; };", "struct t", "(16, 8)"),
        ("union t { double d; long l; };", "union t", "(8, 8)"),
        (
            "struct t { union { double d; long l; } u; };",
            "struct t",
            "(8, 8)",
        ),
        ("struct t { long double q; };", "struct t", "(16, 16)"),
        ("struct t { float f; __int128 i; };", "struct t", "(32, 16)"),
        (
            "struct t { double d; long double q; };",
            "struct t",
            "(32, 16)",
        ),
        // A complex type that does not open the record.
        (
            "struct t { float f; float _Complex z; };",
            "struct t",
            "(12, 4)",
        ),
        // Only integers.
        ("struct t { long a, b; };", "struct t", "(16, 8)"),
        ("struct t { int a; char c; };", "struct t", "(8, 4)"),
    ] {
        let (byval, sret) = marks(RISCV64, declarations, ty);
        let (byval_expected, sret_expected) = (format!("byval{mark}"), format!("sret{mark}"));
        assert_eq!(byval, byval_expected, "{declarations} {ty}");
        assert_eq!(sret, sret_expected, "{declarations} {ty}");
    }
}

#[test]
fn an_anonymous_record_argument_has_no_pieces() {
    let source = "struct t { double d; long l; };\nlong sum(int n, ...);\nlong use(struct t r) { return sum(1, r); }\n";
    let output = compile(RISCV64, source);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("byval(16, 8)"), "{text}");
    assert!(text.contains("byval(16, 8, lp64d=f64@0+i64@8)"), "{text}");
    let anonymous = text
        .lines()
        .find(|line| line.contains("call @sum"))
        .unwrap();
    assert!(!anonymous.contains("lp64d"), "{anonymous}");
}

#[test]
fn records_with_shapes_the_compilers_do_not_agree_on_are_refused() {
    for source in [
        "struct t { double d[0]; double e; };\nlong take(struct t r);\nlong use(struct t r) { return take(r); }\n",
        "struct t { int z[0]; double e; long l; };\nlong take(struct t r);\nlong use(struct t r) { return take(r); }\n",
    ] {
        let output = compile(RISCV64, source);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{source}: {stderr}");
        assert!(
            stderr.contains("E3049") && stderr.contains("floating-call-interface"),
            "{source}: {stderr}"
        );
    }
}

#[test]
fn the_aarch64_marks_are_unchanged() {
    let source = "struct h { float a, b; };\nstruct m { double d; long l; };\nfloat take(struct h x, struct m y);\nfloat use(struct h x, struct m y) { return take(x, y); }\n";
    let output = compile("--target=aarch64-unknown-linux-gnu", source);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("byval(8, 4, hfa=2xf32)"), "{text}");
    assert!(text.contains("byval(16, 8)"), "{text}");
    assert!(!text.contains("lp64d"), "{text}");
}
