//! Software NZCV (`docs/design/riscv64-linux.md`, Section 4.6).
//!
//! A flags value lives in `t2` as four bits: N in bit 3, Z in bit 2, C in
//! bit 1 and V in bit 0. Each producer computes all four exactly, as the
//! EvoMIR interpreter's `arithmetic_flags` does, with `t0` and `t1` as its only
//! temporaries; each consumer reads `t2`. A W operand has a zero upper half.

use super::constants::materialize;
use super::emit::{zero_upper, Body, Regs};
use crate::{CarryOp, Cond, FlagOp, MInst, Width};

pub(super) fn emit_flags(body: &mut Body, inst: &MInst, regs: &Regs<'_>) {
    match inst {
        MInst::Cmp {
            lhs, rhs, width, ..
        } => subtract(body, regs.of(*lhs), regs.of(*rhs), *width),
        MInst::CmpImm {
            lhs, imm, width, ..
        } => {
            materialize(body, "t1", imm & width.mask());
            subtract(body, regs.of(*lhs), "t1", *width);
        }
        MInst::FlagBinary {
            op,
            dst,
            lhs,
            rhs,
            width,
            ..
        } => {
            let (d, a, b) = (regs.of(*dst), regs.of(*lhs), regs.of(*rhs));
            let word = *width == Width::W;
            let form = match (op, word) {
                (FlagOp::Adds, false) => "add",
                (FlagOp::Adds, true) => "addw",
                (FlagOp::Subs, false) => "sub",
                (FlagOp::Subs, true) => "subw",
            };
            if *op == FlagOp::Adds {
                add(body, a, b, *width);
            } else {
                subtract(body, a, b, *width);
            }
            // The value is written after the flags, so that an operand the
            // destination aliases is read intact.
            if d != "zero" {
                body.op(format_args!("{form} {d}, {a}, {b}"));
                if word {
                    zero_upper(body, d);
                }
            }
        }
        MInst::TstImm {
            lhs, imm, width, ..
        } => {
            materialize(body, "t1", imm & width.mask());
            body.op(format_args!("and t0, {}, t1", regs.of(*lhs)));
            body.op("seqz t2, t0");
            body.op("slli t2, t2, 2");
            body.op(format_args!("srli t0, t0, {}", width.bits() - 1));
            body.op("slli t0, t0, 3");
            body.op("or t2, t2, t0");
        }
        MInst::AddCarryFlags {
            lhs, rhs, width, ..
        } => with_carry(body, regs.of(*lhs), regs.of(*rhs), *width, false),
        MInst::SubCarryFlags {
            lhs, rhs, width, ..
        } => with_carry(body, regs.of(*lhs), regs.of(*rhs), *width, true),
        MInst::CarryBinary {
            op,
            dst,
            lhs,
            rhs,
            width,
            ..
        } => {
            let (d, a, b) = (regs.of(*dst), regs.of(*lhs), regs.of(*rhs));
            body.op("srli t0, t2, 1");
            body.op("andi t0, t0, 1");
            if *op == CarryOp::Adc {
                body.op(format_args!("add t1, {a}, {b}"));
            } else {
                body.op(format_args!("not t1, {b}"));
                body.op(format_args!("add t1, {a}, t1"));
            }
            body.op(format_args!("add {d}, t1, t0"));
            if *width == Width::W {
                zero_upper(body, d);
            }
        }
        MInst::Cset { dst, cond, .. } => {
            let d = regs.of(*dst);
            if d != "zero" {
                condition_into(body, d, *cond);
            }
        }
        MInst::Csel {
            dst,
            lhs,
            rhs,
            cond,
            width,
            ..
        } => {
            let (d, a, b) = (regs.of(*dst), regs.of(*lhs), regs.of(*rhs));
            condition_into(body, "t1", *cond);
            body.op("neg t1, t1");
            body.op(format_args!("and t0, {a}, t1"));
            body.op("not t1, t1");
            body.op(format_args!("and t1, {b}, t1"));
            body.op(format_args!("or {d}, t0, t1"));
            let wide = |reg: crate::VReg| reg.class != crate::RegClass::Gpr32;
            if *width == Width::W && (wide(*lhs) || wide(*rhs)) {
                zero_upper(body, d);
            }
        }
        other => unreachable!("{other:?} is no flags form"),
    }
}

/// The flags of `a - b`: C is no borrow, and V is `(a <s b) xor N`.
fn subtract(body: &mut Body, a: &str, b: &str, width: Width) {
    let word = width == Width::W;
    body.op(format_args!("sltu t2, {a}, {b}"));
    body.op("xori t2, t2, 1");
    body.op("slli t2, t2, 1");
    body.op(format_args!("xor t0, {a}, {b}"));
    body.op("seqz t0, t0");
    body.op("slli t0, t0, 2");
    body.op("or t2, t2, t0");
    // `subw` sign-extends the W difference, so bit 63 is its sign either way.
    body.op(format_args!(
        "{} t0, {a}, {b}",
        if word { "subw" } else { "sub" }
    ));
    body.op("srli t0, t0, 63");
    body.op("slli t0, t0, 3");
    body.op("or t2, t2, t0");
    if word {
        body.op(format_args!("addiw t0, {a}, 0"));
        body.op(format_args!("addiw t1, {b}, 0"));
        body.op("slt t0, t0, t1");
    } else {
        body.op(format_args!("slt t0, {a}, {b}"));
    }
    body.op("srli t1, t2, 3");
    body.op("xor t0, t0, t1");
    body.op("or t2, t2, t0");
}

/// Z and N of the result in `t0`, at `width`, added to the flags in `t2`.
fn zero_and_negative(body: &mut Body, width: Width) {
    body.op("seqz t1, t0");
    body.op("slli t1, t1, 2");
    body.op("or t2, t2, t1");
    body.op(format_args!("srli t1, t0, {}", width.bits() - 1));
    body.op("slli t1, t1, 3");
    body.op("or t2, t2, t1");
}

/// The flags of `a + b`: C is the carry out, and V is `(r <s a) xor (b <s 0)`.
fn add(body: &mut Body, a: &str, b: &str, width: Width) {
    let word = width == Width::W;
    body.op(format_args!("add t0, {a}, {b}"));
    if word {
        zero_upper(body, "t0");
    }
    body.op(format_args!("sltu t2, t0, {a}"));
    body.op("slli t2, t2, 1");
    zero_and_negative(body, width);
    if word {
        body.op("addiw t0, t0, 0");
        body.op(format_args!("addiw t1, {a}, 0"));
        body.op("slt t0, t0, t1");
    } else {
        body.op(format_args!("slt t0, t0, {a}"));
    }
    body.op(format_args!("srli t1, {b}, {}", width.bits() - 1));
    body.op("xor t0, t0, t1");
    body.op("or t2, t2, t0");
}

/// The flags of `a + b + C` or `a + !b + C`, with C from the flags in `t2`.
/// A 64-bit carry is the carry of either stage; a W carry is bit 32 of the
/// whole sum.
fn with_carry(body: &mut Body, a: &str, b: &str, width: Width, subtract: bool) {
    let word = width == Width::W;
    body.op("srli t1, t2, 1");
    body.op("andi t1, t1, 1");
    // The addend: `b`, or its complement at the width.
    let addend = if subtract {
        body.op(format_args!("not t0, {b}"));
        if word {
            zero_upper(body, "t0");
        }
        "t0"
    } else {
        b
    };
    body.op(format_args!("add t0, {a}, {addend}"));
    if word {
        body.op("add t0, t0, t1");
        body.op("srli t2, t0, 32");
        zero_upper(body, "t0");
    } else {
        body.op(format_args!("sltu t2, t0, {a}"));
        body.op("add t0, t0, t1");
        body.op("sltu t1, t0, t1");
        body.op("or t2, t2, t1");
    }
    body.op("slli t2, t2, 1");
    zero_and_negative(body, width);
    // Overflow when the operands of the adder agree in sign and the result
    // does not: `a ^ b` for a subtraction is `!(a ^ !b)`.
    body.op(format_args!("xor t0, {a}, t0"));
    body.op(format_args!("xor t1, {a}, {b}"));
    if !subtract {
        body.op("not t1, t1");
    }
    body.op("and t0, t0, t1");
    body.op(format_args!("srli t0, t0, {}", width.bits() - 1));
    if word {
        body.op("andi t0, t0, 1");
    }
    body.op("or t2, t2, t0");
}

/// Write 1 into `d` when `cond` holds of the flags in `t2`, otherwise 0.
/// `t0` is the only other register written; `d` is neither `t0` nor `t2`.
pub(super) fn condition_into(body: &mut Body, d: &str, cond: Cond) {
    let negate = match cond {
        Cond::Eq | Cond::Ne => {
            body.op(format_args!("srli {d}, t2, 2"));
            body.op(format_args!("andi {d}, {d}, 1"));
            cond == Cond::Ne
        }
        Cond::Hs | Cond::Cs | Cond::Lo | Cond::Cc => {
            body.op(format_args!("srli {d}, t2, 1"));
            body.op(format_args!("andi {d}, {d}, 1"));
            matches!(cond, Cond::Lo | Cond::Cc)
        }
        Cond::Vs | Cond::Vc => {
            body.op(format_args!("andi {d}, t2, 1"));
            cond == Cond::Vc
        }
        Cond::Lt | Cond::Ge => {
            body.op(format_args!("srli {d}, t2, 3"));
            body.op(format_args!("xor {d}, {d}, t2"));
            body.op(format_args!("andi {d}, {d}, 1"));
            cond == Cond::Ge
        }
        // HI is C set and Z clear: the two bits are exactly 0b010.
        Cond::Hi | Cond::Ls => {
            body.op(format_args!("andi {d}, t2, 6"));
            body.op(format_args!("addi {d}, {d}, -2"));
            body.op(format_args!(
                "{} {d}, {d}",
                if cond == Cond::Hi { "seqz" } else { "snez" }
            ));
            false
        }
        // LE is Z set or N different from V.
        Cond::Le | Cond::Gt => {
            body.op("srli t0, t2, 3");
            body.op("xor t0, t0, t2");
            body.op("andi t0, t0, 1");
            body.op(format_args!("srli {d}, t2, 2"));
            body.op(format_args!("andi {d}, {d}, 1"));
            body.op(format_args!("or {d}, {d}, t0"));
            cond == Cond::Gt
        }
    };
    if negate {
        body.op(format_args!("xori {d}, {d}, 1"));
    }
}
