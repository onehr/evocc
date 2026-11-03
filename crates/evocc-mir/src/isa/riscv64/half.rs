//! Binary16 on RISC-V64 (EvoMIR Section 2.6). A half value is its 16 bits in
//! a `gpr32` register, and RV64GC has no instruction that converts it. A
//! conversion is a call of the libgcc helper that GCC 14 and Clang 19 call:
//! `__extendhfsf2`, `__truncsfhf2` or `__truncdfhf2`. A helper takes and
//! returns a half in a floating-point register, NaN-boxed as the RISC-V psABI
//! keeps a narrower value in a wider register: the 16 bits, and ones above
//! them. A conversion between a half and an integer of at most 32 bits goes
//! through binary64, which holds the integer exactly, so that it rounds once.

use evocc_evoir::{FloatingInst, FloatingOp};
use evocc_types::FloatKind;

use crate::lower::*;

/// The half in `bits`, as the NaN-boxed floating-point register that a helper
/// takes.
pub(crate) fn boxed(l: &mut Lowerer, out: &mut Vec<MInst>, bits: VReg) -> VReg {
    let low = l.zero_extend(out, bits, 16, Width::W);
    let ones = l.fresh(RegClass::Gpr32);
    out.push(MInst::MovImm {
        dst: ones,
        imm: 0xffff_0000,
    });
    let word = l.binary(out, BinOp::Orr, low, ones, Width::W);
    let dst = l.fresh(RegClass::Simd32);
    out.push(MInst::Floating {
        strict: false,
        integer_bits: 0,
        dst,
        op: FloatingOp::FromBits,
        kind: FloatKind::F32,
        args: vec![word],
    });
    dst
}

/// The half that a helper returned in a floating-point register: its bits in
/// a `gpr32` register, with the bits above them unspecified.
fn unboxed(l: &mut Lowerer, out: &mut Vec<MInst>, transport: VReg) -> VReg {
    let dst = l.fresh(RegClass::Gpr32);
    out.push(MInst::Floating {
        strict: false,
        integer_bits: 0,
        dst,
        op: FloatingOp::ToBits,
        kind: FloatKind::F32,
        args: vec![transport],
    });
    dst
}

/// One helper call with one argument and one result in floating-point
/// registers.
fn call(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    symbol: &str,
    argument: VReg,
    result: RegClass,
    strict: bool,
) -> VReg {
    let dst = l.fresh(result);
    out.push(MInst::FpEnvCheck { strict });
    out.push(MInst::Bl {
        symbol: symbol.into(),
        args: vec![argument],
        results: vec![dst],
        fp_mode: Some(if strict {
            crate::FpCallMode::Strict
        } else {
            crate::FpCallMode::Fixed
        }),
        returns_twice: false,
    });
    dst
}

/// The binary32 value of the half in `bits`.
fn extend(l: &mut Lowerer, out: &mut Vec<MInst>, bits: VReg, strict: bool) -> VReg {
    let transport = boxed(l, out, bits);
    call(l, out, "__extendhfsf2", transport, RegClass::Simd32, strict)
}

/// The half that rounds `value` once; `symbol` names the helper of its format.
fn narrow(l: &mut Lowerer, out: &mut Vec<MInst>, symbol: &str, value: VReg, strict: bool) -> VReg {
    let transport = call(l, out, symbol, value, RegClass::Simd32, strict);
    unboxed(l, out, transport)
}

/// Lower an operation with a binary16 side for the target being lowered. RISC-V64
/// has no half instruction, so a conversion to or from another format calls a
/// helper; the shared rules lower the rest.
pub(crate) fn lower_for_target(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    operation: &FloatingInst,
    strict: bool,
) -> Result<(), String> {
    let half = |ty: &EvoIRType| evocc_evoir::floating_kind(ty).filter(|kind| kind.is_half());
    let conversion = match operation.op {
        FloatingOp::Convert => half(&operation.arguments[0].ty) != half(&operation.result.ty),
        FloatingOp::FromSigned | FloatingOp::FromUnsigned => true,
        _ => false,
    };
    if conversion && matches!(l.abi, LoweringAbi::X86_64(_)) {
        crate::isa::x86_64::half::lower_conversion(l, out, operation, strict)
    } else if conversion && super::quad::in_general_registers() {
        lower_operation(l, out, operation, strict)
    } else {
        lower_half(l, out, operation, strict)
    }
}

/// Lower a conversion that has a binary16 side and no binary128 side.
fn lower_operation(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    operation: &FloatingInst,
    strict: bool,
) -> Result<(), String> {
    let source = &operation.arguments[0];
    let result = &operation.result;
    let kind = |ty: &EvoIRType| evocc_evoir::floating_kind(ty);
    let dst = match operation.op {
        FloatingOp::Convert => match (kind(&source.ty), kind(&result.ty)) {
            (Some(FloatKind::F16), Some(FloatKind::F32)) => {
                let bits = l.reg(source)?;
                extend(l, out, bits, strict)
            }
            (Some(FloatKind::F16), Some(FloatKind::F64)) => {
                let bits = l.reg(source)?;
                let single = extend(l, out, bits, strict);
                let dst = l.fresh(RegClass::Simd64);
                out.push(MInst::Floating {
                    strict,
                    integer_bits: 0,
                    dst,
                    op: FloatingOp::Convert,
                    kind: FloatKind::F32,
                    args: vec![single],
                });
                dst
            }
            (Some(FloatKind::F32), Some(FloatKind::F16)) => {
                let value = l.reg(source)?;
                narrow(l, out, "__truncsfhf2", value, strict)
            }
            (Some(FloatKind::F64), Some(FloatKind::F16)) => {
                let value = l.reg(source)?;
                narrow(l, out, "__truncdfhf2", value, strict)
            }
            _ => return Err("an unqualified half conversion".into()),
        },
        FloatingOp::FromSigned | FloatingOp::FromUnsigned => {
            let bits = significant_bits(&source.ty);
            let input = l.reg(source)?;
            let input = if operation.op == FloatingOp::FromSigned {
                l.sign_extend(out, input, bits, Width::W)
            } else {
                l.zero_extend(out, input, bits, Width::W)
            };
            let wide = l.fresh(RegClass::Simd64);
            out.push(MInst::Floating {
                strict,
                integer_bits: 0,
                dst: wide,
                op: operation.op,
                kind: FloatKind::F64,
                args: vec![input],
            });
            narrow(l, out, "__truncdfhf2", wide, strict)
        }
        _ => return Err("a half format admits only conversions".into()),
    };
    l.bind(result, dst);
    Ok(())
}
