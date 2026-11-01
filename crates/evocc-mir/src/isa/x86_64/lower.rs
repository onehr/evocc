use crate::lower::*;

pub(crate) fn scan(module: &evocc_evoir::Module) -> Result<(), Vec<crate::Refusal>> {
    let refusal = |function: &str, block, index, detail: &str| crate::Refusal {
        function: function.into(),
        block,
        index,
        code: "E4009",
        name: "not-lowered: unsupported-form",
        detail: detail.into(),
    };
    let integer = |ty: &EvoIRType| {
        matches!(
            ty,
            EvoIRType::Bits(1..=64 | 128)
                | EvoIRType::F32
                | EvoIRType::F64
                | EvoIRType::Ptr(_)
                | EvoIRType::FnPtr { .. }
        ) || !crate::lane::is_register_type(ty)
    };
    let mut errors = Vec::new();
    for function in &module.functions {
        if function
            .params
            .iter()
            .map(|p| &p.ty)
            .chain(&function.ret_tys)
            .any(|ty| !integer(ty))
        {
            errors.push(refusal(
                &function.name,
                0,
                0,
                "x86-64 lowering requires a signature of integers, pointers, float and double",
            ));
        }
        for block in &function.blocks {
            if block.args.iter().any(|a| !integer(&a.value.ty)) {
                errors.push(refusal(
                    &function.name,
                    block.id,
                    0,
                    "x86-64 block arguments require integer or pointer values",
                ));
            }
            for (index, inst) in block
                .insts
                .iter()
                .chain(std::iter::once(&block.terminator))
                .enumerate()
            {
                if evocc_evoir::inst_results(inst)
                    .into_iter()
                    .chain(evocc_evoir::inst_uses(inst))
                    .any(|value| !integer(&value.ty))
                    || match inst {
                        evocc_evoir::Inst::Asm(assembly) => {
                            !assembly.outputs.is_empty()
                                || !assembly.inputs.is_empty()
                                || assembly.clobbers.iter().any(|c| c != "memory" && c != "cc")
                        }
                        evocc_evoir::Inst::Floating(operation)
                        | evocc_evoir::Inst::StrictFloating(evocc_evoir::StrictFloatingInst {
                            instruction: operation,
                            ..
                        }) => operation.is_complex_helper(),
                        other => matches!(other, evocc_evoir::Inst::AsmGoto { .. }),
                    }
                {
                    errors.push(refusal(
                        &function.name,
                        block.id,
                        index,
                        "x86-64 lowering does not admit this value or instruction",
                    ));
                }
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Lower a floating-point operation. Baseline x86-64 has no fused
/// multiply-add, so an explicit one becomes a call of the hosted `fma` or
/// `fmaf` of glibc, which rounds once.
pub(crate) fn floating(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    operation: &evocc_evoir::FloatingInst,
    strict: bool,
) -> Result<(), String> {
    let symbol = match operation.result.ty {
        EvoIRType::F32 => "fmaf",
        EvoIRType::F64 => "fma",
        _ => "",
    };
    if operation.op != evocc_evoir::FloatingOp::Fma
        || symbol.is_empty()
        || !matches!(lowerer.abi, LoweringAbi::X86_64(_))
    {
        return crate::lower::lower_floating(lowerer, insts, operation, strict);
    }
    insts.push(MInst::FpEnvCheck { strict });
    let args = call_args(lowerer, insts, &operation.arguments)?;
    let results = call_results(lowerer, std::slice::from_ref(&operation.result))?;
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
    Ok(())
}
