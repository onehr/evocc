//! The reservation table of a module (EvoIR 10.1.18) as the general registers
//! that allocation must not assign.

use crate::generic::allocation::AllocationTarget;
use crate::{MInst, RegClass, Target};

/// The bit mask (bit `n` is general register `n`) of the registers that
/// `names` reserve for `target`. A register that allocation never assigns
/// needs no reservation and sets no bit. A register that carries an argument
/// or a result cannot be reserved.
pub fn reserved_registers(target: Target, names: &[String]) -> Result<u32, String> {
    if names.is_empty() {
        return Ok(0);
    }
    match target.isa() {
        crate::Isa::Aarch64 => mask(
            &crate::isa::aarch64::allocation::Aarch64Allocation::for_target(target),
            names,
        ),
        crate::Isa::Riscv64 => mask(&crate::isa::riscv64::allocation::Riscv64Allocation, names),
        crate::Isa::X86_64 => mask(&crate::isa::x86_64::allocation::X86_64Allocation, names),
    }
}

fn mask<A: AllocationTarget<RegClass, MInst>>(target: &A, names: &[String]) -> Result<u32, String> {
    let abi = target.abi();
    let mut reserved = 0;
    for name in names {
        let number = match evocc_evoir::assembly_register_binding(&format!("r@{name}")) {
            Ok((_, Some(number))) if number < 32 => number,
            _ => {
                return Err(format!(
                    "the reserved register '{name}' is no general register"
                ))
            }
        };
        let assigned = target.candidates(RegClass::Gpr64, false).contains(&number)
            || target.candidates(RegClass::Gpr64, true).contains(&number);
        let named = |lists: &[crate::generic::register::RegisterList]| {
            lists
                .first()
                .is_some_and(|list| list.position(number).is_some())
        };
        if !assigned {
            continue;
        }
        if named(abi.argument_banks)
            || named(abi.result_banks)
            || abi.indirect_result == Some(number)
            || abi.result_overflow == Some(number)
        {
            return Err(format!(
                "the register {name} of a file-scope register variable carries an argument or a result"
            ));
        }
        reserved |= 1 << number;
    }
    Ok(reserved)
}
