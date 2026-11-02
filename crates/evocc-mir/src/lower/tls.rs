//! The address of a thread-local object on x86-64 Linux (design Section 3.8)
//! and on Darwin. As on AArch64 Linux, one `asm` with a template per model
//! writes the sequence, so that the allocator sees the clobbers of the call
//! that the sequence makes.

use super::*;
use crate::{AsmBody, AsmClobber, AsmConstraint, AsmDirection, AsmOperand, AsmValue, RegClass};
use evocc_evoir::TlsModel;

/// The register that holds the address after the call: `%rax` and `x0`.
const RESULT: u8 = 0;
/// The link register, which the call of Darwin writes.
const LINK: u8 = 30;

/// The registers that a call destroys, except the one that holds the result,
/// and the flags and memory.
fn clobbers(lowerer: &Lowerer, result: u8, more: &[u8]) -> Vec<AsmClobber> {
    let simd_base = crate::linscan::SIMD_BASE;
    let mut clobbers = vec![AsmClobber::Flags, AsmClobber::Memory];
    for &register in lowerer.abi.facts().call_clobbers.iter().chain(more) {
        if register == result {
            continue;
        }
        clobbers.push(if register >= simd_base {
            AsmClobber::VectorRegister(register - simd_base)
        } else {
            AsmClobber::Register(register)
        });
    }
    clobbers
}

/// Lower `tls_addr`. x86-64 Linux follows GCC 14. Local-exec and initial-exec
/// read the thread pointer at `%fs:0`. General-dynamic is the 16 bytes of
/// padded instructions that `ld` rewrites in an executable (psABI 3.4.3), and
/// local-dynamic is the 12 bytes without padding; both leave the address in
/// `%rax`. Darwin follows Apple clang: it loads the descriptor of the
/// variable through `@TLVPPAGE` and calls its thunk, which returns the address
/// in `x0`. The thunk of Apple preserves more registers than a call does, but
/// EvoCC treats it as an ordinary call.
pub(super) fn lower(
    target: Target,
    signatures: &Signatures<'_>,
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    access: &evocc_evoir::TlsAddress,
) -> Result<(), String> {
    let symbol = &access.symbol;
    if target == Target::Darwin {
        let name = format!("{}{symbol}", target.symbol_prefix());
        let template = format!(
            "adrp x0, {name}@TLVPPAGE\nldr x0, [x0, {name}@TLVPPAGEOFF]\nldr x1, [x0]\nblr x1"
        );
        address(lowerer, insts, access, template, Some(&[LINK]));
        return Ok(());
    }
    let model = signatures
        .tls
        .iter()
        .find(|s| s.symbol == *symbol)
        .ok_or("missing TLS symbol")?
        .model;
    let (template, call) = match model {
        TlsModel::LocalExec => (format!("movq %%fs:0, %0\naddq ${symbol}@tpoff, %0"), None),
        TlsModel::InitialExec => (
            format!("movq {symbol}@gottpoff(%%rip), %0\naddq %%fs:0, %0"),
            None,
        ),
        TlsModel::GeneralDynamic => (
            format!(
                "data16 leaq {symbol}@tlsgd(%%rip), %%rdi\n.value 0x6666\nrex64\ncall __tls_get_addr@PLT"
            ),
            Some(&[][..]),
        ),
        TlsModel::LocalDynamic => (
            format!(
                "leaq {symbol}@tlsld(%%rip), %%rdi\ncall __tls_get_addr@PLT\naddq ${symbol}@dtpoff, %%rax"
            ),
            Some(&[][..]),
        ),
    };
    address(lowerer, insts, access, template, call);
    Ok(())
}

/// One `asm` that defines the address. With `call`, the address arrives in
/// the result register of the call, and `call` names the registers that the
/// sequence destroys besides those of a call.
fn address(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    access: &evocc_evoir::TlsAddress,
    template: String,
    call: Option<&[u8]>,
) {
    let dst = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::Asm(AsmBody {
        template,
        volatile: true,
        outputs: vec![AsmOperand {
            constraint: AsmConstraint::Register(AsmDirection::Write),
            fixed_register: call.map(|_| RESULT),
            name: None,
            value: AsmValue::Reg(dst),
        }],
        inputs: vec![],
        clobbers: call.map_or_else(
            || vec![AsmClobber::Flags],
            |more| clobbers(lowerer, RESULT, more),
        ),
    }));
    lowerer.bind(&access.result, dst);
}
