use super::*;
use crate::Isa;

/// Assembly immediates are link-time operands, not runtime address loads.
/// Keep their pure definition closure for resolution without creating GPRs or
/// otherwise introducing references absent from the emitted template. Any
/// ordinary use, including an edge argument, still needs its original value.
pub(crate) fn assembly_literal_definitions(block: &Block) -> HashSet<u32> {
    let instructions = || block.insts.iter().chain(std::iter::once(&block.terminator));
    let mut immediates = Vec::new();
    for inst in instructions() {
        let (Inst::Asm(body) | Inst::AsmGoto { assembly: body, .. }) = inst else {
            continue;
        };
        for input in &body.inputs {
            if matches!(input.constraint.as_str(), "I" | "J" | "K" | "L" | "i" | "n") {
                immediates.push(input.value.id);
            }
        }
    }
    let mut literals = HashSet::new();
    if immediates.is_empty() {
        return literals;
    }
    let mut uses: HashMap<u32, usize> = HashMap::new();
    for value in instructions().flat_map(inst_uses) {
        *uses.entry(value.id).or_default() += 1;
    }
    for value in immediates {
        *uses.get_mut(&value).expect("counted assembly use") -= 1;
    }
    for inst in block.insts.iter().rev() {
        let result = match inst {
            Inst::Const(value, _) if matches!(value.ty, EvoIRType::Bits(1..=64)) => value,
            Inst::GlobalAddr { result, .. }
            | Inst::FuncAddr { result, .. }
            | Inst::BlockAddr { result, .. }
            | Inst::PointerCast { result, .. } => result,
            Inst::Add(value, ..) | Inst::Sub(value, ..) if value.ty == EvoIRType::Bits(64) => value,
            _ => continue,
        };
        if uses.get(&result.id).copied().unwrap_or(0) == 0 {
            literals.insert(result.id);
            for value in inst_uses(inst) {
                *uses.get_mut(&value.id).expect("counted definition use") -= 1;
            }
        }
    }
    literals
}

/// The target whose names spell the binding of a constraint: `xN` and `vN` are
/// those of AArch64, a register name is x86-64's, and an ABI name that is no
/// x86-64 register is RISC-V64's.
fn binding_isa(constraint: &str) -> Option<Isa> {
    let (_, register) = constraint.split_once('@')?;
    let aarch64 = register.starts_with(['x', 'v'])
        && register.len() > 1
        && register[1..].bytes().all(|byte| byte.is_ascii_digit());
    Some(if aarch64 {
        Isa::Aarch64
    } else if evocc_evoir::assembly_x86_64_register(register).is_some() {
        Isa::X86_64
    } else {
        Isa::Riscv64
    })
}

/// The width letters `B H W K Q` of an x86-64 template (EvoIR Section 3.11).
fn has_x86_64_view(template: &str) -> bool {
    let bytes = template.as_bytes();
    bytes.windows(3).enumerate().any(|(at, window)| {
        window[0] == b'%'
            && matches!(window[1], b'B' | b'H' | b'W' | b'K' | b'Q')
            && (window[2].is_ascii_digit() || window[2] == b'[')
            && (at == 0 || bytes[at - 1] != b'%')
    })
}

/// Whether every constraint and clobber of one `asm` is in the closed
/// vocabulary EvoMIR carries.
///
/// EvoIR has already refused anything outside its own table (`E3021`); this is
/// the machine side of the same closure, so a constraint EvoMIR cannot spell
/// is named rather than approximated. EvoIR spells the registers of every
/// target, so a name of another target is refused here.
pub(crate) fn assembly_vocabulary(assembly: &InlineAssembly, isa: Isa) -> Result<(), String> {
    let x86 = isa == Isa::X86_64;
    for operand in assembly
        .outputs
        .iter()
        .map(|output| (&output.constraint, "output"))
        .chain(
            assembly
                .inputs
                .iter()
                .map(|input| (&input.constraint, "input")),
        )
    {
        let (constraint, role) = operand;
        if AsmConstraint::parse(evocc_evoir::assembly_register_binding(constraint)?.0).is_none()
            || binding_isa(constraint).is_some_and(|spelled| spelled != isa)
        {
            return Err(format!("an assembly {role} constraint '{constraint}'"));
        }
    }
    if !x86 && has_x86_64_view(&assembly.template) {
        return Err("an assembly template with an x86-64 width modifier".to_owned());
    }
    for clobber in &assembly.clobbers {
        match clobber_of(isa, clobber)? {
            // Section 6.7: the frame record and every frame address use the
            // frame register after the prologue, so no `asm` may write it.
            AsmClobber::Register(number)
                if isa == Isa::Aarch64 && number == crate::isa::aarch64::regfile::FRAME_POINTER =>
            {
                return Err(format!(
                    "an assembly clobber '{clobber}' of the frame register"
                ));
            }
            // The same holds for `rbp`. EvoIR names no clobber of `rsp`.
            AsmClobber::Register(number)
                if x86 && number == crate::isa::x86_64::regfile::FRAME_POINTER =>
            {
                return Err(format!(
                    "an assembly clobber '{clobber}' of the frame register"
                ));
            }
            // And for `s0` on RISC-V64.
            AsmClobber::Register(number)
                if isa == Isa::Riscv64 && number == crate::isa::riscv64::regfile::FRAME_POINTER =>
            {
                return Err(format!(
                    "an assembly clobber '{clobber}' of the frame register"
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

/// One clobber name, read in the vocabulary of the target.
pub(crate) fn clobber_of(isa: Isa, name: &str) -> Result<AsmClobber, String> {
    if isa == Isa::X86_64 {
        crate::isa::x86_64::assembly::clobber(name)
    } else if isa == Isa::Riscv64 {
        match name {
            "cc" => Some(AsmClobber::Flags),
            "memory" => Some(AsmClobber::Memory),
            _ => evocc_evoir::assembly_riscv64_register(name).map(|number| {
                if number >= crate::isa::riscv64::regfile::SIMD_BASE {
                    AsmClobber::VectorRegister(number - crate::isa::riscv64::regfile::SIMD_BASE)
                } else {
                    AsmClobber::Register(number)
                }
            }),
        }
    } else {
        AsmClobber::parse(name)
    }
    .ok_or_else(|| format!("an assembly clobber '{name}'"))
}

/// The target whose register names an `asm` of this lowering spells. RISC-V64
/// lowers through the AArch64 value of the ABI, so the scope of its lowering
/// says which it is.
fn register_names(lowerer: &Lowerer) -> Isa {
    if crate::isa::riscv64::quad::in_general_registers() {
        Isa::Riscv64
    } else {
        lowerer.abi.register_names()
    }
}

/// Carry one EvoIR `asm` into its EvoMIR body.
///
/// EvoIR Section 3.11: "Each register output defines one fresh SSA result, in
/// output-list order. A memory output instead carries its place's pointer as
/// the incoming value and its type is that pointer's type; it defines no
/// scalar result". Inputs and outputs have distinct SSA identities, even when
/// the template needs one physical register. Read-write outputs use appended
/// tied inputs. Original template operand numbers therefore do not change.
/// Allocation inserts the two-address copies after SSA destruction.
pub(crate) fn lower_assembly(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    assembly: &InlineAssembly,
) -> Result<AsmBody, String> {
    let named = |name: &str| -> Option<String> { (!name.is_empty()).then(|| name.to_owned()) };
    let mut outputs: Vec<AsmOperand> = Vec::new();
    let mut read_write_inputs = Vec::new();
    let mut results = assembly.results.iter();
    for output in &assembly.outputs {
        let (base, fixed_register) = evocc_evoir::assembly_register_binding(&output.constraint)?;
        let mut constraint = AsmConstraint::parse(base)
            .ok_or_else(|| format!("an assembly output constraint '{}'", output.constraint))?;
        if let AsmConstraint::Memory { .. } = constraint {
            let place = output
                .incoming
                .as_ref()
                .ok_or_else(|| "a memory output with no place".to_owned())?;
            outputs.push(AsmOperand {
                constraint,
                fixed_register,
                name: named(&output.name),
                value: AsmValue::Reg(lowerer.reg(place)?),
            });
            continue;
        }
        let result = results
            .next()
            .ok_or_else(|| "a register assembly output with no result".to_owned())?;
        let class = class_of(&result.ty).map_err(|(code, _)| code.to_owned())?;
        let register = lowerer.fresh(class);
        if let Some(incoming) = &output.incoming {
            let src = lowerer.reg(incoming)?;
            read_write_inputs.push(AsmOperand {
                constraint: AsmConstraint::Tied(
                    u8::try_from(outputs.len()).map_err(|_| "too many assembly outputs")?,
                ),
                fixed_register,
                name: None,
                value: AsmValue::Reg(src),
            });
            constraint = match constraint {
                AsmConstraint::Register(_) => AsmConstraint::Register(AsmDirection::Write),
                AsmConstraint::EarlyClobber(_) => AsmConstraint::EarlyClobber(AsmDirection::Write),
                AsmConstraint::Simd(_) => AsmConstraint::Simd(AsmDirection::Write),
                AsmConstraint::SimdEarlyClobber(_) => {
                    AsmConstraint::SimdEarlyClobber(AsmDirection::Write)
                }
                _ => return Err("a read-write output without a register constraint".into()),
            };
        }
        lowerer.bind(result, register);
        outputs.push(AsmOperand {
            constraint,
            fixed_register,
            name: named(&output.name),
            value: AsmValue::Reg(register),
        });
    }

    let mut inputs: Vec<AsmOperand> = Vec::new();
    for input in &assembly.inputs {
        let (base, fixed_register) = evocc_evoir::assembly_register_binding(&input.constraint)?;
        let constraint = AsmConstraint::parse(base)
            .ok_or_else(|| format!("an assembly input constraint '{}'", input.constraint))?;
        let value = match constraint {
            AsmConstraint::Immediate(_) => {
                if base == "i" {
                    if let Some((name, addend)) = lowerer.symbolic_addresses.get(&input.value.id) {
                        inputs.push(AsmOperand {
                            constraint,
                            fixed_register,
                            name: named(&input.name),
                            value: AsmValue::Symbol {
                                name: name.clone(),
                                addend: *addend,
                            },
                        });
                        continue;
                    }
                }
                let literal = lowerer
                    .constants
                    .get(&input.value.id)
                    .copied()
                    .ok_or_else(|| {
                        format!(
                            "an immediate assembly operand whose value v{} is not a constant",
                            input.value.id
                        )
                    })?;
                AsmValue::Imm(literal as i64)
            }
            AsmConstraint::RegisterOrZero => {
                // "a general register, or the zero register when the operand
                // is the constant zero".
                if lowerer.constants.get(&input.value.id) == Some(&0) {
                    let class = class_of(&input.value.ty).map_err(|(code, _)| code.to_owned())?;
                    AsmValue::Zero(class)
                } else {
                    AsmValue::Reg(lowerer.reg(&input.value)?)
                }
            }
            AsmConstraint::Tied(digit) => {
                let output = outputs.get(usize::from(digit)).ok_or_else(|| {
                    format!("a tied operand names output {digit}, which is absent")
                })?;
                let output_register = output.register().ok_or_else(|| {
                    format!("a tied operand names output {digit}, which holds no register")
                })?;
                let src = lowerer.reg(&input.value)?;
                if src.class == output_register.class {
                    AsmValue::Reg(src)
                } else {
                    // The source has already selected the output width. Keep
                    // its existing low-part conversion as a separate SSA def.
                    let converted = lowerer.fresh(output_register.class);
                    insts.push(MInst::Mov {
                        dst: converted,
                        src,
                    });
                    AsmValue::Reg(converted)
                }
            }
            _ => AsmValue::Reg(lowerer.reg(&input.value)?),
        };
        inputs.push(AsmOperand {
            constraint,
            fixed_register,
            name: named(&input.name),
            value,
        });
    }
    inputs.extend(read_write_inputs);

    let clobbers = assembly
        .clobbers
        .iter()
        .map(|clobber| clobber_of(register_names(lowerer), clobber))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(AsmBody {
        template: assembly.template.clone(),
        volatile: assembly.volatile,
        outputs,
        inputs,
        clobbers,
    })
}
