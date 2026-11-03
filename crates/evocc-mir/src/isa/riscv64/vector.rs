//! `vec.extract` for RISC-V64 (`spec/evomir.md` Section 2.7).
//!
//! RISC-V64 has no vector register in RV64GC. A vector of 1, 2 or 4 bytes
//! lives in a `gpr32` and one of 8 bytes in a `gpr64`; a vector of 16 bytes
//! is two `gpr64`, and lowering picks the word of the lane before this form.
//! The lane `i` of `lane_bits` bits is bits `i * lane_bits` up of the word,
//! so the form shifts the word right by that amount and keeps `lane_bits`
//! bits. An index outside the vector stops with `E3011` before the shift: the
//! reason is in `t0` for `ebreak`, as every trap of this target has it.
//! `vec.pack` and `vec.bitcast` need no form: lowering joins the lanes with
//! shifts and masks.

use super::constants::materialize;
use super::emit::{Body, Regs};
use crate::MInst;

/// The `E3011` reason that a lane index outside the vector leaves in `t0`.
const INDEX_TRAP: u64 = 3011;

pub(super) fn emit(body: &mut Body, inst: &MInst, regs: &Regs<'_>) {
    let MInst::Vector {
        dst,
        extract: true,
        lane_bits,
        bytes,
        args,
    } = inst
    else {
        unreachable!("RISC-V64 lowers a pack and a bitcast before emission: {inst:?}")
    };
    let (d, source, index) = (regs.of(*dst), regs.of(args[0]), regs.of(args[1]));
    let lanes = u64::from(*bytes) * 8 / u64::from(*lane_bits);
    let inside = body.local();
    materialize(body, "t0", lanes);
    body.op(format_args!("bltu {index}, t0, {inside}"));
    materialize(body, "t0", INDEX_TRAP);
    body.op("ebreak");
    body.label(&inside);
    body.op(format_args!(
        "slli t0, {index}, {}",
        lane_bits.trailing_zeros()
    ));
    body.op(format_args!("srl t0, {source}, t0"));
    match lane_bits {
        8 => body.op(format_args!("andi {d}, t0, 255")),
        16 | 32 => {
            let shift = 64 - lane_bits;
            body.op(format_args!("slli {d}, t0, {shift}"));
            body.op(format_args!("srli {d}, {d}, {shift}"));
        }
        _ => body.op(format_args!("mv {d}, t0")),
    }
}
