use super::classification::{pieces, x87_offsets, ArgumentKind, Piece, Plan};
use crate::lower::*;
use evocc_types::{FloatKind, SysvClasses};

/// The class of the register that carries `piece`: a general register, the
/// low two to eight bytes of an SSE register, or all of one.
fn piece_class(piece: Piece) -> RegClass {
    match (piece.sse, piece.size) {
        (false, _) => RegClass::Gpr64,
        (true, 2 | 4) => RegClass::Simd32,
        (true, 16) => RegClass::Vec128,
        (true, _) => RegClass::Simd64,
    }
}

/// Whether the bytes of `piece` are halves: 2 or 6 bytes, which no SSE load
/// moves without a byte beyond the record.
fn half_bytes(piece: Piece) -> bool {
    piece.sse && matches!(piece.size, 2 | 6)
}

/// Load `piece` of the record at `base` into a fresh register.
fn load_piece(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    base: VReg,
    align: u64,
    piece: Piece,
) -> VReg {
    if !piece.sse {
        return load_chunk(lowerer, insts, base, align, piece.offset, piece.size);
    }
    if half_bytes(piece) {
        let bits = load_chunk(lowerer, insts, base, align, piece.offset, piece.size);
        let (kind, source) = if piece.size == 2 {
            let narrow = lowerer.fresh(RegClass::Gpr32);
            insts.push(MInst::Mov {
                dst: narrow,
                src: bits,
            });
            (FloatKind::F32, narrow)
        } else {
            (FloatKind::F64, bits)
        };
        let dst = lowerer.fresh(piece_class(piece));
        insts.push(MInst::Floating {
            strict: false,
            integer_bits: 0,
            dst,
            op: evocc_evoir::FloatingOp::FromBits,
            kind,
            args: vec![source],
        });
        return dst;
    }
    let dst = lowerer.fresh(piece_class(piece));
    insts.push(MInst::Load {
        align: 0,
        dst,
        base,
        offset: piece.offset as i64,
        kind: match piece.size {
            4 => LoadKind::S,
            16 => LoadKind::Q,
            _ => LoadKind::D,
        },
        volatile: false,
        mask: None,
        transport: false,
    });
    dst
}

/// Store the register `src` into `piece` of the record at `base`.
fn store_piece(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    src: VReg,
    base: VReg,
    (align, piece): (u64, Piece),
) {
    if !piece.sse {
        return store_chunk(lowerer, insts, src, base, align, piece.offset, piece.size);
    }
    if half_bytes(piece) {
        let (kind, class) = if piece.size == 2 {
            (FloatKind::F32, RegClass::Gpr32)
        } else {
            (FloatKind::F64, RegClass::Gpr64)
        };
        let bits = lowerer.fresh(class);
        insts.push(MInst::Floating {
            strict: false,
            integer_bits: 0,
            dst: bits,
            op: evocc_evoir::FloatingOp::ToBits,
            kind,
            args: vec![src],
        });
        let wide = if piece.size == 2 {
            let wide = lowerer.fresh(RegClass::Gpr64);
            insts.push(MInst::Mov {
                dst: wide,
                src: bits,
            });
            wide
        } else {
            bits
        };
        return store_chunk(lowerer, insts, wide, base, align, piece.offset, piece.size);
    }
    insts.push(MInst::Store {
        align: 0,
        src,
        base,
        offset: piece.offset as i64,
        kind: match piece.size {
            4 => StoreKind::S,
            16 => StoreKind::Q,
            _ => StoreKind::D,
        },
        volatile: false,
        mask: None,
        transport: false,
    });
}

fn slot(lowerer: &mut Lowerer, insts: &mut Vec<MInst>, shape: RecordShape) -> VReg {
    let destination = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::FrameSlot {
        dst: destination,
        origin: RECORD_ORIGIN_BASE + lowerer.record_origins,
        size: shape.size,
        align: shape.align,
    });
    lowerer.record_origins += 1;
    destination
}

pub(crate) fn entry(
    lowerer: &mut Lowerer,
    function: &Function,
    block: &Block,
) -> Result<(Vec<VReg>, Vec<MInst>, bool), String> {
    let marked = marked_types(
        &block
            .args
            .iter()
            .map(|a| a.value.ty.clone())
            .collect::<Vec<_>>(),
        &function.param_marks,
    );
    let plan = super::classification::record_plan(&marked);
    if let Some(error) = plan.refused {
        return Err(error);
    }
    let plan = plan.sysv.ok_or("missing SysV argument plan")?;
    if function.variadic {
        lowerer.named_arguments = Some(plan.named);
    }
    let values = block
        .args
        .iter()
        .map(|a| &a.value)
        .filter(|v| is_register_type(&v.ty))
        .collect::<Vec<_>>();
    let mut registers = Vec::new();
    let mut insts = vec![MInst::ArgPlacement {
        arguments: plan.placements,
    }];
    for argument in plan.arguments {
        let value = values[argument.index];
        match argument.kind {
            ArgumentKind::Scalar if is_pair(&value.ty) => {
                let (lo, hi) = lowerer.fresh_pair();
                lowerer.bind_pair(value, lo, hi);
                registers.extend([lo, hi]);
            }
            // A half arrives in the low 16 bits of an SSE register.
            ArgumentKind::Scalar if evocc_evoir::is_half_type(&value.ty) => {
                let transport = lowerer.fresh(RegClass::Simd32);
                registers.push(transport);
                let half = half_from_transport(lowerer, &mut insts, transport);
                lowerer.bind(value, half);
            }
            ArgumentKind::Scalar | ArgumentKind::Memory(_) => {
                let reg = lowerer.fresh(class_of(&value.ty).map_err(|(_, detail)| detail)?);
                registers.push(reg);
                lowerer.bind(value, reg);
            }
            ArgumentKind::Record(shape) => {
                let destination = slot(lowerer, &mut insts, shape);
                for piece in pieces(shape)? {
                    let reg = lowerer.fresh(piece_class(piece));
                    registers.push(reg);
                    store_piece(
                        lowerer,
                        &mut insts,
                        reg,
                        destination,
                        (u64::from(shape.align), piece),
                    );
                }
                lowerer.bind(value, destination);
            }
            ArgumentKind::Destination(shape) => {
                let destination = if shape.sysv == Some(SysvClasses::Memory) {
                    let reg = lowerer.fresh(RegClass::Gpr64);
                    registers.push(reg);
                    reg
                } else {
                    slot(lowerer, &mut insts, shape)
                };
                lowerer.bind(value, destination);
                lowerer.destination = Some((shape, destination));
            }
        }
    }
    Ok((registers, insts, false))
}

pub(crate) fn arguments(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    args: &[Value],
    marks: &[ParamMark],
    plan: &Plan,
    extend: bool,
) -> Result<CallArguments, String> {
    let values = args
        .iter()
        .filter(|v| is_register_type(&v.ty))
        .collect::<Vec<_>>();
    let marked = marked_types(&arg_types(args), marks);
    let mut registers = Vec::new();
    let mut returned = None;
    for argument in &plan.arguments {
        let value = values[argument.index];
        match argument.kind {
            ArgumentKind::Scalar if evocc_evoir::is_half_type(&value.ty) => {
                let half = lowerer.reg(value)?;
                registers.push(half_to_transport(lowerer, insts, half));
            }
            ArgumentKind::Scalar => {
                if let EvoIRType::Bits(bits @ 1..32) = value.ty {
                    if extend {
                        let reg = lowerer.reg(value)?;
                        let reg = if marked[argument.index].1 == ParamMark::SignExtend {
                            lowerer.sign_extend(insts, reg, bits, Width::W)
                        } else {
                            lowerer.zero_extend(insts, reg, bits, Width::W)
                        };
                        registers.push(reg);
                        continue;
                    }
                }
                registers.extend(lowerer.registers(value)?);
            }
            ArgumentKind::Memory(_) => registers.push(lowerer.reg(value)?),
            ArgumentKind::Record(shape) => {
                let base = lowerer.reg(value)?;
                for piece in pieces(shape)? {
                    registers.push(load_piece(
                        lowerer,
                        insts,
                        base,
                        u64::from(shape.align),
                        piece,
                    ));
                }
            }
            ArgumentKind::Destination(shape) => {
                let base = lowerer.reg(value)?;
                if shape.sysv == Some(SysvClasses::Memory) {
                    registers.push(base);
                }
                returned = Some((shape, base));
            }
        }
    }
    Ok((registers, returned))
}

pub(crate) fn result(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    shape: RecordShape,
    base: VReg,
) -> Result<Vec<VReg>, String> {
    if shape.sysv == Some(SysvClasses::Memory) {
        return Ok(vec![base]);
    }
    if !x87_offsets(shape).is_empty() {
        return Ok(x87_offsets(shape)
            .iter()
            .map(|offset| {
                let dst = lowerer.fresh(RegClass::Simd128);
                insts.push(MInst::Load {
                    align: 0,
                    dst,
                    base,
                    offset: *offset as i64,
                    kind: LoadKind::T,
                    volatile: false,
                    mask: None,
                    transport: false,
                });
                dst
            })
            .collect());
    }
    Ok(pieces(shape)?
        .into_iter()
        .map(|piece| load_piece(lowerer, insts, base, u64::from(shape.align), piece))
        .collect())
}

pub(crate) fn receive_result(
    lowerer: &mut Lowerer,
    outputs: &mut Vec<VReg>,
    shape: RecordShape,
    destination: VReg,
) -> Vec<MInst> {
    let mut insts = Vec::new();
    if shape.sysv == Some(SysvClasses::Memory) {
        outputs.push(lowerer.fresh(RegClass::Gpr64));
    } else if !x87_offsets(shape).is_empty() {
        // `%st(0)` and `%st(1)` arrive in registers; the first ten bytes of
        // each value go to the record.
        for offset in x87_offsets(shape) {
            let reg = lowerer.fresh(RegClass::Simd128);
            outputs.push(reg);
            insts.push(MInst::Store {
                align: 0,
                src: reg,
                base: destination,
                offset: *offset as i64,
                kind: StoreKind::T,
                volatile: false,
                mask: None,
                transport: false,
            });
        }
    } else {
        for piece in pieces(shape).expect("the call plan checked its result shape") {
            let reg = lowerer.fresh(piece_class(piece));
            outputs.push(reg);
            store_piece(
                lowerer,
                &mut insts,
                reg,
                destination,
                (u64::from(shape.align), piece),
            );
        }
    }
    insts
}
