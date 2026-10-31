use crate::emit::CodegenOptions;

pub(crate) fn validate_options(options: &CodegenOptions) -> Result<(), String> {
    let mut unsupported = options.clone();
    unsupported.ub_checks = Default::default();
    unsupported.retain_dead_computations = false;
    unsupported.frame_pointer_required = false;
    unsupported.leaf_frame_pointer_required = false;
    unsupported.function_sections = false;
    unsupported.data_sections = false;
    unsupported.unwind_tables = false;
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
    if source.is_some_and(|module| !module.tls.is_empty()) {
        return Err("x86-64 emission does not admit thread-local storage".into());
    }
    Ok(())
}
