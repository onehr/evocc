//! The M1 expansion of each EvoMIR instruction (`docs/design/riscv64-linux.md`,
//! Section 4.8). An expansion writes its destination last, so that any alias
//! between the destination and an operand reads the operand intact, and it
//! writes no register outside its row's scratch in `targets/riscv64/expansions`.

use super::constants::{fits_i12, materialize};
use super::emit::{memory_access, zero_upper, Body, FrameFacts, Regs};
use super::memory;
use crate::{BinOp, ExtOp, MInst, RegClass, UnaryOp, WideMul, Width};

pub(super) fn emit_inst(body: &mut Body, inst: &MInst, regs: &Regs<'_>, frame: &FrameFacts) {
    match inst {
        MInst::Mov { dst, src } if dst.class.is_simd() => {
            // The whole register moves, so a binary32 value keeps its box.
            let (d, s) = (regs.of(*dst), regs.of(*src));
            if d != s && d != "ft10" {
                body.op(format_args!("fmv.d {d}, {s}"));
            }
        }
        MInst::Mov { dst, src } => {
            let (d, s) = (regs.of(*dst), regs.of(*src));
            if d != "zero" && dst.class == RegClass::Gpr32 && src.class != RegClass::Gpr32 {
                zero_upper_from(body, d, s);
            } else if d != "zero" && d != s {
                body.op(format_args!("mv {d}, {s}"));
            }
        }
        // The lowering fills a value that nothing reads with zero.
        MInst::MovImm { dst, imm: 0 } if dst.class.is_simd() => {
            let d = regs.of(*dst);
            if d != "ft10" {
                body.op(format_args!("fmv.d.x {d}, zero"));
            }
        }
        MInst::MovImm { dst, imm } => {
            let d = regs.of(*dst);
            if d != "zero" {
                let mask = Width::for_class(dst.class).map_or(u64::MAX, Width::mask);
                materialize(body, d, imm & mask);
            }
        }
        MInst::Load { .. }
        | MInst::Store { .. }
        | MInst::Adrp { .. }
        | MInst::IndirectResult
        | MInst::AddPageOff { .. }
        | MInst::Adr { .. }
        | MInst::Ldp { .. }
        | MInst::Stp { .. }
        | MInst::MemCopy { .. }
        | MInst::StackAlloc { .. }
        | MInst::StackRelease { .. }
        | MInst::FrameAddress { .. } => memory::emit(body, inst, regs, frame),
        MInst::Atomic { .. } | MInst::AtomicRmw { .. } | MInst::Asm(_) => {
            super::atomics::emit(body, inst, regs);
        }
        MInst::Binary {
            op,
            dst,
            lhs,
            rhs,
            width,
        } => binary(
            body,
            *op,
            [regs.of(*dst), regs.of(*lhs), regs.of(*rhs)],
            *width,
        ),
        MInst::BinaryImm {
            op,
            dst,
            lhs,
            imm,
            width,
        } => binary_imm(body, *op, [regs.of(*dst), regs.of(*lhs)], *imm, *width),
        MInst::WideMultiply { .. } | MInst::Msub { .. } | MInst::Madd { .. } => {
            multiply(body, inst, regs);
        }
        MInst::Unary {
            op,
            dst,
            src,
            width,
        } => {
            let d = regs.of(*dst);
            if d != "zero" {
                unary(body, *op, d, regs.of(*src), *width);
            }
        }
        MInst::Extend { op, dst, src } => {
            let d = regs.of(*dst);
            if d != "zero" {
                extend(body, *op, (d, dst.class), (regs.of(*src), src.class));
            }
        }
        MInst::Bfx {
            signed,
            dst,
            src,
            lsb,
            bits,
            width,
        } => {
            let d = regs.of(*dst);
            if d != "zero" {
                bit_field(body, *signed, [d, regs.of(*src)], (*lsb, *bits), *width);
            }
        }
        MInst::FlagBinary { .. }
        | MInst::CarryBinary { .. }
        | MInst::AddCarryFlags { .. }
        | MInst::SubCarryFlags { .. }
        | MInst::TstImm { .. }
        | MInst::Cmp { .. }
        | MInst::CmpImm { .. }
        | MInst::Cset { .. }
        | MInst::Csel { .. } => super::flags::emit_flags(body, inst, regs),
        MInst::Floating { .. } => super::floating::emit(body, inst, regs),
        MInst::Vector { .. } => super::vector::emit(body, inst, regs),
        // The environment check stands in front of the first instruction
        // that needs it (`floating::guard`).
        MInst::FpEnvCheck { .. } => {}
        MInst::Bl { symbol, .. } => body.call(symbol),
        MInst::Blr { target, .. } => body.op(format_args!("jalr ra, 0({})", regs.of(*target))),
        // The prologue saves the argument registers.
        MInst::VaSaveArea { .. } => {}
        MInst::SpillStore { .. }
        | MInst::SpillReload { .. }
        | MInst::IncomingArg { .. }
        | MInst::OutgoingArg { .. }
        | MInst::FrameSlot { .. } => frame_form(body, inst, regs, frame),
        other => unreachable!("RISC-V64 refuses {other:?} before emission"),
    }
}

/// The multiplications: a wide product, or a product added to or subtracted
/// from a third operand modulo the width.
fn multiply(body: &mut Body, inst: &MInst, regs: &Regs<'_>) {
    match inst {
        MInst::WideMultiply { op, dst, lhs, rhs } => {
            let (d, a, b) = (regs.of(*dst), regs.of(*lhs), regs.of(*rhs));
            match op {
                WideMul::Smull => {
                    body.op(format_args!("addiw t0, {a}, 0"));
                    body.op(format_args!("addiw t1, {b}, 0"));
                    body.op(format_args!("mul {d}, t0, t1"));
                }
                WideMul::Smulh => body.op(format_args!("mulh {d}, {a}, {b}")),
                WideMul::Umulh => body.op(format_args!("mulhu {d}, {a}, {b}")),
            }
        }
        MInst::Msub {
            dst,
            n,
            m,
            a,
            width,
        }
        | MInst::Madd {
            dst,
            n,
            m,
            a,
            width,
        } => {
            let word = *width == Width::W;
            let (d, n, m, a) = (regs.of(*dst), regs.of(*n), regs.of(*m), regs.of(*a));
            let combine = match (inst, word) {
                (MInst::Msub { .. }, false) => "sub",
                (MInst::Msub { .. }, true) => "subw",
                (_, false) => "add",
                (_, true) => "addw",
            };
            body.op(format_args!(
                "{} t0, {n}, {m}",
                if word { "mulw" } else { "mul" }
            ));
            body.op(format_args!("{combine} {d}, {a}, t0"));
            if word {
                zero_upper(body, d);
            }
        }
        _ => unreachable!("{inst:?} is no multiplication"),
    }
}

/// The forms that address the frame or the argument areas.
fn frame_form(body: &mut Body, inst: &MInst, regs: &Regs<'_>, frame: &FrameFacts) {
    match inst {
        MInst::SpillStore { src, slot } => {
            let op = if src.class.is_simd() { "fsd" } else { "sd" };
            frame.access(body, op, regs.of(*src), frame.layout.spills[slot]);
        }
        MInst::SpillReload { dst, slot } => {
            let op = if dst.class.is_simd() { "fld" } else { "ld" };
            frame.access(body, op, regs.of(*dst), frame.layout.spills[slot]);
        }
        MInst::IncomingArg { dst, slot } => {
            let op = if dst.class == RegClass::Gpr32 {
                "lwu"
            } else {
                "ld"
            };
            let offset = super::abi::LINUX.incoming_argument_offset(*slot) + frame.bias();
            memory_access(body, op, regs.of(*dst), "s0", offset as i64);
        }
        MInst::OutgoingArg { src, slot } => {
            let offset = super::abi::LINUX.outgoing_argument_offset(*slot);
            memory_access(body, "sd", regs.of(*src), "sp", offset as i64);
        }
        MInst::FrameSlot { dst, origin, .. } => {
            let d = regs.of(*dst);
            if d != "zero" {
                frame.address(body, d, frame.layout.slots[origin]);
            }
        }
        _ => unreachable!("{inst:?} addresses no frame"),
    }
}

/// The zero divisor yields zero (EvoMIR Section 4); RV64 yields all ones.
fn division(body: &mut Body, op: &str, [d, a, b]: [&str; 3], word: bool) {
    let skip = body.local();
    body.op(format_args!("{op} t0, {a}, {b}"));
    body.op(format_args!("bnez {b}, {skip}"));
    body.op("mv t0, zero");
    body.label(&skip);
    body.op(format_args!("mv {d}, t0"));
    if word {
        zero_upper(body, d);
    }
}

fn binary(body: &mut Body, op: BinOp, [d, a, b]: [&str; 3], width: Width) {
    let word = width == Width::W;
    let (x, w) = match op {
        // Zero upper halves stay zero.
        BinOp::And => return body.op(format_args!("and {d}, {a}, {b}")),
        BinOp::Orr => return body.op(format_args!("or {d}, {a}, {b}")),
        BinOp::Eor => return body.op(format_args!("xor {d}, {a}, {b}")),
        BinOp::SDiv => return division(body, if word { "divw" } else { "div" }, [d, a, b], word),
        BinOp::UDiv => return division(body, if word { "divuw" } else { "divu" }, [d, a, b], word),
        BinOp::Add => ("add", "addw"),
        BinOp::Sub => ("sub", "subw"),
        BinOp::Mul => ("mul", "mulw"),
        // RV64 masks a shift count to 6 bits and the W forms to 5, as EvoMIR.
        BinOp::Lsl => ("sll", "sllw"),
        BinOp::Lsr => ("srl", "srlw"),
        BinOp::Asr => ("sra", "sraw"),
    };
    body.op(format_args!("{} {d}, {a}, {b}", if word { w } else { x }));
    if word {
        zero_upper(body, d);
    }
}

/// A register form against an immediate. An immediate outside the 12-bit
/// field is written into `t0` whole; none is truncated.
fn binary_imm(body: &mut Body, op: BinOp, [d, a]: [&str; 2], imm: u64, width: Width) {
    let word = width == Width::W;
    let imm = imm & width.mask();
    let shift = imm & u64::from(width.bits() - 1);
    let (form, register) = match (op, word) {
        (BinOp::Lsl, false) => return body.op(format_args!("slli {d}, {a}, {shift}")),
        (BinOp::Lsr, false) => return body.op(format_args!("srli {d}, {a}, {shift}")),
        (BinOp::Asr, false) => return body.op(format_args!("srai {d}, {a}, {shift}")),
        (BinOp::Lsl, true) => ("slliw", None),
        (BinOp::Lsr, true) => ("srliw", None),
        (BinOp::Asr, true) => ("sraiw", None),
        (BinOp::Add | BinOp::Sub, _) => {
            // The addend modulo 2^width, as a signed immediate.
            let addend = if op == BinOp::Sub {
                imm.wrapping_neg()
            } else {
                imm
            };
            let addend = if word {
                i64::from(addend as u32 as i32)
            } else {
                addend as i64
            };
            if fits_i12(addend) {
                body.op(format_args!(
                    "{} {d}, {a}, {addend}",
                    if word { "addiw" } else { "addi" }
                ));
                if word {
                    zero_upper(body, d);
                }
                return;
            }
            let register = match (op, word) {
                (BinOp::Add, false) => "add",
                (BinOp::Add, true) => "addw",
                (_, false) => "sub",
                (_, true) => "subw",
            };
            ("", Some(register))
        }
        (BinOp::And | BinOp::Orr | BinOp::Eor, _) => {
            let (immediate, register) = match op {
                BinOp::And => ("andi", "and"),
                BinOp::Orr => ("ori", "or"),
                _ => ("xori", "xor"),
            };
            // A W immediate from 2048 up sign-extends to ones in the upper
            // half; `andi` then keeps a zero upper half, the others need it
            // cleared again.
            let signed = if word {
                i64::from(imm as u32 as i32)
            } else {
                imm as i64
            };
            if fits_i12(signed) {
                body.op(format_args!("{immediate} {d}, {a}, {signed}"));
                if word && signed < 0 && op != BinOp::And {
                    zero_upper(body, d);
                }
                return;
            }
            ("", Some(register))
        }
        (BinOp::Mul, _) => ("", Some(if word { "mulw" } else { "mul" })),
        (BinOp::SDiv | BinOp::UDiv, _) if imm == 0 => {
            return body.op(format_args!("mv {d}, zero"));
        }
        (BinOp::SDiv, _) => ("", Some(if word { "divw" } else { "div" })),
        (BinOp::UDiv, _) => ("", Some(if word { "divuw" } else { "divu" })),
    };
    match register {
        // Only the W shifts remain; they sign-extend their result.
        None => {
            body.op(format_args!("{form} {d}, {a}, {shift}"));
            zero_upper(body, d);
        }
        Some(register) => {
            materialize(body, "t0", imm);
            body.op(format_args!("{register} {d}, {a}, t0"));
            if word && !matches!(op, BinOp::And | BinOp::Orr | BinOp::Eor) {
                zero_upper(body, d);
            }
        }
    }
}

/// Swap the `shift`-bit groups that `mask` selects, in `t0`, with `t1` and
/// `d` as temporaries.
fn swap(body: &mut Body, d: &str, shift: u32, mask: u64) {
    materialize(body, "t1", mask);
    body.op(format_args!("srli {d}, t0, {shift}"));
    body.op(format_args!("and {d}, {d}, t1"));
    body.op("and t0, t0, t1");
    body.op(format_args!("slli t0, t0, {shift}"));
    body.op(format_args!("or t0, t0, {d}"));
}

/// The bit-counting and reversal forms without Zbb. A W operand is moved to
/// the upper half of `t0` first, so that the 64-bit procedure yields the W
/// result with a zero upper half.
fn unary(body: &mut Body, op: UnaryOp, d: &str, s: &str, width: Width) {
    let word = width == Width::W;
    if word && op != UnaryOp::Rev16 {
        body.op(format_args!("slli t0, {s}, 32"));
    } else {
        body.op(format_args!("mv t0, {s}"));
    }
    match op {
        UnaryOp::Clz => {
            body.op(format_args!("mv {d}, zero"));
            // Shift the operand left by each power of two whose upper bits
            // are zero, adding the power to the count.
            let first: u32 = if word { 16 } else { 32 };
            let mut step = first;
            while step >= 1 {
                body.op(format_args!("srli t1, t0, {}", 64 - step));
                body.op("seqz t1, t1");
                if step > 1 {
                    body.op(format_args!("slli t1, t1, {}", step.trailing_zeros()));
                }
                body.op(format_args!("add {d}, {d}, t1"));
                body.op("sll t0, t0, t1");
                step /= 2;
            }
            // Only a zero operand leaves zero after the last step.
            body.op("seqz t1, t0");
            body.op(format_args!("add {d}, {d}, t1"));
            return;
        }
        UnaryOp::Rbit => {
            swap(body, d, 1, 0x5555_5555_5555_5555);
            swap(body, d, 2, 0x3333_3333_3333_3333);
            swap(body, d, 4, 0x0f0f_0f0f_0f0f_0f0f);
            swap(body, d, 8, 0x00ff_00ff_00ff_00ff);
            swap(body, d, 16, 0x0000_ffff_0000_ffff);
        }
        UnaryOp::Rev => {
            swap(body, d, 8, 0x00ff_00ff_00ff_00ff);
            swap(body, d, 16, 0x0000_ffff_0000_ffff);
        }
        // Bytes swap inside each halfword; a zero upper half stays zero.
        UnaryOp::Rev16 => {
            swap(body, d, 8, 0x00ff_00ff_00ff_00ff);
            body.op(format_args!("mv {d}, t0"));
            return;
        }
    }
    body.op(format_args!("srli t1, t0, 32"));
    body.op("slli t0, t0, 32");
    body.op(format_args!("or {d}, t0, t1"));
}

fn extend(body: &mut Body, op: ExtOp, (d, class): (&str, RegClass), (s, from): (&str, RegClass)) {
    let word = class == RegClass::Gpr32;
    match op {
        ExtOp::Uxtb => body.op(format_args!("andi {d}, {s}, 255")),
        ExtOp::Uxth => {
            body.op(format_args!("slli {d}, {s}, 48"));
            body.op(format_args!("srli {d}, {d}, 48"));
        }
        ExtOp::Sxtw if word => {
            if from == RegClass::Gpr32 {
                if d != s {
                    body.op(format_args!("mv {d}, {s}"));
                }
            } else {
                zero_upper_from(body, d, s);
            }
        }
        ExtOp::Sxtw => body.op(format_args!("addiw {d}, {s}, 0")),
        ExtOp::Sxtb | ExtOp::Sxth => {
            let bits = op.source_bits();
            body.op(format_args!("slli {d}, {s}, {}", 64 - bits));
            if word {
                // The sign extension to 32 bits, shifted down with zeros.
                body.op(format_args!("srai {d}, {d}, {}", 32 - bits));
                body.op(format_args!("srli {d}, {d}, 32"));
            } else {
                body.op(format_args!("srai {d}, {d}, {}", 64 - bits));
            }
        }
    }
}

fn zero_upper_from(body: &mut Body, d: &str, s: &str) {
    body.op(format_args!("slli {d}, {s}, 32"));
    body.op(format_args!("srli {d}, {d}, 32"));
}

/// `bits` bits from `lsb` of the operand at `width`, extended by sign or by
/// zeros and masked to the width, as the EvoMIR interpreter computes it.
fn bit_field(
    body: &mut Body,
    signed: bool,
    [d, s]: [&str; 2],
    (lsb, bits): (u16, u16),
    width: Width,
) {
    let size = width.bits();
    if bits == 0 || lsb >= size {
        return body.op(format_args!("mv {d}, zero"));
    }
    let available = size - lsb;
    if bits > available {
        // The field ends at the top of the width: its sign bit is outside the
        // operand, so both extensions are the logical shift.
        return body.op(format_args!("srli {d}, {s}, {lsb}"));
    }
    body.op(format_args!("slli {d}, {s}, {}", 64 - lsb - bits));
    if signed {
        body.op(format_args!("srai {d}, {d}, {}", 64 - bits));
        if width == Width::W {
            zero_upper(body, d);
        }
    } else {
        body.op(format_args!("srli {d}, {d}, {}", 64 - bits));
    }
}
