//! The RISC-V64 register names that an `asm` binding or clobber spells
//! (Section 3.11). EvoIR spells a register by its ABI name. A name stands for
//! the number of its register in the hardware encoding; the SIMD bank starts
//! at 64, as for AArch64 and x86-64.

const GPR: [&str; 32] = [
    "zero", "ra", "sp", "gp", "tp", "t0", "t1", "t2", "s0", "s1", "a0", "a1", "a2", "a3", "a4",
    "a5", "a6", "a7", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11", "t3", "t4",
    "t5", "t6",
];
const FPR: [&str; 32] = [
    "ft0", "ft1", "ft2", "ft3", "ft4", "ft5", "ft6", "ft7", "fs0", "fs1", "fa0", "fa1", "fa2",
    "fa3", "fa4", "fa5", "fa6", "fa7", "fs2", "fs3", "fs4", "fs5", "fs6", "fs7", "fs8", "fs9",
    "fs10", "fs11", "ft8", "ft9", "ft10", "ft11",
];
const SIMD_BASE: u8 = 64;
/// The registers that allocation can assign, and `ra`, which every prologue
/// saves. `zero`, `sp`, `gp`, `tp`, `t0` to `t3` and `s0` are reserved, and
/// so are `ft10` and `ft11`.
const BINDABLE_GPR: [u8; 23] = [
    1, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 29, 30, 31,
];
const BINDABLE_FPR: u8 = 30;
/// The number of `sp`, which no clobber names, as `sp` of AArch64 is none.
const STACK_POINTER: u8 = 2;

fn index(table: &[&str], name: &str) -> Option<u8> {
    table
        .iter()
        .position(|candidate| *candidate == name)
        .and_then(|at| u8::try_from(at).ok())
}

/// The register of an ABI name.
pub(super) fn register(name: &str) -> Option<u8> {
    index(&GPR, name)
        .or_else(|| index(&FPR, name).map(|number| SIMD_BASE + number))
        .filter(|number| *number != STACK_POINTER)
}

/// The register that an operand binds by name: a register that allocation
/// can assign, or `ra`. The error says why a name that exists is refused.
pub(super) fn binding(name: &str) -> Option<Result<u8, ()>> {
    let number = register(name)?;
    let bindable = if number >= SIMD_BASE {
        number - SIMD_BASE < BINDABLE_FPR
    } else {
        BINDABLE_GPR.contains(&number)
    };
    Some(if bindable { Ok(number) } else { Err(()) })
}

/// The ABI name of a name as GCC 14 spells it for RISC-V64: the ABI name
/// itself, or `x0` to `x31` and `f0` to `f31` by number. `fp` is not a name
/// of GCC 14.
pub(super) fn abi_name(name: &str) -> Option<&'static str> {
    let numbered = |prefix: char, table: &[&'static str; 32]| {
        let digits = name.strip_prefix(prefix)?;
        if !digits.bytes().all(|byte| byte.is_ascii_digit())
            || digits.is_empty()
            || (digits.len() > 1 && digits.starts_with('0'))
        {
            return None;
        }
        digits
            .parse::<usize>()
            .ok()
            .and_then(|number| table.get(number).copied())
    };
    GPR.iter()
        .chain(&FPR)
        .copied()
        .find(|candidate| *candidate == name)
        .or_else(|| numbered('x', &GPR))
        .or_else(|| numbered('f', &FPR))
}
