use super::classification::{pieces, ArgumentKind, Plan};
use crate::lower::*;
use evocc_types::SysvClasses;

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
            ArgumentKind::Scalar | ArgumentKind::Memory(_) => {
                let reg = lowerer.fresh(class_of(&value.ty).map_err(|(_, detail)| detail)?);
                registers.push(reg);
                lowerer.bind(value, reg);
            }
            ArgumentKind::Record(shape) => {
                let destination = slot(lowerer, &mut insts, shape);
                for (offset, size) in pieces(shape)? {
                    let reg = lowerer.fresh(RegClass::Gpr64);
                    registers.push(reg);
                    store_chunk(
                        lowerer,
                        &mut insts,
                        reg,
                        destination,
                        u64::from(shape.align),
                        offset,
                        size,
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
                for (offset, size) in pieces(shape)? {
                    registers.push(load_chunk(
                        lowerer,
                        insts,
                        base,
                        u64::from(shape.align),
                        offset,
                        size,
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
    Ok(pieces(shape)?
        .into_iter()
        .map(|(offset, size)| {
            load_chunk(lowerer, insts, base, u64::from(shape.align), offset, size)
        })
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
    } else {
        for (offset, size) in pieces(shape).expect("the call plan checked its result shape") {
            let reg = lowerer.fresh(RegClass::Gpr64);
            outputs.push(reg);
            store_chunk(
                lowerer,
                &mut insts,
                reg,
                destination,
                u64::from(shape.align),
                offset,
                size,
            );
        }
    }
    insts
}
