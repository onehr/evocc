//! RISC-V64 Linux userspace target facts (`docs/design/riscv64-linux.md`).

pub mod abi;
mod abi_tables;
pub mod allocation;
pub mod atomics;
mod constants;
pub mod emit;
pub mod encodings;
pub mod expansions;
mod flags;
mod floating;
pub(crate) mod half;
mod insts;
pub(crate) mod lower;
mod memory;
pub(crate) mod native;
pub(crate) mod quad;
pub mod regfile;
pub(crate) mod variadic;
mod vector;
