//! Binary16 on x86-64 (EvoMIR Section 2.6). A half value is its 16 bits in a
//! `gpr32` register, and SSE2 has no instruction that converts it. A call
//! passes it in the low 16 bits of an SSE register, as GCC 14 and Clang 19 do,
//! and a conversion is a call of the libgcc helper that both compilers call:
//! `__extendhfsf2`, `__extendhfdf2`, `__extendhfxf2`, `__truncsfhf2`,
//! `__truncdfhf2` or `__truncxfhf2`. A `long double` argument of a helper is in
//! memory, and one that a helper returns is in `%st(0)`. A conversion from an
//! integer of at most 32 bits goes through binary64, which holds the integer
//! exactly, so that it rounds once.

use evocc_evoir::{FloatingInst, FloatingOp};
use evocc_types::FloatKind;

use crate::lower::x87::call;
use crate::lower::*;

/// Lower a conversion that has a binary16 side.
pub(crate) fn lower_conversion(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    operation: &FloatingInst,
    strict: bool,
) -> Result<(), String> {
    let source = &operation.arguments[0];
    let result = &operation.result;
    out.push(MInst::FpEnvCheck { strict });
    match operation.op {
        FloatingOp::Convert => {
            let kinds = (
                evocc_evoir::floating_kind(&source.ty),
                evocc_evoir::floating_kind(&result.ty),
            );
            match kinds {
                (Some(FloatKind::F16), Some(to)) => extend(l, out, (source, result), (to, strict))?,
                (Some(from), Some(FloatKind::F16)) => {
                    let value = l.reg(source)?;
                    let dst = narrow(l, out, from, value, strict)?;
                    l.bind(result, dst);
                }
                _ => return Err("an unqualified half conversion".into()),
            }
        }
        FloatingOp::FromSigned | FloatingOp::FromUnsigned => {
            let bits = significant_bits(&source.ty);
            if bits > 32 {
                return Err("a half value converts from an integer of at most 32 bits".into());
            }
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
            let dst = narrow(l, out, FloatKind::F64, wide, strict)?;
            l.bind(result, dst);
        }
        _ => return Err("a half format admits only conversions".into()),
    }
    Ok(())
}

/// The value of the half in `source` in the format `to`.
fn extend(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    (source, result): (&Value, &Value),
    (to, strict): (FloatKind, bool),
) -> Result<(), String> {
    let symbol = match to {
        FloatKind::F32 => "__extendhfsf2",
        FloatKind::F64 => "__extendhfdf2",
        FloatKind::X87 => "__extendhfxf2",
        _ => return Err("a half converts to binary32, binary64 or long double".into()),
    };
    let bits = l.reg(source)?;
    let transport = half_to_transport(l, out, bits);
    let results = call_results(l, std::slice::from_ref(result))?;
    call(out, (symbol, strict), (vec![transport], results), &[]);
    Ok(())
}

/// The half that rounds `value` of the format `from` once.
fn narrow(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    from: FloatKind,
    value: VReg,
    strict: bool,
) -> Result<VReg, String> {
    let (symbol, memory): (&str, &[usize]) = match from {
        FloatKind::F32 => ("__truncsfhf2", &[]),
        FloatKind::F64 => ("__truncdfhf2", &[]),
        // A `long double` argument is in memory.
        FloatKind::X87 => ("__truncxfhf2", &[0]),
        _ => return Err("a half is the result of binary32, binary64 or long double".into()),
    };
    let transport = l.fresh(RegClass::Simd32);
    call(
        out,
        (symbol, strict),
        (vec![value], vec![transport]),
        memory,
    );
    Ok(half_from_transport(l, out, transport))
}
