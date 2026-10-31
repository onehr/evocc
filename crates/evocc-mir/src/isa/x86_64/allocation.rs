use super::{abi::LINUX, expansions, regfile};
use crate::generic::abi::AbiFacts;
use crate::generic::allocation::AllocationTarget;
use crate::generic::register::RegisterBank;
use crate::{MInst, RegClass};

pub struct X86_64Allocation;

impl AllocationTarget<RegClass, MInst> for X86_64Allocation {
    fn bank(&self, class: RegClass) -> RegisterBank {
        if class.is_simd() {
            regfile::SIMD_BANK
        } else {
            regfile::GPR_BANK
        }
    }

    fn candidates(&self, class: RegClass, across_call: bool) -> &'static [u8] {
        match (class.is_simd(), across_call) {
            (true, true) => &regfile::SIMD_ACROSS_CALL,
            (true, false) => &regfile::SIMD_CALLER_SAVED,
            (false, true) => &regfile::CALLEE_SAVED,
            (false, false) => &regfile::GPR_ALLOCATABLE,
        }
    }

    fn abi(&self) -> &AbiFacts {
        &LINUX.facts
    }

    fn cycle_scratch(&self, class: RegClass) -> u8 {
        if class.is_simd() {
            regfile::SIMD_SCRATCH
        } else {
            regfile::SCRATCH
        }
    }

    fn flags_assignment_tag(&self) -> u8 {
        regfile::FLAGS_ASSIGNMENT_TAG
    }

    fn fixed_assembly_registers(&self) -> &'static [u8] {
        &regfile::FIXED_ASM
    }

    fn clobber_classes(&self) -> &'static [RegClass] {
        &[RegClass::Gpr32, RegClass::Gpr64]
    }

    fn fixed_binding_spelling(&self, number: u8) -> String {
        if regfile::SIMD_BANK.contains(number) {
            regfile::SIMD128_VIEW.spell(number)
        } else {
            regfile::GPR64_VIEW.spell(number)
        }
    }

    fn instruction_clobbers(&self, inst: &MInst) -> &'static [u8] {
        expansions::clobbers(inst)
    }
}
