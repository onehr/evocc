//! The execution of one machine floating-point instruction.

use super::*;

/// `value` as the register of `class` holds it: the bytes of a ten-byte load
/// keep their state, and the bytes above them are zero.
pub(super) fn widened(
    value: evocc_memory::ObjectRepresentation,
    class: RegClass,
) -> Result<evocc_memory::ObjectRepresentation, MirError> {
    let bytes = usize::from(class.bit_width().unwrap_or(0) / 8);
    let loaded = value.size();
    if loaded >= bytes {
        return Ok(value);
    }
    let mut wide =
        evocc_memory::ObjectRepresentation::uninitialized(bytes).map_err(|e| memory_error(&e))?;
    wide.write_integer(
        0,
        loaded,
        value.read_integer(0, loaded, evocc_memory::ByteOrder::Little),
        evocc_memory::ByteOrder::Little,
    )
    .and_then(|()| {
        wide.write_integer(
            loaded,
            bytes - loaded,
            Some(0),
            evocc_memory::ByteOrder::Little,
        )
    })
    .map_err(|e| memory_error(&e))?;
    Ok(wide)
}

/// What a store of `kind` writes of a register: the low ten bytes of a
/// `simd128` register for the ten-byte form, in the state they have, and the
/// whole register for every other form.
pub(super) fn for_store(value: MirValue, kind: StoreKind) -> Result<MirValue, MirError> {
    let (MirValue::Vector(register), StoreKind::T) = (&value, kind) else {
        return Ok(value);
    };
    let bytes = 10;
    let mut narrow =
        evocc_memory::ObjectRepresentation::uninitialized(bytes).map_err(|e| memory_error(&e))?;
    narrow
        .write_integer(
            0,
            bytes,
            register.read_integer(0, bytes, evocc_memory::ByteOrder::Little),
            evocc_memory::ByteOrder::Little,
        )
        .map_err(|e| memory_error(&e))?;
    Ok(MirValue::Vector(narrow))
}

/// The two forms that move the 80 bits of an x87 value to and from two
/// `gpr64` registers (`crate::floating::x87_halves`).
fn execute_halves(
    frame: &mut Frame,
    (dst, op, args, integer_bits): (&VReg, &evocc_evoir::FloatingOp, &[VReg], u16),
) -> Result<(), MirError> {
    let invalid = || MirError::Invalid {
        detail: "uninitialized x87 operand".into(),
    };
    let result = if *op == evocc_evoir::FloatingOp::FromBits {
        let half = |index: usize| match read(frame, args[index])? {
            MirValue::Int(value) => Ok(u128::from(value)),
            _ => Err(invalid()),
        };
        let bits = half(0)? | ((half(1)? & 0xffff) << 64);
        let mut value =
            evocc_memory::ObjectRepresentation::uninitialized(16).map_err(|e| memory_error(&e))?;
        value
            .write_integer(0, 16, Some(bits), evocc_memory::ByteOrder::Little)
            .map_err(|e| memory_error(&e))?;
        MirValue::Vector(value)
    } else {
        let MirValue::Vector(value) = read(frame, args[0])? else {
            return Err(invalid());
        };
        let bits = value
            .read_integer(0, 16, evocc_memory::ByteOrder::Little)
            .ok_or_else(invalid)?;
        MirValue::Int(if integer_bits == 64 {
            bits as u64
        } else {
            ((bits >> 64) & 0xffff) as u64
        })
    };
    write(frame, *dst, result);
    Ok(())
}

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
    if crate::floating::x87_halves(*dst, *op, *kind, args, *integer_bits).is_some() {
        return execute_halves(frame, (dst, op, args, *integer_bits));
    }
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
    if !operation.operands_computable(state.fp_model, &values) {
        return Err(MirError::Invalid {
            detail: "an x87 operand that the model does not compute".into(),
        });
    }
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
