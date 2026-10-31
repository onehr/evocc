//! The scalar floating-point forms of M3 (`docs/design/riscv64-linux.md`,
//! Section 3.10).
//!
//! An F or D instruction rounds by `frm`. The fixed profile admits only
//! round-to-nearest-even, and a strict operation admits the four modes of C;
//! `guard` stops anything else before the first instruction that depends on
//! it. A binary32 value stays NaN-boxed in its 64-bit register: every
//! instruction here writes the box, and a move copies the whole register.
//! A conversion to an integer is the total operation of EvoIR, so it checks
//! the range itself and yields zero where the instruction would saturate.
//!
//! The raw instructions raise flags in both profiles, as they must. A
//! non-strict operation promises nothing about them.

use evocc_evoir::FloatingOp;
use evocc_types::{floating::FloatBits, FloatKind};

use super::constants::materialize;
use super::emit::{zero_upper, Body, Regs};
use crate::{MInst, RegClass};

/// The `E3064` reason that a rejected rounding mode leaves in `t0`.
const ENVIRONMENT_TRAP: u64 = 3064;

/// The instruction suffix of a format: `s` for binary32, `d` for binary64.
fn suffix(kind: FloatKind) -> &'static str {
    if kind == FloatKind::F32 {
        "s"
    } else {
        "d"
    }
}

/// Stop with `E3064` unless `frm` is one that the profile admits. `t0` is
/// the only register written.
pub(super) fn guard(body: &mut Body, strict: bool) {
    let admitted = body.local();
    body.op("csrr t0, frm");
    if strict {
        body.op("sltiu t0, t0, 4");
        body.op(format_args!("bnez t0, {admitted}"));
    } else {
        body.op(format_args!("beqz t0, {admitted}"));
    }
    materialize(body, "t0", ENVIRONMENT_TRAP);
    body.op("ebreak");
    body.label(&admitted);
}

pub(super) fn emit(body: &mut Body, inst: &MInst, regs: &Regs<'_>) {
    let MInst::Floating {
        dst,
        op,
        kind,
        args,
        strict,
        integer_bits,
    } = inst
    else {
        unreachable!("the floating emitter receives only floating instructions")
    };
    use FloatingOp::*;
    let d = regs.of(*dst);
    let a: Vec<&str> = args.iter().map(|arg| regs.of(*arg)).collect();
    let f = suffix(*kind);
    match *op {
        Add | Sub | Mul | Div => body.op(format_args!(
            "f{}.{f} {d}, {}, {}",
            op.mnemonic(),
            a[0],
            a[1]
        )),
        Fma => body.op(format_args!("fmadd.{f} {d}, {}, {}, {}", a[0], a[1], a[2])),
        Neg => body.op(format_args!("fneg.{f} {d}, {}", a[0])),
        // `kind` is the format of the operand.
        Convert if *kind == FloatKind::F32 => body.op(format_args!("fcvt.d.s {d}, {}", a[0])),
        Convert => body.op(format_args!("fcvt.s.d {d}, {}", a[0])),
        FromSigned | FromUnsigned => {
            let word = args[0].class == RegClass::Gpr32;
            let source = match (word, *op == FromSigned) {
                (true, true) => "w",
                (true, false) => "wu",
                (false, true) => "l",
                (false, false) => "lu",
            };
            body.op(format_args!("fcvt.{f}.{source} {d}, {}", a[0]));
        }
        ToBits if *kind == FloatKind::F32 => {
            body.op(format_args!("fmv.x.w {d}, {}", a[0]));
            if d != "zero" {
                zero_upper(body, d);
            }
        }
        ToBits => body.op(format_args!("fmv.x.d {d}, {}", a[0])),
        FromBits if *kind == FloatKind::F32 => body.op(format_args!("fmv.w.x {d}, {}", a[0])),
        FromBits => body.op(format_args!("fmv.d.x {d}, {}", a[0])),
        Oeq => body.op(format_args!("feq.{f} {d}, {}, {}", a[0], a[1])),
        Une => {
            body.op(format_args!("feq.{f} {d}, {}, {}", a[0], a[1]));
            body.op(format_args!("xori {d}, {d}, 1"));
        }
        Olt | Ole | Ogt | Oge => ordered(body, *op, f, d, [a[0], a[1]]),
        QuietOlt | QuietOle | QuietOgt | QuietOge if *strict => {
            // `flt` and `fle` raise INVALID for a quiet NaN. The saved flags
            // come back, and `feq` raises INVALID for a signaling NaN alone.
            body.op("csrr t0, fflags");
            ordered(body, *op, f, d, [a[0], a[1]]);
            body.op("csrw fflags, t0");
            body.op(format_args!("feq.{f} zero, {}, {}", a[0], a[1]));
        }
        QuietOlt | QuietOle | QuietOgt | QuietOge => ordered(body, *op, f, d, [a[0], a[1]]),
        ToIntDefined { width, signed } => {
            defined(body, *kind, a[0], width, signed);
            if d != "zero" {
                body.op(format_args!("mv {d}, t0"));
            }
        }
        ToSigned | ToUnsigned => {
            let class = dst.class;
            let width = if *integer_bits == 0 {
                class.bit_width().unwrap_or(64)
            } else {
                *integer_bits
            };
            to_integer(
                body,
                (d, class),
                *kind,
                a[0],
                (*op == ToSigned, width, *strict),
            );
        }
        Constant(_) | ComplexMul { .. } | ComplexDiv { .. } => {
            unreachable!("RISC-V64 refuses {op:?} before emission")
        }
    }
}

/// `d := a < b`, `a <= b`, `a > b` or `a >= b`; `flt` and `fle` raise INVALID
/// for any NaN.
fn ordered(body: &mut Body, op: FloatingOp, f: &str, d: &str, [a, b]: [&str; 2]) {
    use FloatingOp::*;
    let (mnemonic, x, y) = match op {
        Olt | QuietOlt => ("flt", a, b),
        Ole | QuietOle => ("fle", a, b),
        Ogt | QuietOgt => ("flt", b, a),
        _ => ("fle", b, a),
    };
    body.op(format_args!("{mnemonic}.{f} {d}, {x}, {y}"));
}

/// The bit pattern of `x` in `ft10`, by way of `t1`.
fn load_constant(body: &mut Body, kind: FloatKind, bits: FloatBits) {
    materialize(body, "t1", bits.bits() as u64);
    let move_in = if kind == FloatKind::F32 {
        "fmv.w.x"
    } else {
        "fmv.d.x"
    };
    body.op(format_args!("{move_in} ft10, t1"));
}

/// `t0 := 1` when truncating `a` toward zero gives an integer of `width`
/// bits, and zero otherwise, without raising a flag: a NaN is classified
/// before any comparison sees it. Writes `t0`, `t1` and `ft10`.
fn defined(body: &mut Body, kind: FloatKind, a: &str, width: u16, signed: bool) {
    let f = suffix(kind);
    let upper_exponent = width - u16::from(signed);
    let upper = FloatBits::parse(kind, &format!("0x1p{upper_exponent}")).unwrap();
    // Truncation reaches x when lower < x < upper; below the point where a
    // float has a fraction bit the bound -2^k - 1 is not a float, and x >=
    // -2^k says the same.
    let precision = if kind == FloatKind::F32 { 24 } else { 53 };
    let (lower, strict) = if !signed {
        (FloatBits::from_signed(kind, -1), true)
    } else if upper_exponent < precision {
        (
            FloatBits::from_signed(kind, -(1_i128 << upper_exponent) - 1),
            true,
        )
    } else {
        (upper.negated(), false)
    };
    let invalid = body.local();
    let done = body.local();
    body.op(format_args!("fclass.{f} t0, {a}"));
    body.op("andi t0, t0, 0x300");
    body.op(format_args!("bnez t0, {invalid}"));
    load_constant(body, kind, upper);
    body.op(format_args!("flt.{f} t0, {a}, ft10"));
    body.op(format_args!("beqz t0, {done}"));
    load_constant(body, kind, lower);
    let compare = if strict { "flt" } else { "fle" };
    body.op(format_args!("{compare}.{f} t0, ft10, {a}"));
    body.op(format_args!("j {done}"));
    body.label(&invalid);
    body.op("mv t0, zero");
    body.label(&done);
}

/// The total conversion of EvoIR: the truncated integer where it has `width`
/// bits, and zero where it has not. A strict conversion raises INVALID for
/// the second case by dividing zero by zero, and the first case raises
/// INEXACT itself. Writes `t0`, `t1` and `ft10`.
fn to_integer(
    body: &mut Body,
    (d, class): (&str, RegClass),
    kind: FloatKind,
    a: &str,
    (signed, width, strict): (bool, u16, bool),
) {
    let f = suffix(kind);
    if d == "zero" && !strict {
        return;
    }
    defined(body, kind, a, width, signed);
    let invalid = body.local();
    let done = body.local();
    let target = match (class == RegClass::Gpr32, signed) {
        (true, true) => "w",
        (true, false) => "wu",
        (false, true) => "l",
        (false, false) => "lu",
    };
    body.op(format_args!("beqz t0, {invalid}"));
    body.op(format_args!("fcvt.{target}.{f} t1, {a}, rtz"));
    body.op(format_args!("j {done}"));
    body.label(&invalid);
    if strict {
        body.op("fmv.d.x ft10, zero");
        body.op("fdiv.d ft10, ft10, ft10");
    }
    body.op("mv t1, zero");
    body.label(&done);
    if d != "zero" {
        body.op(format_args!("mv {d}, t1"));
        if class == RegClass::Gpr32 {
            zero_upper(body, d);
        }
    }
}
