//! RISC-V64 register pools for the shared allocator and its verifier.

use super::regfile;
use crate::generic::abi::AbiFacts;
use crate::generic::allocation::AllocationTarget;
use crate::generic::register::RegisterBank;
use crate::{MInst, RegClass};

/// The register pools of RV64GC under the LP64D table (`targets/riscv64`).
pub struct Riscv64Allocation;

impl AllocationTarget<RegClass, MInst> for Riscv64Allocation {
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
        &super::abi::LINUX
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
        regfile::GPR64_VIEW.spell(number)
    }
}
