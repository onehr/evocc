//! GNU vector forms of the front end that GCC 14 admits and EvoCC refused (M6c).
//! A Linux target runs each program under GCC 14 and EvoCC at -O0 and -O2 and
//! compares the printed bytes. Darwin runs on the host against Apple clang.
//!
//! * 2a: a shift by a scalar count of any integer type (both oracles admit it).
//! * 2b: the result of a comparison in an initializer, an assignment, an argument,
//!   a return, a compound assignment and a binary operator. GCC 14 gives it an
//!   opaque vector type; Apple clang converts any two vectors of one size.
//! * 2c: the address of a vector element (GCC 14 admits it, Apple clang refuses).
//! * 2d: `++` and `--` on a vector (GCC 14 admits them, Apple clang refuses).
//! * 2e: a non-constant scalar with the lane width and the other signedness (GCC 14
//!   admits it, Apple clang refuses).

mod four_targets;
use four_targets::{directory, evocc_assembly, expect_agreement, run, Target};
use std::fmt::Write as _;
use std::process::Command;

const SHIFT_COUNTS: &str = include_str!("fixtures/vector_shift_counts.c");
const SCALAR_SIGNEDNESS: &str = include_str!("fixtures/vector_scalar_signedness.c");
const ELEMENT_ADDRESS: &str = include_str!("fixtures/vector_element_address.c");
const INCREMENT: &str = include_str!("fixtures/vector_increment.c");

fn runs(label: &str, target: Target, source: &str, lines: usize) {
    let outcomes = run(label, &[target], &["-O0", "-O2"], &|_| source.to_owned());
    for outcome in &outcomes {
        assert_eq!(
            outcome.oracle.lines().count(),
            lines + 1,
            "{:?}: {}",
            outcome.target,
            outcome.oracle
        );
    }
    expect_agreement(&outcomes);
}

/// EvoCC refuses `source` on `target` with `code`, and Apple clang refuses it
/// too: the refusal follows the oracle of Darwin.
fn refused_like_apple_clang(label: &str, source: &str, code: &str) {
    let work = directory(label);
    let path = work.join("clang.c");
    std::fs::write(&path, source).unwrap();
    let clang = Command::new("clang")
        .args(["-arch", "arm64", "-fsyntax-only", "-w"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(!clang.status.success(), "Apple clang admits {label}");
    for level in ["-O0", "-O2"] {
        let error = evocc_assembly(&work, Target::Aarch64Darwin, level, source, "darwin")
            .expect_err(&format!("{label} {level}: Darwin admits the form"));
        assert!(error.contains(code), "{label} {level}: {error}");
    }
    std::fs::remove_dir_all(work).unwrap();
}

macro_rules! on_targets {
    ($module:ident, $source:expr, $lines:expr, $($name:ident: $target:expr),+ $(,)?) => {
        mod $module {
            use super::*;
            $(#[test]
            fn $name() {
                runs(concat!("vfe-", stringify!($module), "-", stringify!($name)), $target, $source, $lines);
            })+
        }
    };
}

on_targets!(shift_counts, SHIFT_COUNTS, 11,
    aarch64_linux: Target::Aarch64Linux, riscv64: Target::Riscv64, x86_64: Target::X86_64,
    aarch64_darwin: Target::Aarch64Darwin);
on_targets!(scalar_signedness, SCALAR_SIGNEDNESS, 5,
    aarch64_linux: Target::Aarch64Linux, riscv64: Target::Riscv64, x86_64: Target::X86_64);
on_targets!(element_address, ELEMENT_ADDRESS, 12,
    aarch64_linux: Target::Aarch64Linux, riscv64: Target::Riscv64, x86_64: Target::X86_64);
on_targets!(increment, INCREMENT, 12,
    aarch64_linux: Target::Aarch64Linux, riscv64: Target::Riscv64, x86_64: Target::X86_64);

/// Apple clang refuses these three forms, so Darwin keeps E2102.
#[test]
fn darwin_keeps_e2102_for_the_forms_that_apple_clang_refuses() {
    refused_like_apple_clang("vfe-address", ELEMENT_ADDRESS, "E2102");
    refused_like_apple_clang("vfe-increment", INCREMENT, "E2102");
    refused_like_apple_clang("vfe-signedness", SCALAR_SIGNEDNESS, "E2102");
}

/// A scalar wider than the lane stays refused on every target (F2.c).
#[test]
fn a_scalar_wider_than_the_lane_is_refused_on_every_target() {
    let source = "typedef int v4si __attribute__((vector_size(16)));\n\
                  v4si f(v4si a, long n) { return a + n; }\n";
    let work = directory("vfe-wider");
    for target in Target::ALL {
        let error = evocc_assembly(&work, target, "-O0", source, "wider")
            .expect_err(&format!("{target:?} admits a wider scalar"));
        assert!(error.contains("E2102"), "{target:?}: {error}");
    }
    std::fs::remove_dir_all(work).unwrap();
}

// ---- 2b: the result of a comparison -------------------------------------

struct Vt {
    name: &'static str,
    lane: &'static str,
    bytes: usize,
    float: bool,
}

const fn vt(name: &'static str, lane: &'static str, bytes: usize) -> Vt {
    Vt {
        name,
        lane,
        bytes,
        float: false,
    }
}

const fn fl(name: &'static str, lane: &'static str, bytes: usize) -> Vt {
    Vt {
        name,
        lane,
        bytes,
        float: true,
    }
}

const TYPES: [Vt; 16] = [
    vt("v16qi", "signed char", 16),
    vt("v16qu", "unsigned char", 16),
    vt("v8hi", "short", 16),
    vt("v8hu", "unsigned short", 16),
    vt("v4si", "int", 16),
    vt("v4su", "unsigned", 16),
    vt("v2di", "long long", 16),
    vt("v2du", "unsigned long long", 16),
    vt("v2dl", "long", 16),
    vt("v2dul", "unsigned long", 16),
    fl("v4sf", "float", 16),
    fl("v2df", "double", 16),
    vt("v2si", "int", 8),
    vt("v2su", "unsigned", 8),
    vt("v8qi", "signed char", 8),
    vt("v4hi", "short", 8),
];

fn find(name: &str) -> &'static Vt {
    TYPES.iter().find(|t| t.name == name).unwrap()
}

/// Pairs (comparison operand type, destination type) in the contexts that
/// both GCC 14 and Apple clang admit: the destination has the size of the mask.
const ASSIGNMENT_PAIRS: &[(&str, &[&str])] = &[
    (
        "v4si",
        &["v4si", "v4su", "v2di", "v8hi", "v16qi", "v4sf", "v2df"],
    ),
    ("v4su", &["v4si", "v4su", "v2dl", "v8hu"]),
    ("v4sf", &["v4si", "v4su", "v4sf", "v2du"]),
    (
        "v2di",
        &[
            "v2di", "v2dl", "v2du", "v2dul", "v4si", "v8hi", "v2df", "v4sf",
        ],
    ),
    ("v2dl", &["v2dl", "v2di", "v2du"]),
    ("v2df", &["v2dl", "v2di", "v2du", "v4si", "v4sf"]),
    ("v16qi", &["v16qi", "v16qu", "v8hi", "v4si", "v2di"]),
    ("v8hi", &["v8hi", "v8hu", "v4si", "v16qu"]),
    ("v2si", &["v2si", "v2su", "v8qi", "v4hi"]),
];

/// Pairs for the operators `+=`, `^=`, `+` and `&`: the destination has the
/// lane count of the mask and integer lanes of its width, so GCC 14 admits them.
const OPERATOR_PAIRS: &[(&str, &[&str])] = &[
    ("v4si", &["v4si", "v4su"]),
    ("v4su", &["v4si", "v4su"]),
    ("v4sf", &["v4si", "v4su"]),
    ("v2di", &["v2di", "v2dl", "v2du", "v2dul"]),
    ("v2dl", &["v2dl", "v2di", "v2du"]),
    ("v2df", &["v2dl", "v2di", "v2du"]),
    ("v16qi", &["v16qi", "v16qu"]),
    ("v8hi", &["v8hi", "v8hu"]),
    ("v2si", &["v2si", "v2su"]),
];

/// Pairs for the operators on Darwin only: other lane counts of integer lanes.
/// GCC 14 refuses them.
const DARWIN_OPERATOR_PAIRS: &[(&str, &[&str])] = &[
    ("v4si", &["v2di", "v8hi", "v16qi"]),
    ("v2di", &["v4si", "v8hi"]),
    ("v16qi", &["v8hi", "v4si"]),
];

fn comparison_program(target: Target) -> String {
    let mut out = String::from(
        "#include <stdio.h>\n#include <string.h>\n\
         static unsigned long long fnv(const void *p, unsigned n) {\n\
           const unsigned char *b = p; unsigned long long h = 14695981039346656037ull;\n\
           for (unsigned i = 0; i < n; i++) h = (h ^ b[i]) * 1099511628211ull;\n\
           return h;\n}\n\
         static void fill(void *p, unsigned n, int seed, int floats, int width) {\n\
           unsigned char *b = p;\n\
           for (unsigned i = 0; i < n; i++) b[i] = 0;\n\
           for (unsigned lane = 0; lane < n / width; lane++) {\n\
             int v = (lane * 7 + seed) % 5 == 0 ? 0 : (int)((lane + seed) % 4) - 1;\n\
             if (floats && width == 4) { float f = (float)v; memcpy(b + lane * width, &f, 4); }\n\
             else if (floats) { double f = (double)v; memcpy(b + lane * width, &f, 8); }\n\
             else { long long w = v; memcpy(b + lane * width, &w, width); }\n\
           }\n}\n",
    );
    for t in &TYPES {
        writeln!(
            out,
            "typedef {} {} __attribute__((vector_size({})));",
            t.lane, t.name, t.bytes
        )
        .unwrap();
    }
    let mut calls = String::new();
    let mut emit = |out: &mut String, s: &Vt, t: &Vt, context: &str, body: &str, uses_t: bool| {
        let name = format!("f_{}_{}_{}", s.name, t.name, context);
        let params = if uses_t {
            format!("{} a, {} b, {} t", s.name, s.name, t.name)
        } else {
            format!("{} a, {} b", s.name, s.name)
        };
        writeln!(
            out,
            "__attribute__((noinline)) {} {name}({params}) {{ {body} }}",
            t.name
        )
        .unwrap();
        let extra = if uses_t { ", t" } else { "" };
        writeln!(
            calls,
            "  {{ {sn} a, b; {tn} t; fill(&a, sizeof a, 1, {sf}, {sw}); fill(&b, sizeof b, 2, {sf}, {sw}); fill(&t, sizeof t, 3, {tf}, {tw});\n    {tn} r = {name}(a, b{extra}); printf(\"{name} %016llx\\n\", fnv(&r, sizeof r)); }}",
            sn = s.name,
            tn = t.name,
            sf = u8::from(s.float),
            sw = lane_width(s),
            tf = u8::from(t.float),
            tw = lane_width(t),
        )
        .unwrap();
    };
    for (source, targets) in ASSIGNMENT_PAIRS {
        let s = find(source);
        for destination in *targets {
            let t = find(destination);
            // The argument form needs a function that takes the destination type.
            writeln!(
                out,
                "__attribute__((noinline)) {} take_{}_{}({} x) {{ return x; }}",
                t.name, s.name, t.name, t.name
            )
            .unwrap();
            emit(
                &mut out,
                s,
                t,
                "init",
                &format!("{} t = a == b; return t;", t.name),
                false,
            );
            emit(&mut out, s, t, "assign", "t = a == b; return t;", true);
            emit(
                &mut out,
                s,
                t,
                "argument",
                &format!("return take_{}_{}(a == b);", s.name, t.name),
                false,
            );
            emit(&mut out, s, t, "return", "return a == b;", false);
        }
    }
    let mut operators: Vec<(&str, &[&str])> = OPERATOR_PAIRS.to_vec();
    if target == Target::Aarch64Darwin {
        operators.extend_from_slice(DARWIN_OPERATOR_PAIRS);
    }
    for (source, targets) in operators {
        let s = find(source);
        for destination in targets {
            let t = find(destination);
            emit(&mut out, s, t, "add_assign", "t += a == b; return t;", true);
            emit(&mut out, s, t, "xor_assign", "t ^= a == b; return t;", true);
            emit(&mut out, s, t, "binary_left", "return t + (a == b);", true);
            emit(&mut out, s, t, "binary_right", "return (a == b) + t;", true);
            emit(&mut out, s, t, "and_left", "return t & (a == b);", true);
        }
    }
    // A comparison keeps its opaque type through `~`, unary `-` and a binary
    // operator whose first operand is opaque.
    for (name, expression) in [
        ("not", "~(a == b)"),
        ("negate", "-(a == b)"),
        ("both", "(a == b) & (b == a)"),
        ("mixed", "(a == b) ^ (a < b)"),
        ("comma", "(0, a == b)"),
    ] {
        let (s, t) = (find("v4si"), find("v8hi"));
        emit(
            &mut out,
            s,
            t,
            &format!("shape_{name}"),
            &format!("{} r = {expression}; return r;", t.name),
            false,
        );
    }
    out.push_str("int main(void) {\n");
    out.push_str(&calls);
    out.push_str("  return 0;\n}\n");
    out
}

fn lane_width(t: &Vt) -> usize {
    match t.lane {
        "signed char" | "unsigned char" => 1,
        "short" | "unsigned short" => 2,
        "int" | "unsigned" | "float" => 4,
        _ => 8,
    }
}

fn comparison_lines(target: Target) -> usize {
    comparison_program(target)
        .lines()
        .filter(|line| line.contains("printf(\"f_"))
        .count()
}

macro_rules! comparison_tests {
    ($($name:ident: $target:expr),+ $(,)?) => {
        mod comparison_results {
            use super::*;
            $(#[test]
            fn $name() {
                let target = $target;
                let source = comparison_program(target);
                runs(concat!("vfe-comparison-", stringify!($name)), target, &source, comparison_lines(target));
            })+
        }
    };
}

comparison_tests!(
    aarch64_linux: Target::Aarch64Linux, riscv64: Target::Riscv64, x86_64: Target::X86_64,
    aarch64_darwin: Target::Aarch64Darwin);

/// What GCC 14 refuses stays refused on the Linux targets.
#[test]
fn the_linux_targets_keep_the_refusals_of_gcc_14() {
    let header = "typedef int v4si __attribute__((vector_size(16)));\n\
                  typedef short v8hi __attribute__((vector_size(16)));\n\
                  typedef long long v2di __attribute__((vector_size(16)));\n\
                  typedef long v2dl __attribute__((vector_size(16)));\n\
                  typedef float v4sf __attribute__((vector_size(16)));\n";
    let refused: [(&str, &str); 6] = [
        ("v8hi f(v4si x) { v8hi t = x; return t; }", "E2202"),
        (
            "v2di f(v4si a, v4si b, v2di t) { t += a == b; return t; }",
            "E2102",
        ),
        (
            "v4sf f(v4si a, v4si b, v4sf t) { t += a == b; return t; }",
            "E2102",
        ),
        (
            "v8hi f(v4si a, v4si b, v4si x) { v8hi t = x & (a == b); return t; }",
            "E2202",
        ),
        ("v2di f(v2di a, v2dl b) { return a + b; }", "E2102"),
        ("v4si f(v4si a, v4sf b) { return a + b; }", "E2102"),
    ];
    let work = directory("vfe-linux-refusals");
    for target in Target::LINUX {
        for (index, (body, code)) in refused.iter().enumerate() {
            let source = format!("{header}{body}\n");
            let error = evocc_assembly(&work, target, "-O0", &source, &format!("r{index}"))
                .expect_err(&format!("{target:?} admits {body}"));
            assert!(error.contains(code), "{target:?} {body}: {error}");
        }
    }
    std::fs::remove_dir_all(work).unwrap();
}
