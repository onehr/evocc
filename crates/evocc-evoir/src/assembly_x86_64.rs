//! The x86-64 register names that an `asm` binding or clobber spells
//! (Section 3.11). A name stands for the number of its register in the
//! hardware encoding; the SIMD bank starts at 64, as for AArch64.

const GPR64: [&str; 16] = [
    "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13",
    "r14", "r15",
];
const GPR32: [&str; 16] = [
    "eax", "ecx", "edx", "ebx", "esp", "ebp", "esi", "edi", "r8d", "r9d", "r10d", "r11d", "r12d",
    "r13d", "r14d", "r15d",
];
const GPR16: [&str; 16] = [
    "ax", "cx", "dx", "bx", "sp", "bp", "si", "di", "r8w", "r9w", "r10w", "r11w", "r12w", "r13w",
    "r14w", "r15w",
];
const GPR8: [&str; 16] = [
    "al", "cl", "dl", "bl", "spl", "bpl", "sil", "dil", "r8b", "r9b", "r10b", "r11b", "r12b",
    "r13b", "r14b", "r15b",
];
const HIGH8: [&str; 4] = ["ah", "ch", "dh", "bh"];
const SIMD_BASE: u8 = 64;
const SIMD_COUNT: u8 = 16;
/// The registers that allocation can assign (`rsp`, `rbp`, `r10`, `r11`,
/// `xmm14` and `xmm15` are reserved).
const BINDABLE_GPR: [u8; 12] = [6, 7, 8, 9, 0, 2, 1, 3, 12, 13, 14, 15];
const BINDABLE_SIMD: u8 = 14;

fn index(table: &[&str], name: &str) -> Option<u8> {
    table
        .iter()
        .position(|candidate| *candidate == name)
        .and_then(|at| u8::try_from(at).ok())
}

/// The number of `rsp`, which no clobber names, as `sp` of AArch64 is none.
const STACK_POINTER: u8 = 4;

/// The register of a name in any width, including the high byte `ah`.
pub(super) fn register(name: &str) -> Option<u8> {
    [&GPR64, &GPR32, &GPR16, &GPR8]
        .into_iter()
        .find_map(|table| index(table, name))
        .or_else(|| index(&HIGH8, name))
        .or_else(|| {
            name.strip_prefix("xmm")
                .filter(|digits| !digits.starts_with('0') || *digits == "0")
                .and_then(|digits| digits.parse::<u8>().ok())
                .filter(|number| *number < SIMD_COUNT)
                .map(|number| SIMD_BASE + number)
        })
        .filter(|number| *number != STACK_POINTER)
}

/// The name that a register variable binds: the 64-bit name of a general
/// register, `xmmN` for a vector register. The high bytes name no register
/// that an operand can hold.
pub(super) fn binding_name(name: &str) -> Option<String> {
    if HIGH8.contains(&name) {
        return None;
    }
    let number = register(name)?;
    Some(if number >= SIMD_BASE {
        format!("xmm{}", number - SIMD_BASE)
    } else {
        GPR64[usize::from(number)].to_owned()
    })
}

/// The register that an operand binds by name: a 64-bit register that
/// allocation can assign, or an `xmm` register below `xmm14`. The error says
/// why a name that exists is refused.
pub(super) fn binding(name: &str) -> Option<Result<u8, ()>> {
    let number = index(&GPR64, name).or_else(|| {
        register(name)
            .filter(|number| *number >= SIMD_BASE)
            .filter(|_| name.starts_with("xmm"))
    })?;
    let bindable = if number >= SIMD_BASE {
        number - SIMD_BASE < BINDABLE_SIMD
    } else {
        BINDABLE_GPR.contains(&number)
    };
    Some(if bindable { Ok(number) } else { Err(()) })
}
