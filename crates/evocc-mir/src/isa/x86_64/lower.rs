use crate::lower::{EvoIRType, ParamMark, Passing, Placed, RecordPlan};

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
    if !module.globals.is_empty() {
        errors.push(refusal("", 0, 0, "x86-64 global emission is not available"));
    }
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
                    || matches!(
                        inst,
                        evocc_evoir::Inst::VaAccess(_)
                            | evocc_evoir::Inst::Asm(_)
                            | evocc_evoir::Inst::AsmGoto { .. }
                    )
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

pub(crate) fn scalar_plan(arguments: &[(EvoIRType, ParamMark)]) -> RecordPlan {
    let mut positions = 0;
    let mut refused = None;
    let mut items = Vec::new();
    for (ty, mark) in arguments {
        let pair = *ty == EvoIRType::Bits(128);
        if !matches!(mark, ParamMark::None | ParamMark::SignExtend) {
            refused = Some("x86-64 record argument placement is not available".into());
        }
        if pair && positions >= 5 {
            refused = Some("x86-64 stack placement of an integer pair is not available".into());
        }
        positions += if pair { 2 } else { 1 };
        items.push(Placed {
            fillers: 0,
            passing: Passing::Value,
            apple_stack: None,
        });
    }
    RecordPlan {
        items,
        positions,
        indirect_result: false,
        anonymous: None,
        apple_stack_bytes: 0,
        apple_fill: (0, 0),
        refused,
    }
}
