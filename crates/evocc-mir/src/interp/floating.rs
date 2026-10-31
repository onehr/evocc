//! The execution of one machine floating-point instruction.

use super::*;

pub(super) fn execute(state: &mut State, frame: &mut Frame, inst: &MInst) -> Result<(), MirError> {
    let MInst::Floating {
        strict,
        integer_bits,
        dst,
        op,
        kind,
        args,
    } = inst
    else {
        unreachable!("the floating executor receives only floating instructions")
    };
    let operation = crate::floating::operation(*dst, *op, *kind, args, *integer_bits)
        .map_err(|detail| MirError::Invalid { detail })?;
    let values = args
        .iter()
        .map(|arg| match read(frame, *arg)? {
            MirValue::Int(value) => Ok(u128::from(value)),
            MirValue::Vector(value) => value
                .read_integer(
                    0,
                    usize::from(arg.class.bit_width().unwrap() / 8),
                    evocc_memory::ByteOrder::Little,
                )
                .ok_or(MirError::Memory {
                    code: "E3001",
                    detail: "uninitialized floating operand".into(),
                }),
            _ => Err(MirError::Invalid {
                detail: "invalid floating representation".into(),
            }),
        })
        .collect::<Result<Vec<_>, _>>()?;
    // A half value is the low 16 bits of its `gpr32` register; the
    // bits above them are unspecified (Section 2.6).
    let values = values
        .into_iter()
        .zip(&operation.arguments)
        .map(|(raw, argument)| {
            if evocc_evoir::is_half_type(&argument.ty) {
                raw & 0xffff
            } else {
                raw
            }
        })
        .collect::<Vec<_>>();
    let bits = if *strict {
        let environment = state.world.fp_environment();
        let result = operation.evaluate_strict_in(state.fp_model, &values, environment.rounding);
        state.world = state
            .world
            .with_fp_environment(environment.raised(result.status));
        result.value
    } else {
        if operation.needs_environment() {
            state
                .world
                .check_fixed_fp_environment()
                .map_err(|e| memory_error(&e))?;
        }
        operation.evaluate_in(state.fp_model, &values)
    };
    let result = if dst.class.is_simd() {
        let bytes = usize::from(dst.class.bit_width().unwrap() / 8);
        let mut value = evocc_memory::ObjectRepresentation::uninitialized(bytes)
            .map_err(|e| memory_error(&e))?;
        value
            .write_integer(0, bytes, Some(bits), evocc_memory::ByteOrder::Little)
            .map_err(|e| memory_error(&e))?;
        MirValue::Vector(value)
    } else {
        MirValue::Int(bits as u64)
    };
    write(frame, *dst, result);
    Ok(())
}
