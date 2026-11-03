//! Executable models of qualified numeric helper calls; all state is explicit.
use super::*;
use evocc_types::{
    floating::{FpModel, FpRounding},
    EvoIRType,
};

/// Only qualified hosted numeric helpers have a model here. A module's
/// own definition is executed first; unrelated unresolved calls stay errors.
/// On RISC-V64 the 32 bytes of `__multc3` and `__divtc3` go through the hidden
/// pointer, the first argument, in two stores of 16 bytes.
pub(super) fn runtime(
    symbol: &str,
    args: &[MirValue],
    state: &mut State,
    fp_mode: Option<crate::FpCallMode>,
) -> Result<Option<Vec<MirValue>>, MirError> {
    if state.fp_model == FpModel::Riscv64 && matches!(symbol, "__multc3" | "__divtc3") {
        let invalid = || MirError::Invalid {
            detail: format!("invalid @{symbol} arguments"),
        };
        let [MirValue::Ptr(result), operands @ ..] = args else {
            return Err(invalid());
        };
        let parts = execute(
            symbol,
            operands,
            (&mut state.world, state.fp_model),
            fp_mode,
        )?
        .ok_or_else(invalid)?;
        for (index, part) in parts.into_iter().enumerate() {
            let MirValue::Vector(representation) = part else {
                return Err(invalid());
            };
            let address = result
                .checked_offset(16 * index as i64)
                .map_err(|error| memory_error(&error))?;
            let (memory, world) = state
                .memory
                .store_representation(
                    &state.world,
                    address,
                    layout_for(16),
                    &representation,
                    false,
                )
                .map_err(|error| memory_error(&error))?;
            state.memory = memory;
            state.world = world;
        }
        return Ok(Some(Vec::new()));
    }
    if let Some(values) = execute(symbol, args, (&mut state.world, state.fp_model), fp_mode)? {
        return Ok(Some(values));
    }
    Ok(wide_division_runtime(symbol, args)?.map(Vec::from))
}

fn execute(
    symbol: &str,
    args: &[MirValue],
    (world, model): (&mut WorldState, FpModel),
    fp_mode: Option<crate::FpCallMode>,
) -> Result<Option<Vec<MirValue>>, MirError> {
    // RISC-V64 passes and returns a binary128 value as two integer registers.
    let pair = model == FpModel::Riscv64;
    let Some(helper) = crate::floating::helpers::qualified(symbol) else {
        return Ok(None);
    };
    // Ordinary runtime calls use and update the actual environment. Only an
    // explicitly marked fixed-profile compiler helper has pure-IR semantics.
    let strict = fp_mode != Some(crate::FpCallMode::Fixed);
    if !strict {
        world
            .check_fixed_fp_environment()
            .map_err(|e| memory_error(&e))?;
    }
    let invalid = || MirError::Invalid {
        detail: format!("invalid @{symbol} arguments"),
    };
    let mut remaining = args;
    let mut values = Vec::new();
    for ty in helper.argument_types() {
        let bits = match (&ty, remaining) {
            (
                EvoIRType::Bits(128) | EvoIRType::F128,
                [MirValue::Int(lo), MirValue::Int(hi), rest @ ..],
            ) if pair || ty == EvoIRType::Bits(128) => {
                remaining = rest;
                u128::from(*lo) | (u128::from(*hi) << 64)
            }
            (EvoIRType::Bits(width), [MirValue::Int(value), rest @ ..]) => {
                remaining = rest;
                u128::from(*value) & (u128::MAX >> (128 - width))
            }
            (_, [MirValue::Vector(value), rest @ ..]) => {
                remaining = rest;
                let kind = evocc_evoir::floating_kind(&ty).ok_or_else(invalid)?;
                let bytes = match kind {
                    evocc_types::FloatKind::F32 => 4,
                    evocc_types::FloatKind::F64 => 8,
                    _ => 16,
                };
                value
                    .read_integer(0, bytes, evocc_memory::ByteOrder::Little)
                    .ok_or_else(invalid)?
            }
            _ => return Err(invalid()),
        };
        values.push(bits);
    }
    if !remaining.is_empty() {
        return Err(invalid());
    }
    if !helper.inputs_defined(&values) {
        return Err(invalid());
    }
    let environment = world.fp_environment();
    let rounding = if strict {
        environment.rounding
    } else {
        FpRounding::NearestEven
    };
    if helper.is_complex() {
        // Both parts return in two SIMD registers of the part format. On
        // x86-64 the two floats of `__mulsc3` and `__divsc3` share one.
        let result = helper.evaluate_parts(model, &values, rounding);
        if strict {
            *world = world.with_fp_environment(environment.raised(result.status));
        }
        if model == FpModel::X86_64 && *helper.result_type() == EvoIRType::F32 {
            let mut repr = evocc_memory::ObjectRepresentation::uninitialized(8)
                .map_err(|e| memory_error(&e))?;
            let packed = result.value[0] | (result.value[1] << 32);
            repr.write_integer(0, 8, Some(packed), evocc_memory::ByteOrder::Little)
                .map_err(|e| memory_error(&e))?;
            return Ok(Some(vec![MirValue::Vector(repr)]));
        }
        let bytes = match helper.result_type() {
            EvoIRType::F32 => 4,
            EvoIRType::F64 => 8,
            _ => 16,
        };
        let mut outputs = Vec::with_capacity(2);
        for part in result.value {
            let mut repr = evocc_memory::ObjectRepresentation::uninitialized(bytes)
                .map_err(|e| memory_error(&e))?;
            repr.write_integer(0, bytes, Some(part), evocc_memory::ByteOrder::Little)
                .map_err(|e| memory_error(&e))?;
            outputs.push(MirValue::Vector(repr));
        }
        return Ok(Some(outputs));
    }
    let result = helper.evaluate(model, &values, rounding);
    if strict {
        *world = world.with_fp_environment(environment.raised(result.status));
    }
    let outputs = match helper.result_type() {
        EvoIRType::Bits(128) => vec![
            MirValue::Int(result.value as u64),
            MirValue::Int((result.value >> 64) as u64),
        ],
        EvoIRType::F128 if pair => vec![
            MirValue::Int(result.value as u64),
            MirValue::Int((result.value >> 64) as u64),
        ],
        EvoIRType::Bits(_) => vec![MirValue::Int(result.value as u64)],
        ty => {
            // A half result is the low two bytes of an `s` view.
            let bytes = match ty {
                EvoIRType::F16 | EvoIRType::BF16 | EvoIRType::F32 => 4,
                EvoIRType::F64 => 8,
                _ => 16,
            };
            let mut repr = evocc_memory::ObjectRepresentation::uninitialized(bytes)
                .map_err(|e| memory_error(&e))?;
            repr.write_integer(
                0,
                bytes,
                Some(result.value),
                evocc_memory::ByteOrder::Little,
            )
            .map_err(|e| memory_error(&e))?;
            vec![MirValue::Vector(repr)]
        }
    };
    Ok(Some(outputs))
}
