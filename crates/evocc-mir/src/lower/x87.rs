//! The operations on an x87 value (EvoIR 3.13.7). An `f80` lives in a
//! `simd128` register as its 80 bits, with zeros above them. Every operation
//! is a machine form with the kind `X87`; the x87 stack is the business of the
//! emitter, which leaves it empty between two forms. A 128-bit integer
//! converts through libgcc's `__floattixf`, `__floatuntixf`, `__fixxfti` and
//! `__fixunsxfti`, which take and return an `f80` as the SysV ABI does: in
//! memory, and in `%st(0)`.

use super::*;
use crate::generic::abi::ArgumentPlacement;
use evocc_evoir::FloatingOp::*;
use evocc_types::FloatKind;

fn mov_imm(lowerer: &mut Lowerer, insts: &mut Vec<MInst>, imm: u64) -> VReg {
    let dst = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::MovImm { dst, imm });
    dst
}

/// `fp.from_bits.f80` of two halves.
fn pack(lowerer: &mut Lowerer, insts: &mut Vec<MInst>, halves: [VReg; 2]) -> VReg {
    let dst = lowerer.fresh(RegClass::Simd128);
    insts.push(MInst::Floating {
        strict: false,
        integer_bits: 0,
        dst,
        op: FromBits,
        kind: FloatKind::X87,
        args: halves.to_vec(),
    });
    dst
}

/// `fp.to_bits.f80`: the significand, then the sign and the exponent.
fn unpack(lowerer: &mut Lowerer, insts: &mut Vec<MInst>, value: VReg) -> [VReg; 2] {
    [64, 16].map(|integer_bits| {
        let dst = lowerer.fresh(RegClass::Gpr64);
        insts.push(MInst::Floating {
            strict: false,
            integer_bits,
            dst,
            op: ToBits,
            kind: FloatKind::X87,
            args: vec![value],
        });
        dst
    })
}

/// The call of a libgcc helper that takes an `f80` in memory.
pub(crate) fn call(
    insts: &mut Vec<MInst>,
    (symbol, strict): (&str, bool),
    (args, results): (Vec<VReg>, Vec<VReg>),
    memory: &[usize],
) {
    if !memory.is_empty() {
        insts.push(MInst::ArgPlacement {
            arguments: memory
                .iter()
                .map(|argument| ArgumentPlacement::Stack {
                    argument: *argument,
                    align: 16,
                })
                .collect(),
        });
    }
    insts.push(MInst::Bl {
        symbol: symbol.to_owned(),
        args,
        results,
        fp_mode: Some(if strict {
            crate::FpCallMode::Strict
        } else {
            crate::FpCallMode::Fixed
        }),
        returns_twice: false,
    });
}

/// A conversion between an `f80` and a 128-bit integer.
fn lower_wide(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    operation: &evocc_evoir::FloatingInst,
    strict: bool,
) -> Result<(), String> {
    let (op, result) = (operation.op, &operation.result);
    insts.push(MInst::FpEnvCheck { strict });
    if matches!(op, FromSigned | FromUnsigned) {
        let symbol = if op == FromSigned {
            "__floattixf"
        } else {
            "__floatuntixf"
        };
        let args = lowerer.registers(&operation.arguments[0])?;
        let results = call_results(lowerer, std::slice::from_ref(result))?;
        call(insts, (symbol, strict), (args, results), &[]);
        return Ok(());
    }
    // The helper is called with a value in its domain only. Outside the domain
    // the raw conversion is zero, and a strict one raises INVALID.
    let signed = op == ToSigned;
    let input = lowerer.reg(&operation.arguments[0])?;
    let defined = lowerer.fresh(RegClass::Gpr32);
    insts.push(MInst::Floating {
        strict: false,
        integer_bits: 0,
        dst: defined,
        op: ToIntDefined { width: 128, signed },
        kind: FloatKind::X87,
        args: vec![input],
    });
    if strict {
        let flags = lowerer.fresh(RegClass::Flags);
        insts.push(MInst::CmpImm {
            dst: flags,
            lhs: defined,
            imm: 0,
            width: Width::W,
        });
        let invalid = lowerer.fresh(RegClass::Gpr32);
        insts.push(MInst::Cset {
            dst: invalid,
            flags,
            cond: Cond::Eq,
        });
        // The indefinite where the input is out of the domain, zero elsewhere,
        // converts with a strict form that raises INVALID for it.
        let halves = [0xc000_0000_0000_0000, 0xffff]
            .map(|imm| mov_imm(lowerer, insts, imm))
            .map(|half| floating_select_zero(lowerer, insts, half, invalid));
        let nan = pack(lowerer, insts, halves);
        let ignored = lowerer.fresh(RegClass::Gpr64);
        insts.push(MInst::Floating {
            strict: true,
            integer_bits: 64,
            dst: ignored,
            op: ToSigned,
            kind: FloatKind::X87,
            args: vec![nan],
        });
    }
    let halves = unpack(lowerer, insts, input)
        .map(|half| floating_select_zero(lowerer, insts, half, defined));
    let selected = pack(lowerer, insts, halves);
    let symbol = if signed { "__fixxfti" } else { "__fixunsxfti" };
    let results = call_results(lowerer, std::slice::from_ref(result))?;
    call(insts, (symbol, strict), (vec![selected], results), &[0]);
    Ok(())
}

/// Lower one floating operation that has an `f80` operand or result. A
/// conversion between an `f80` and a half calls a libgcc helper.
pub(super) fn lower_operation(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    operation: &evocc_evoir::FloatingInst,
    strict: bool,
) -> Result<(), String> {
    let half = |value: &Value| evocc_evoir::is_half_type(&value.ty);
    if operation.arguments.iter().any(half) || half(&operation.result) {
        return crate::isa::x86_64::half::lower_conversion(lowerer, insts, operation, strict);
    }
    lower(lowerer, insts, operation, strict)
}

/// Lower one floating operation on an `f80`.
pub(super) fn lower(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    operation: &evocc_evoir::FloatingInst,
    strict: bool,
) -> Result<(), String> {
    let (op, result) = (operation.op, &operation.result);
    let first = operation.arguments.first();
    if let Constant(bits) = op {
        let halves = [bits as u64, (bits >> 64) as u64].map(|imm| mov_imm(lowerer, insts, imm));
        let value = pack(lowerer, insts, halves);
        lowerer.bind(result, value);
        return Ok(());
    }
    match (op, first) {
        (ToBits, Some(value)) => {
            let [low, high] = unpack(lowerer, insts, lowerer.reg(value)?);
            lowerer.bind_pair(result, low, high);
            return Ok(());
        }
        (FromBits, Some(value)) => {
            let halves = lowerer.registers(value)?;
            let packed = pack(lowerer, insts, [halves[0], halves[1]]);
            lowerer.bind(result, packed);
            return Ok(());
        }
        (Fma | ComplexMul { .. } | ComplexDiv { .. }, _) => {
            return Err("an x87 value has no fused multiply-add and no inline complex form".into());
        }
        (FromSigned | FromUnsigned, Some(value)) if is_pair(&value.ty) => {
            return lower_wide(lowerer, insts, operation, strict);
        }
        (ToSigned | ToUnsigned, _) if is_pair(&result.ty) => {
            return lower_wide(lowerer, insts, operation, strict);
        }
        _ => {}
    }
    // The format of the operand, except that an integer converts to the format
    // of the result.
    let kind = match op {
        FromSigned | FromUnsigned => FloatKind::X87,
        _ => first
            .and_then(|value| evocc_evoir::floating_kind(&value.ty))
            .ok_or("no x87 operand")?,
    };
    let mut args = operation
        .arguments
        .iter()
        .map(|value| lowerer.reg(value))
        .collect::<Result<Vec<_>, _>>()?;
    if matches!(op, FromSigned | FromUnsigned) {
        let width = width_of(args[0].class);
        let bits = significant_bits(&operation.arguments[0].ty);
        args[0] = if op == FromSigned {
            lowerer.sign_extend(insts, args[0], bits, width)
        } else {
            lowerer.zero_extend(insts, args[0], bits, width)
        };
    }
    let class = class_of(&result.ty).map_err(|(code, _)| code.to_owned())?;
    let mut dst = lowerer.fresh(class);
    insts.push(MInst::Floating {
        strict,
        integer_bits: if strict && matches!(op, ToSigned | ToUnsigned) {
            significant_bits(&result.ty)
        } else {
            0
        },
        dst,
        op,
        kind,
        args: args.clone(),
    });
    if matches!(op, ToSigned | ToUnsigned) {
        let bits = significant_bits(&result.ty);
        if bits < class.bit_width().unwrap_or(64) && !strict {
            let defined = lowerer.fresh(RegClass::Gpr32);
            insts.push(MInst::Floating {
                strict: false,
                integer_bits: 0,
                dst: defined,
                op: ToIntDefined {
                    width: bits,
                    signed: op == ToSigned,
                },
                kind,
                args,
            });
            dst = floating_select_zero(lowerer, insts, dst, defined);
            dst = lowerer.zero_extend(insts, dst, bits, width_of(class));
        }
        if strict && bits < class.bit_width().unwrap_or(64) {
            dst = lowerer.zero_extend(insts, dst, bits, width_of(class));
        }
    }
    lowerer.bind(result, dst);
    Ok(())
}
