use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::{emit::CodegenOptions, Allocated, Target};

pub(crate) fn emit_unit(
    functions: &[Allocated],
    globals: &[evocc_evoir::GlobalObject],
    assembly: &[String],
    source: Option<&evocc_evoir::Module>,
    options: &CodegenOptions,
) -> String {
    if !globals.is_empty() {
        return ".error \"x86-64 global emission is not available\"\n".into();
    }
    emit(functions, source, options)
        .map(|mut text| {
            if source.is_none() {
                for line in assembly {
                    let _ = writeln!(text, "{line}");
                }
            }
            text
        })
        .unwrap_or_else(|error| format!(".error {error:?}\n"))
}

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

pub(crate) fn emit(
    functions: &[Allocated],
    source: Option<&evocc_evoir::Module>,
    options: &CodegenOptions,
) -> Result<String, String> {
    validate_options(options)?;
    if let Some(module) = source {
        if !module.globals.is_empty()
            || !module.extern_objects.is_empty()
            || !module.tls.is_empty()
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
    let defined: BTreeSet<_> = functions
        .iter()
        .filter(|f| f.internal)
        .map(|f| f.name.clone())
        .collect();
    let mut text = String::new();
    for function in functions {
        let alignment = source
            .and_then(|module| module.functions.iter().find(|f| f.name == function.name))
            .map_or(1, |f| f.alignment);
        text.push_str(&super::emit::emit_function_with_symbols(
            function, &defined, alignment,
        )?);
    }
    if let Some(source) = source {
        for assembly in &source.assembly {
            let _ = writeln!(text, "{assembly}");
        }
    }
    if let Some(ident) = Target::LinuxX86_64.producer_ident() {
        let _ = writeln!(text, "{ident}");
    }
    text.push_str(".section .note.GNU-stack,\"\",@progbits\n");
    Ok(text)
}
