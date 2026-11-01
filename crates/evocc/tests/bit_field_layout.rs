//! Bit-field layout on the four targets (EvoIR 10.1.3). Every value below is
//! what a reference compiler prints for the shape: Apple clang 21 for
//! `aarch64-apple-darwin`, and GCC 14 and Clang 19, which agree, for the three
//! Linux targets. Apple clang, x86-64 GCC and RISC-V GCC give one table. On
//! `aarch64-unknown-linux-gnu` alone, an unnamed bit-field raises the alignment
//! of its record.
//!
//! The call tests pass records across a call in both directions: records with
//! unnamed and zero-width bit-fields, records that are aligned, and HFAs. EvoCC
//! compiles the callee, which also calls back into the driver, and the
//! reference compiler builds the driver.
//!
//! The random tests run one fixed seed of `tools/record_differential.py`, 100
//! bit-field records and 100 call records on a target, against the primary
//! reference of that target: Apple clang on Darwin and GCC 14 on Linux.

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
const SHAPES: [Shape; 46] = [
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
    shape("a01", "struct { char m0 : 2; long long m3 : 30 __attribute__((aligned(4))); char m4; }", [(16, 8), (16, 8), (16, 8), (16, 8)], &[("m4", 8)]),
    shape("a02", "struct { char a; int b : 9 __attribute__((aligned(2))); char c; }", [(8, 4), (8, 4), (8, 4), (8, 4)], &[("c", 4)]),
    shape("a03", "struct { char a; short b : 3 __attribute__((aligned(1))); char c; }", [(4, 2), (4, 2), (4, 2), (4, 2)], &[("c", 2)]),
    shape("a04", "struct { char a; long long b : 3 __attribute__((aligned(2))); char c; }", [(8, 8), (8, 8), (8, 8), (8, 8)], &[("c", 3)]),
    shape("z01", "struct __attribute__((packed)) { int : 32; signed char m1; short : 0; }", [(6, 1), (6, 2), (6, 1), (6, 1)], &[("m1", 4)]),
    shape("z02", "struct __attribute__((packed)) { char a; int : 0; char b; }", [(5, 1), (8, 4), (5, 1), (5, 1)], &[("b", 4)]),
    shape("z03", "union __attribute__((packed)) { char a; int : 0; }", [(1, 1), (4, 4), (1, 1), (1, 1)], &[]),
    shape("z04", "union __attribute__((packed)) { char a; short : 0; }", [(1, 1), (2, 2), (1, 1), (1, 1)], &[]),
    shape("z05", "struct __attribute__((packed)) { char a; long long : 0; char b; }", [(9, 1), (16, 8), (9, 1), (9, 1)], &[("b", 8)]),
    shape("p01", "pack(4) struct { char a : 6; int b : 30; char c; }", [(8, 4), (8, 4), (8, 4), (8, 4)], &[("c", 5)]),
    shape("p02", "pack(8) struct { int f0 : 22 __attribute__((packed)); }", [(4, 4), (4, 4), (4, 4), (4, 4)], &[]),
    shape("p03", "pack(8) struct { char c; int f0 : 22 __attribute__((packed)); char d; }", [(8, 4), (8, 4), (8, 4), (8, 4)], &[("d", 4)]),
    shape("p04", "pack(1) union { int f : 17; }", [(3, 1), (3, 1), (3, 1), (3, 1)], &[]),
    shape("p05", "pack(1) struct { char c; short : 0 __attribute__((aligned(8))); char d; }", [(9, 1), (16, 8), (9, 1), (9, 1)], &[("d", 8)]),
    shape("p06", "pack(1) struct { char a : 6; unsigned char b : 7; char c; }", [(3, 1), (3, 1), (3, 1), (3, 1)], &[("c", 2)]),
    shape("p07", "pack(2) union { long long f : 33; }", [(6, 2), (6, 2), (6, 2), (6, 2)], &[]),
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

/// The typedef of a shape. A leading `pack(N) ` puts the record under
/// `#pragma pack(push, N)`.
fn typedef(shape: &Shape, name: &str) -> String {
    match shape
        .ty
        .strip_prefix("pack(")
        .and_then(|rest| rest.split_once(") "))
    {
        Some((n, ty)) => {
            format!("#pragma pack(push, {n})\ntypedef {ty} {name};\n#pragma pack(pop)\n")
        }
        None => format!("typedef {} {name};\n", shape.ty),
    }
}

/// The assertions of one shape on one target.
fn assertions(shape: &Shape, target: usize) -> String {
    let (size, align) = shape.layout[target];
    let id = shape.id;
    let mut text = format!(
        "{}_Static_assert(sizeof({id}_t) == {size} && _Alignof({id}_t) == {align}, \"{id}\");\n",
        typedef(shape, &format!("{id}_t"))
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
        "{}int main(void) {{ return {expression}; }}\n",
        typedef(shape, "T")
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

/// A typedef that raises the alignment of a scalar. GCC 14 and Clang 19 load
/// and store through a pointer to it on every target.
#[test]
fn a_typedef_that_raises_the_alignment_of_a_scalar_loads_and_stores_on_every_target() {
    let source = "typedef char tc16 __attribute__((aligned(16)));\n\
                  typedef short ts8 __attribute__((aligned(8)));\n\
                  typedef long long tl32 __attribute__((aligned(32)));\n\
                  struct R { tc16 c; ts8 s; tl32 l; };\n\
                  int load(tc16 *p, ts8 *q, tl32 *r) { return *p + *q + (int)*r; }\n\
                  void store(tc16 *p, ts8 *q, tl32 *r) { *p = 1; *q = 2; *r = 3; }\n\
                  int member(struct R *r) { r->c = 4; r->s += 5; return r->l; }\n\
                  int element(tc16 *p) { return p[3]; }\n";
    for triple in TRIPLES {
        let target = format!("--target={triple}");
        let output = run(&["--emit=asm", &target, "/dev/stdin"], source);
        assert!(
            output.status.success(),
            "{triple}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

fn abi_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/riscv64/abi")
}

/// The call tests. `bitfields` is the shared ABI shape of the RISC-V64 lane,
/// read from `tests/riscv64/abi`. `transport` holds the records below.
const BITFIELDS: &str = "bitfields";
const TRANSPORT: &str = "transport";

/// Records whose convention depends on a zero-width bit-field (an HFA or HVA
/// that skips it), on the alignment of the record itself (`Wide`, which travels
/// as a record of 8-byte members on AArch64 Linux, and `Mem16`, whose member
/// makes it travel at 16) and on the stack slot of an HFA (`Quad`, which Apple
/// clang places at an 8-byte slot) and on a packed record of long doubles
/// (`PkLd`, `PkLd2`), an HFA of binary128 members that GCC 14 and Clang 19 pass in
/// vector registers and place at an 8-byte stack slot, as for any packed record.
const TRANSPORT_H: &str = r#"#ifndef TRANSPORT_H
#define TRANSPORT_H
typedef struct { double d; int : 0; double e; } ZHfa;
typedef struct { float f; char : 0; } ZOne;
typedef union { float f; long long : 0; } ZUni;
typedef struct { char : 0; double d; } ZLead;
typedef struct __attribute__((aligned(16))) { short s; } Wide;
typedef union __attribute__((aligned(16))) { double d[4]; } Quad;
typedef struct { char c __attribute__((aligned(16))); float f; } Mem16;
typedef int v2si __attribute__((vector_size(8)));
typedef struct { v2si a; int : 0; } ZVec;
typedef struct __attribute__((packed)) { long double m; } PkLd;
typedef struct __attribute__((packed)) { long double m; long double n; } PkLd2;

#define DIFF(value, expected, bit) ((unsigned long)((value) != (expected)) << (bit))
#define LEAD 0x1111111111111111L
#define ODD 0x3333333333333333L
#define TAIL (-0x2222222222222222L)

#define MK_ZHfa { 1.5, -2.5 }
#define MK_ZOne { 1.25f }
#define MK_ZUni { 3.5f }
#define MK_ZLead { -7.75 }
#define MK_Wide { 1234 }
#define MK_Quad { { 1.5, 2.5, 3.5, 4.5 } }
#define MK_Mem16 { 'x', 6.25f }
#define MK_ZVec { { 11, 22 } }
#define MK_PkLd { 1.5L }
#define MK_PkLd2 { -2.25L, 7.5L }
#define CK_ZHfa(r, at) (DIFF((r).d, 1.5, at) | DIFF((r).e, -2.5, (at) + 1))
#define CK_ZOne(r, at) DIFF((r).f, 1.25f, at)
#define CK_ZUni(r, at) DIFF((r).f, 3.5f, at)
#define CK_ZLead(r, at) DIFF((r).d, -7.75, at)
#define CK_Wide(r, at) DIFF((r).s, 1234, at)
#define CK_Quad(r, at) \
    (DIFF((r).d[0], 1.5, at) | DIFF((r).d[1], 2.5, (at) + 1) | \
     DIFF((r).d[2], 3.5, (at) + 2) | DIFF((r).d[3], 4.5, (at) + 3))
#define CK_Mem16(r, at) (DIFF((r).c, 'x', at) | DIFF((r).f, 6.25f, (at) + 1))
#define CK_ZVec(r, at) (DIFF((r).a[0], 11, at) | DIFF((r).a[1], 22, (at) + 1))
#define CK_PkLd(r, at) DIFF((r).m, 1.5L, at)
#define CK_PkLd2(r, at) (DIFF((r).m, -2.25L, at) | DIFF((r).n, 7.5L, (at) + 1))

#define EACH(X, ...) \
    X(ZHfa, __VA_ARGS__) X(ZOne, __VA_ARGS__) X(ZUni, __VA_ARGS__) \
    X(ZLead, __VA_ARGS__) X(Wide, __VA_ARGS__) X(Quad, __VA_ARGS__) X(Mem16, __VA_ARGS__) \
    X(ZVec, __VA_ARGS__) X(PkLd, __VA_ARGS__) X(PkLd2, __VA_ARGS__)

/* reg_: after one integer. int_: after eight integers and one more on the
 * stack, so the record starts at the second stack slot. fp_: the same with
 * eight and one doubles. mix_: after seven integers and nine doubles, so the
 * last integer register is free and the stack holds one slot. */
#define DEFINE(T, P) \
    unsigned long P##reg_##T(long a, T r, long b) \
    { \
        return DIFF(a, LEAD, 0) | CK_##T(r, 1) | DIFF(b, TAIL, 63); \
    } \
    unsigned long P##int_##T(long a0, long a1, long a2, long a3, long a4, long a5, long a6, \
                             long a7, long odd, T r, long tail) \
    { \
        return DIFF(a0, LEAD, 0) | DIFF(a7, LEAD, 1) | DIFF(odd, ODD, 2) | CK_##T(r, 3) | \
               DIFF(tail, TAIL, 63); \
    } \
    unsigned long P##fp_##T(double d0, double d1, double d2, double d3, double d4, double d5, \
                            double d6, double d7, double odd, T r, long tail) \
    { \
        return DIFF(d0, 0.5, 0) | DIFF(d7, 7.5, 1) | DIFF(odd, 8.5, 2) | CK_##T(r, 3) | \
               DIFF(tail, TAIL, 63); \
    } \
    unsigned long P##mix_##T(long a0, long a1, long a2, long a3, long a4, long a5, long a6, \
                             double d0, double d1, double d2, double d3, double d4, double d5, \
                             double d6, double d7, double d8, T r, long tail) \
    { \
        return DIFF(a0, LEAD, 0) | DIFF(a6, LEAD, 1) | DIFF(d8, 8.5, 2) | CK_##T(r, 3) | \
               DIFF(tail, TAIL, 63); \
    } \
    T P##make_##T(void) \
    { \
        T r = MK_##T; \
        return r; \
    }

#define DECLARE(T, P) \
    unsigned long P##reg_##T(long, T, long); \
    unsigned long P##int_##T(long, long, long, long, long, long, long, long, long, T, long); \
    unsigned long P##fp_##T(double, double, double, double, double, double, double, double, \
                            double, T, long); \
    unsigned long P##mix_##T(long, long, long, long, long, long, long, double, double, double, \
                             double, double, double, double, double, double, T, long); \
    T P##make_##T(void);

/* C##T calls the functions that the other unit defines under the prefix D. */
#define CALL(T, C, D) \
    unsigned long C##T(void) \
    { \
        T r = MK_##T; \
        unsigned long diff = D##reg_##T(LEAD, r, TAIL) | \
                             D##int_##T(LEAD, 0, 0, 0, 0, 0, 0, LEAD, ODD, r, TAIL) | \
                             D##fp_##T(0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, r, TAIL) | \
                             D##mix_##T(LEAD, 0, 0, 0, 0, 0, LEAD, 0.5, 1.5, 2.5, 3.5, 4.5, 5.5, \
                                        6.5, 7.5, 8.5, r, TAIL); \
        T s = D##make_##T(); \
        return diff | CK_##T(s, 20); \
    }
#endif
"#;

const TRANSPORT_CALLEE: &str = r#"#include "transport.h"

EACH(DEFINE, tr_)
EACH(DECLARE, drv_)
EACH(CALL, back_, drv_)
"#;

const TRANSPORT_DRIVER: &str = r#"#include <stdio.h>

#include "transport.h"

EACH(DEFINE, drv_)
EACH(DECLARE, tr_)
EACH(CALL, own_, drv_)
EACH(CALL, fwd_, tr_)

#define DECLARE_BACK(T, unused) unsigned long back_##T(void);
EACH(DECLARE_BACK, 0)

static int failed;

static void report(const char *name, const char *side, unsigned long diff)
{
    if (diff == 0) {
        printf("transport.%s.%s ok\n", side, name);
    } else {
        printf("transport.%s.%s FAIL %#lx\n", side, name, diff);
        failed = 1;
    }
}

int main(void)
{
#define RUN(T, unused) \
    report(#T, "gcc-to-gcc", own_##T()); \
    report(#T, "gcc-to-evocc", fwd_##T()); \
    report(#T, "evocc-to-gcc", back_##T());
    EACH(RUN, 0)
    return failed;
}
"#;

const TRANSPORT_RECORDS: [&str; 10] = [
    "ZHfa", "ZOne", "ZUni", "ZLead", "Wide", "Quad", "Mem16", "ZVec", "PkLd", "PkLd2",
];

/// A fresh directory with the unit and the driver of the ABI shape `stem`. It
/// is removed unless the test panics.
struct Work(PathBuf);

impl Work {
    fn new(label: &str, stem: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "evocc-bit-field-layout-{label}-{stem}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        if stem == TRANSPORT {
            let expected: String = TRANSPORT_RECORDS
                .iter()
                .flat_map(|name| {
                    ["gcc-to-gcc", "gcc-to-evocc", "evocc-to-gcc"]
                        .map(|side| format!("transport.{side}.{name} ok\n"))
                })
                .collect();
            for (name, text) in [
                ("transport.h", TRANSPORT_H),
                ("transport_callee.c", TRANSPORT_CALLEE),
                ("transport_driver.c", TRANSPORT_DRIVER),
                ("transport.expected", expected.as_str()),
            ] {
                std::fs::write(path.join(name), text).unwrap();
            }
        } else {
            for name in [
                format!("{stem}.h"),
                format!("{stem}_callee.c"),
                format!("{stem}_driver.c"),
                format!("{stem}.expected"),
            ] {
                std::fs::copy(abi_directory().join(&name), path.join(&name)).unwrap();
            }
        }
        Self(path)
    }

    /// The assembly that EvoCC writes for the callee.
    fn callee(&self, triple: &str, stem: &str) {
        let output = evocc()
            .current_dir(&self.0)
            .args([
                "--emit=asm",
                "-nostdinc",
                &format!("--target={triple}"),
                &format!("{stem}_callee.c"),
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

    fn expected(&self, stem: &str) -> String {
        std::fs::read_to_string(self.0.join(format!("{stem}.expected"))).unwrap()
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
fn cross_calls_with_apple_clang(stem: &str) {
    let work = Work::new("darwin", stem);
    work.callee(TRIPLES[DARWIN], stem);
    let mut failures = Vec::new();
    for level in ["-O0", "-O2"] {
        let built = Command::new("clang")
            .current_dir(&work.0)
            .args([level, "-o", stem, &format!("{stem}_driver.c"), "callee.s"])
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "clang {level}: {}",
            String::from_utf8_lossy(&built.stderr)
        );
        let ran = Command::new(work.0.join(stem)).output().unwrap();
        let stdout = String::from_utf8_lossy(&ran.stdout).into_owned();
        if stdout != work.expected(stem) || ran.status.code() != Some(0) {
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

#[cfg(target_os = "macos")]
#[test]
fn unnamed_bit_field_records_cross_calls_with_apple_clang() {
    cross_calls_with_apple_clang(BITFIELDS);
}

#[cfg(target_os = "macos")]
#[test]
fn zero_width_and_aligned_records_cross_calls_with_apple_clang() {
    cross_calls_with_apple_clang(TRANSPORT);
}

const CONTAINER: &str = "/usr/local/bin/container";
const PROBE_IMAGE: &str = "evo-riscv64-probe:20261028";
const AMD64_IMAGE: &str = "evo-nexlab-amd64:sealed";

/// Why the Linux compilers of `image` cannot run on this host.
fn unavailable(image: &str) -> Option<String> {
    let listing = Command::new(CONTAINER).args(["image", "list"]).output();
    let Ok(listing) = listing else {
        return Some(format!("{CONTAINER} is absent"));
    };
    let (name, tag) = image.split_once(':').unwrap();
    let present = listing.status.success()
        && String::from_utf8_lossy(&listing.stdout)
            .lines()
            .any(|line| {
                let mut columns = line.split_whitespace();
                columns.next() == Some(name) && columns.next() == Some(tag)
            });
    (!present).then(|| format!("{image} is absent"))
}

/// GCC 14 and Clang 19 build the driver at -O0 and -O2 and assemble the EvoCC
/// callee, in the image whose native architecture is AArch64.
fn cross_calls_with_gcc_14_and_clang_19_on_aarch64_linux(stem: &str) {
    if let Some(reason) = unavailable(PROBE_IMAGE) {
        println!("skipped={reason}");
        return;
    }
    let work = Work::new("aarch64-linux", stem);
    work.callee(TRIPLES[AARCH64_LINUX], stem);
    std::fs::write(
        work.0.join("runner.sh"),
        format!(
            "#!/bin/sh\ncd /work || exit 2\n\
             for cc in gcc-14 clang-19; do for level in -O0 -O2; do\n\
             echo \"== $cc $level\"\n\
             $cc $level -o prog {stem}_driver.c callee.s 2>build.err || {{ head -c 400 build.err; continue; }}\n\
             ./prog; echo \"status $?\"\n\
             done; done\n"
        ),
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
    let expected = work.expected(stem);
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

#[test]
fn unnamed_bit_field_records_cross_calls_with_gcc_14_and_clang_19_on_aarch64_linux() {
    cross_calls_with_gcc_14_and_clang_19_on_aarch64_linux(BITFIELDS);
}

#[test]
fn zero_width_and_aligned_records_cross_calls_with_gcc_14_and_clang_19_on_aarch64_linux() {
    cross_calls_with_gcc_14_and_clang_19_on_aarch64_linux(TRANSPORT);
}

/// One fixed seed through `tools/record_differential.py`: 100 bit-field
/// records and 100 call records on `target`, against its primary reference.
/// The calls carry floating types and variadic calls on every target. On
/// x86-64 a `long double` is storage only, so the generator leaves it out.
fn random_records(target: usize) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let work = std::env::temp_dir().join(format!(
        "evocc-random-records-{}-{}",
        TRIPLES[target],
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&work);
    let output = Command::new("python3")
        .arg(root.join("tools/record_differential.py"))
        .args([
            "run",
            TRIPLES[target],
            "--evocc",
            env!("CARGO_BIN_EXE_evocc"),
        ])
        .arg("--work")
        .arg(&work)
        .args([
            "--seed",
            "20261101",
            "--layout-count",
            "100",
            "--abi-count",
            "100",
        ])
        .args(if target == X86_64 {
            vec!["--full", "--no-long-double"]
        } else {
            vec![]
        })
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}\nretained {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
        work.display()
    );
    let _ = std::fs::remove_dir_all(&work);
}

#[cfg(target_os = "macos")]
#[test]
fn random_records_agree_with_apple_clang() {
    random_records(DARWIN);
}

fn random_records_in(image: &str, target: usize) {
    if let Some(reason) = unavailable(image) {
        println!("skipped={reason}");
        return;
    }
    random_records(target);
}

#[test]
fn random_records_agree_with_gcc_14_on_aarch64_linux() {
    random_records_in(PROBE_IMAGE, AARCH64_LINUX);
}

#[test]
fn random_records_agree_with_gcc_14_on_riscv64_linux() {
    random_records_in(PROBE_IMAGE, RISCV64);
}

#[test]
fn random_records_agree_with_gcc_14_on_x86_64_linux() {
    random_records_in(AMD64_IMAGE, X86_64);
}
