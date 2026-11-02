//! The data side of thread-local storage. An ELF thread object lives in
//! `.tdata` or `.tbss`. On Darwin a thread variable is a descriptor of three
//! words in `__thread_vars` that points to its initial value in
//! `__thread_data` or `__thread_bss`, as Apple clang writes it.

use super::*;
use std::fmt::Write as _;

/// The section directive of a thread object on an ELF target.
pub(super) fn elf_section_of(
    global: &GlobalObject,
    options: &CodegenOptions,
    zero_filled: bool,
) -> String {
    let (name, kind) = if zero_filled {
        (".tbss", "nobits")
    } else {
        (".tdata", "progbits")
    };
    if let Some(section) = &global.section {
        let kind = if global.has_bss_section() {
            "nobits"
        } else {
            "progbits"
        };
        format!(".section {section:?},\"awT\",%{kind}")
    } else if options.data_sections {
        elf_section(&format!("{name}.{}", global.symbol), "awT", kind)
    } else {
        format!(".section {name},\"awT\",%{kind}")
    }
}

/// One thread variable on Darwin: its initial value, then the descriptor that
/// the thunk of `dyld` reads (`__tlv_bootstrap`, a reserved word, the value).
pub(super) fn darwin_variable(
    text: &mut String,
    target: Target,
    global: &GlobalObject,
    zero_filled: bool,
) {
    let name = format!("{}{}", target.symbol_prefix(), global.symbol);
    let value = format!("{name}$tlv$init");
    let align = global.layout.align_bytes.trailing_zeros();
    if zero_filled {
        let _ = writeln!(
            text,
            "\n.tbss {value}, {}, {align}",
            global.layout.size_bytes
        );
    } else {
        let _ = writeln!(
            text,
            "\n.section __DATA,__thread_data,thread_local_regular\n.p2align {align}\n{value}:"
        );
        emit_initializer(text, target, global, false);
    }
    let _ = writeln!(
        text,
        "\n.section __DATA,__thread_vars,thread_local_variables"
    );
    if global.visibility != GlobalVisibility::Internal {
        emit_definition_linkage(
            text,
            target,
            &global.symbol,
            global.linkage == Linkage::Weak,
        );
    }
    let _ = writeln!(
        text,
        ".p2align 3\n{name}:\n    .quad __tlv_bootstrap\n    .quad 0\n    .quad {value}"
    );
}
