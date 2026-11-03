//! Compatibility entry points for the independent shared allocation verifier.

use crate::{Allocated, MFunction, MTerm, Target};

pub use crate::generic::allocverify::VerifierRefusal;

/// Verify the existing target's allocated machine form without allocator facts.
///
/// As with `allocate`, the target-free entry point uses the Darwin ABI table.
pub fn verify_allocation(allocated: &Allocated) -> Result<(), VerifierRefusal> {
    verify_allocation_for(Target::Darwin, allocated)
}

/// Verify against the boundary and call-clobber facts of `target`'s ABI.
pub fn verify_allocation_for(target: Target, allocated: &Allocated) -> Result<(), VerifierRefusal> {
    verify_allocation_for_reserved(target, allocated, 0)
}

/// As [`verify_allocation_for`], and no value takes a general register of
/// `reserved` (the reservation table of the module).
pub fn verify_allocation_for_reserved(
    target: Target,
    allocated: &Allocated,
    reserved: u32,
) -> Result<(), VerifierRefusal> {
    crate::validate::validate_argument_placement_types(&allocated.input).map_err(|detail| {
        VerifierRefusal {
            code: "E4020",
            name: "allocation: verifier-refused",
            block: 0,
            detail,
        }
    })?;
    if target.isa() != crate::Isa::X86_64 && uses_ten_byte_access(&allocated.input) {
        return Err(VerifierRefusal {
            code: "E4009",
            name: "not-lowered: unsupported-form",
            block: 0,
            detail: "a ten-byte access is an x86-64 form".to_owned(),
        });
    }
    match target.isa() {
        crate::Isa::Aarch64 => crate::generic::allocverify::verify_allocation_reserved(
            &crate::isa::aarch64::allocation::Aarch64Allocation::for_target(target),
            allocated,
            reserved,
        ),
        crate::Isa::Riscv64 => crate::generic::allocverify::verify_allocation_reserved(
            &crate::isa::riscv64::allocation::Riscv64Allocation,
            allocated,
            reserved,
        ),
        crate::Isa::X86_64 => crate::generic::allocverify::verify_allocation_reserved(
            &crate::isa::x86_64::allocation::X86_64Allocation,
            allocated,
            reserved,
        ),
    }
}

/// Whether the function loads or stores ten bytes, the `long double` of x86-64.
fn uses_ten_byte_access(function: &MFunction) -> bool {
    function.blocks.iter().flat_map(|b| &b.insts).any(|inst| {
        matches!(
            inst,
            crate::MInst::Load {
                kind: crate::LoadKind::T,
                ..
            }
        ) || matches!(
            inst,
            crate::MInst::Store {
                kind: crate::StoreKind::T,
                ..
            }
        )
    })
}

/// Bind the retained input to the caller's actual pre-allocation program.
/// Native entry points use this form: an allocation cannot replace both sides
/// of the comparison and certify a different program.
pub fn verify_allocation_against(
    target: Target,
    input: &MFunction,
    allocated: &Allocated,
) -> Result<(), VerifierRefusal> {
    verify_allocation_against_reserved(target, input, allocated, 0)
}

/// As [`verify_allocation_against`], with the registers of the reservation table.
pub fn verify_allocation_against_reserved(
    target: Target,
    input: &MFunction,
    allocated: &Allocated,
    reserved: u32,
) -> Result<(), VerifierRefusal> {
    if &allocated.input != input {
        return Err(VerifierRefusal {
            code: "E4020",
            name: "allocation: verifier-refused",
            block: 0,
            detail: "retained allocation input differs from the caller's program".into(),
        });
    }
    verify_allocation_for_reserved(target, allocated, reserved)
}

/// Preserve the existing constant terminator query.
#[must_use]
pub const fn is_exit(term: &MTerm) -> bool {
    crate::isa::aarch64::insts::is_exit(term)
}
