//! `vec.pack`, `vec.extract` and `vec.bitcast` (EvoMIR Section 2.7).

use super::*;

pub(super) fn lower_vector(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    vector: &evocc_evoir::VectorInst,
) -> Result<(), String> {
    use evocc_evoir::VectorOp;
    vector.validate()?;
    let result = &vector.result;
    let args = &vector.arguments;
    let bytes = vector_bytes(&result.ty)
        .or_else(|| vector_bytes(&args[0].ty))
        .ok_or("invalid vector representation size")? as u8;
    match vector.op {
        VectorOp::Aes(op) => {
            let dst = lowerer.fresh(RegClass::Simd128);
            insts.push(MInst::Aes {
                dst,
                op,
                args: args
                    .iter()
                    .map(|v| lowerer.reg(v))
                    .collect::<Result<_, _>>()?,
            });
            lowerer.bind(result, dst);
        }
        VectorOp::Pack => {
            let (_, lane_bits) =
                evocc_evoir::vector_shape(&result.ty).ok_or("invalid vector shape")?;
            let dst = lowerer.fresh(class_of(&result.ty).map_err(|e| e.1)?);
            let (lane_bits, arguments) =
                if let Some((_, kind)) = evocc_evoir::floating_vector_shape(&result.ty) {
                    // Section 2.7: a floating lane moves to a general register as
                    // its exact bits, and the integer lane move packs it.
                    let mut lanes = Vec::with_capacity(args.len());
                    for value in args {
                        let source = lowerer.reg(value)?;
                        let raw = lowerer.fresh(if lane_bits == 32 {
                            RegClass::Gpr32
                        } else {
                            RegClass::Gpr64
                        });
                        insts.push(MInst::Floating {
                            strict: false,
                            integer_bits: 0,
                            dst: raw,
                            op: evocc_evoir::FloatingOp::ToBits,
                            kind,
                            args: vec![source],
                        });
                        lanes.push(raw);
                    }
                    (lane_bits, lanes)
                } else if lane_bits == 128 {
                    (
                        64,
                        args.iter()
                            .map(|v| lowerer.registers(v))
                            .collect::<Result<Vec<_>, _>>()?
                            .into_iter()
                            .flatten()
                            .collect(),
                    )
                } else {
                    (
                        lane_bits,
                        args.iter()
                            .map(|v| lowerer.reg(v))
                            .collect::<Result<Vec<_>, _>>()?,
                    )
                };
            insts.push(MInst::Vector {
                dst,
                extract: false,
                lane_bits,
                bytes,
                args: arguments,
            });
            lowerer.bind(result, dst);
        }
        VectorOp::Extract => {
            let (_, lane_bits) =
                evocc_evoir::vector_shape(&args[0].ty).ok_or("invalid vector shape")?;
            let source = lowerer.reg(&args[0])?;
            let index = vector_index(
                lowerer,
                insts,
                &args[1],
                u64::from(bytes) * 8 / u64::from(lane_bits),
            )?;
            if lane_bits == 128 {
                // There is one 128-bit lane in a short vector. Keep the
                // original index check by extracting its first 64-bit half.
                let twice = lowerer.word_binary_imm(insts, BinOp::Lsl, index, 1);
                let second = lowerer.word_binary_imm(insts, BinOp::Add, twice, 1);
                let (low, high) = lowerer.fresh_pair();
                insts.push(MInst::Vector {
                    dst: low,
                    extract: true,
                    lane_bits: 64,
                    bytes,
                    args: vec![source, twice],
                });
                insts.push(MInst::Vector {
                    dst: high,
                    extract: true,
                    lane_bits: 64,
                    bytes,
                    args: vec![source, second],
                });
                lowerer.bind_pair(result, low, high);
            } else if let Some((_, kind)) = evocc_evoir::floating_vector_shape(&args[0].ty) {
                // Section 2.7: the integer lane move reads the lane's bits,
                // and an exact bit move gives the floating value.
                let raw = lowerer.fresh(if lane_bits == 32 {
                    RegClass::Gpr32
                } else {
                    RegClass::Gpr64
                });
                insts.push(MInst::Vector {
                    dst: raw,
                    extract: true,
                    lane_bits,
                    bytes,
                    args: vec![source, index],
                });
                let dst = lowerer.fresh(class_of(&result.ty).map_err(|e| e.1)?);
                insts.push(MInst::Floating {
                    strict: false,
                    integer_bits: 0,
                    dst,
                    op: evocc_evoir::FloatingOp::FromBits,
                    kind,
                    args: vec![raw],
                });
                lowerer.bind(result, dst);
            } else {
                let dst = lowerer.fresh(class_of(&result.ty).map_err(|e| e.1)?);
                insts.push(MInst::Vector {
                    dst,
                    extract: true,
                    lane_bits,
                    bytes,
                    args: vec![source, index],
                });
                lowerer.bind(result, dst);
            }
        }
        VectorOp::Bitcast => {
            if vector_bytes(&result.ty).is_some() && vector_bytes(&args[0].ty).is_some() {
                lowerer.bind(result, lowerer.reg(&args[0])?);
            } else if vector_bytes(&result.ty).is_some() {
                let dst = lowerer.fresh(class_of(&result.ty).map_err(|e| e.1)?);
                insts.push(MInst::Vector {
                    dst,
                    extract: false,
                    lane_bits: u16::from(bytes).min(8) * 8,
                    bytes,
                    args: lowerer.registers(&args[0])?,
                });
                lowerer.bind(result, dst);
            } else {
                let source = lowerer.reg(&args[0])?;
                let low = lowerer.fresh(class_of(&result.ty).map_err(|e| e.1)?);
                let zero = lowerer.word(insts, 0);
                insts.push(MInst::Vector {
                    dst: low,
                    extract: true,
                    lane_bits: u16::from(bytes).min(8) * 8,
                    bytes,
                    args: vec![source, zero],
                });
                if is_pair(&result.ty) {
                    let high = lowerer.fresh(RegClass::Gpr64);
                    let one = lowerer.word(insts, 1);
                    insts.push(MInst::Vector {
                        dst: high,
                        extract: true,
                        lane_bits: 64,
                        bytes,
                        args: vec![source, one],
                    });
                    lowerer.bind_pair(result, low, high);
                } else {
                    lowerer.bind(result, low);
                }
            }
        }
    }
    Ok(())
}

/// Preserve an invalid full-width index as an out-of-range sentinel before
/// selecting machine-width lanes. In particular, do not truncate bits<128>
/// or multiply a large index before checking it.
fn vector_index(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    value: &Value,
    lanes: u64,
) -> Result<VReg, String> {
    let parts = lowerer.registers(value)?;
    let low = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::Mov {
        dst: low,
        src: parts[0],
    });
    let limit = lowerer.word(insts, lanes);
    let flags = lowerer.fresh(RegClass::Flags);
    insts.push(MInst::Cmp {
        dst: flags,
        lhs: low,
        rhs: limit,
        width: Width::X,
    });
    let bounded = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::Csel {
        dst: bounded,
        flags,
        lhs: low,
        rhs: limit,
        cond: Cond::Lo,
        width: Width::X,
    });
    if let Some(high) = parts.get(1) {
        let zero = lowerer.word(insts, 0);
        let flags = lowerer.fresh(RegClass::Flags);
        insts.push(MInst::Cmp {
            dst: flags,
            lhs: *high,
            rhs: zero,
            width: Width::X,
        });
        let result = lowerer.fresh(RegClass::Gpr64);
        insts.push(MInst::Csel {
            dst: result,
            flags,
            lhs: bounded,
            rhs: limit,
            cond: Cond::Eq,
            width: Width::X,
        });
        Ok(result)
    } else {
        Ok(bounded)
    }
}
