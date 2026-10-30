//! The LP64D facts of `targets/riscv64/abi-linux`.

pub use super::abi_tables::{
    LINUX, LINUX_ALIGNED_RECORD_PAIR_ROUNDING, LINUX_DIGEST, LINUX_RECORD_REGISTER_BYTES,
};
use crate::isa::aarch64::abi::{Aarch64Abi, VaListLayout};

/// The ABI value of the shared lowering for a RISC-V64 function. Its type is
/// the one that the lowering holds, but no AArch64 classifier rule applies:
/// `lower/riscv64.rs` places calls and entry arguments, and records and
/// variadic forms are refused before lowering. A pointer `va_list` has no
/// field offsets.
pub const SHARED_LOWERING: Aarch64Abi = Aarch64Abi {
    facts: LINUX,
    record_register_bytes: LINUX_RECORD_REGISTER_BYTES,
    aligned_record_pair_rounding: LINUX_ALIGNED_RECORD_PAIR_ROUNDING,
    va_list: VaListLayout {
        stack: 0,
        general_top: 0,
        vector_top: 0,
        general_offset: 0,
        vector_offset: 0,
    },
};
