//! The vocabulary of x86-64 inline assembly and its emission (design Section
//! 3.11). EvoIR names a register by its x86-64 name; EvoMIR numbers it as the
//! register file does.

use crate::AsmClobber;

/// A clobber name: `cc`, `memory`, or a register in any width. The high bytes
/// `ah` to `dh` name the whole register.
pub(crate) fn clobber(name: &str) -> Option<AsmClobber> {
    match name {
        "cc" => Some(AsmClobber::Flags),
        "memory" => Some(AsmClobber::Memory),
        _ => evocc_evoir::assembly_x86_64_register(name).map(|number| {
            if number >= super::regfile::SIMD_BASE {
                AsmClobber::VectorRegister(number - super::regfile::SIMD_BASE)
            } else {
                AsmClobber::Register(number)
            }
        }),
    }
}
