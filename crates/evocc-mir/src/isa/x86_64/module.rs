use crate::emit::CodegenOptions;

pub(crate) fn validate_options(options: &CodegenOptions) -> Result<(), String> {
    let mut unsupported = options.clone();
    unsupported.ub_checks = Default::default();
    unsupported.retain_dead_computations = false;
    unsupported.frame_pointer_required = false;
    unsupported.leaf_frame_pointer_required = false;
    if unsupported != CodegenOptions::default() {
        return Err("x86-64 emission does not admit these code generation options".into());
    }
    Ok(())
}

pub(crate) fn validate(
    source: Option<&evocc_evoir::Module>,
    options: &CodegenOptions,
) -> Result<(), String> {
    validate_options(options)?;
    if let Some(module) = source {
        if !module.tls.is_empty()
            || !module.aliases.is_empty()
            || !module.lifecycle.is_empty()
            || module.functions.iter().any(|f| {
                f.section.is_some()
                    || f.patchable_entry.is_some_and(|(n, _)| n != 0)
                    || f.stack_protect
                    || f.linkage != evocc_evoir::Linkage::Strong
                    || matches!(
                        f.visibility,
                        evocc_evoir::GlobalVisibility::Hidden
                            | evocc_evoir::GlobalVisibility::Protected
                    )
            })
            || module.declares.iter().any(|f| {
                f.linkage != evocc_evoir::Linkage::Strong
                    || f.visibility != evocc_evoir::GlobalVisibility::External
            })
        {
            return Err(
                "x86-64 integer module emission does not admit this symbol metadata".into(),
            );
        }
    }
    Ok(())
}
