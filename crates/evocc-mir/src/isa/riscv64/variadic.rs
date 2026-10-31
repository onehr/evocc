//! The variable-argument forms of M3 (`docs/design/riscv64-linux.md`, Sections
//! 3.3 and 6).
//!
//! A `va_list` is one pointer to the next anonymous argument. A variadic
//! callee saves the integer registers that its named parameters leave
//! directly below its incoming stack arguments (`emit.rs`), so that the
//! pointer walks the registers and then the stack. `va_arg` is the walk of
//! the Apple convention, which AArch64 shares: align the pointer to 16 bytes
//! for a 16-byte type, read there, and advance by the eight-byte slots. The
//! caller put every anonymous argument in the integer convention.

use crate::isa::aarch64::lower::variadic::{lower_stack_va_arg, variadic_access_slot};
use crate::lower::*;

/// Lower `va_start`, `va_arg` and `va_end` for RISC-V64. `Ok(false)` leaves
/// the instruction to the shared rule.
pub(crate) fn lower_access(
    target: Target,
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    inst: &Inst,
) -> Result<bool, String> {
    let Inst::VaAccess(access) = inst else {
        return Ok(false);
    };
    if target.isa() != crate::Isa::Riscv64 {
        return Ok(false);
    }
    match &access.op {
        VariadicOp::Start => start(lowerer, insts, &access.list)?,
        VariadicOp::End => {}
        op => {
            let (slot, alignment) = variadic_access_slot(op)
                .ok_or_else(|| format!("a va_arg of {op:?} has no Section 6 procedure"))?;
            lower_stack_va_arg(lowerer, insts, access, slot, alignment)?;
        }
    }
    lowerer.address_preparation = AddressPreparation::default();
    Ok(true)
}

/// `va_start`: store the address of the first anonymous argument. The saved
/// registers end where the incoming stack arguments begin, so it is the
/// first saved register that no named parameter used, or else the first stack
/// word that no named parameter used.
fn start(lowerer: &mut Lowerer, insts: &mut Vec<MInst>, list: &Value) -> Result<(), String> {
    let (registers, _, stack_bytes) = lowerer
        .named_arguments
        .ok_or_else(|| "a va_start outside a variadic function".to_owned())?;
    let ap = lowerer.reg(list)?;
    let incoming = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::FrameAddress {
        dst: incoming,
        place: FramePlace::IncomingStack,
    });
    let saved = 8 * (8 - u64::from(registers));
    let first = if stack_bytes >= saved {
        lowerer.binary_imm(insts, BinOp::Add, incoming, stack_bytes - saved, Width::X)
    } else {
        lowerer.binary_imm(insts, BinOp::Sub, incoming, saved - stack_bytes, Width::X)
    };
    insts.push(MInst::Store {
        align: 0,
        src: first,
        base: ap,
        offset: 0,
        kind: StoreKind::P,
        volatile: false,
        mask: None,
        transport: false,
    });
    Ok(())
}
