//! The address of a thread-local object on x86-64 Linux (design Section 3.8).
//! As on AArch64, one `asm` with a template per model writes the sequence, so
//! that the allocator sees the clobbers of the call that the sequence makes.

use super::*;
use crate::{AsmBody, AsmClobber, AsmConstraint, AsmDirection, AsmOperand, AsmValue, RegClass};
use evocc_evoir::TlsModel;

/// The number of `%rax` in the register file.
const RAX: u8 = 0;

/// The registers that a call destroys, except the one that holds the result,
/// and the flags and memory.
fn clobbers(lowerer: &Lowerer, result: u8) -> Vec<AsmClobber> {
    let simd_base = crate::linscan::SIMD_BASE;
    let mut clobbers = vec![AsmClobber::Flags, AsmClobber::Memory];
    for &register in lowerer.abi.facts().call_clobbers {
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

/// Lower `tls_addr` on x86-64 Linux, following GCC 14. Local-exec and
/// initial-exec read the thread pointer at `%fs:0`. General-dynamic is the 16
/// bytes of padded instructions that `ld` rewrites in an executable (psABI
/// 3.4.3), and local-dynamic is the 12 bytes without padding; both leave the
/// address in `%rax`.
pub(super) fn lower(
    _target: Target,
    signatures: &Signatures<'_>,
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    access: &evocc_evoir::TlsAddress,
) -> Result<(), String> {
    let symbol = &access.symbol;
    let model = signatures
        .tls
        .iter()
        .find(|s| s.symbol == *symbol)
        .ok_or("missing TLS symbol")?
        .model;
    // The template, and whether a call leaves the result in `%rax`.
    let (template, call) = match model {
        TlsModel::LocalExec => (format!("movq %%fs:0, %0\naddq ${symbol}@tpoff, %0"), false),
        TlsModel::InitialExec => (
            format!("movq {symbol}@gottpoff(%%rip), %0\naddq %%fs:0, %0"),
            false,
        ),
        TlsModel::GeneralDynamic => (
            format!(
                "data16 leaq {symbol}@tlsgd(%%rip), %%rdi\n.value 0x6666\nrex64\ncall __tls_get_addr@PLT"
            ),
            true,
        ),
        TlsModel::LocalDynamic => (
            format!(
                "leaq {symbol}@tlsld(%%rip), %%rdi\ncall __tls_get_addr@PLT\naddq ${symbol}@dtpoff, %%rax"
            ),
            true,
        ),
    };
    let dst = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::Asm(AsmBody {
        template,
        volatile: true,
        outputs: vec![AsmOperand {
            constraint: AsmConstraint::Register(AsmDirection::Write),
            fixed_register: call.then_some(RAX),
            name: None,
            value: AsmValue::Reg(dst),
        }],
        inputs: vec![],
        clobbers: if call {
            clobbers(lowerer, RAX)
        } else {
            vec![AsmClobber::Flags]
        },
    }));
    lowerer.bind(&access.result, dst);
    Ok(())
}
