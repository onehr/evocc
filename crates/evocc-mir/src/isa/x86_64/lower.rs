use crate::lower::EvoIRType;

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
            EvoIRType::Bits(1..=64 | 128) | EvoIRType::Ptr(_) | EvoIRType::FnPtr { .. }
        ) || !crate::lane::is_register_type(ty)
    };
    let mut errors = Vec::new();
    for function in &module.functions {
        if function.variadic
            || function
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
                "x86-64 lowering requires a fixed integer signature",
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
                        other => matches!(
                            other,
                            evocc_evoir::Inst::VaAccess(_) | evocc_evoir::Inst::AsmGoto { .. }
                        ),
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
