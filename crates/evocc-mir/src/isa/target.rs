pub use evocc_types::Isa;
use evocc_types::{ObjectFormat, OperatingSystem, TargetPlatform};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Target {
    #[default]
    Darwin,
    Linux,
    /// RV64GC with the LP64D convention (`docs/design/riscv64-linux.md`).
    LinuxRiscv64,
    LinuxX86_64,
}

/// Which symbol table an `adrp`/`add` pair names. A thread-local pair names
/// the general-dynamic entry of a TLS object, which only RISC-V64 forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SymbolKind {
    Global,
    Function,
    ThreadLocal,
}

impl Target {
    pub(crate) const fn integer_directive(self, bits: u16) -> &'static str {
        match (self.isa(), bits) {
            (_, 8) => ".byte",
            (Isa::X86_64, 16) => ".short",
            (Isa::X86_64, 32) => ".long",
            (Isa::X86_64, 64) => ".quad",
            (Isa::Aarch64 | Isa::Riscv64, 16) => ".hword",
            (Isa::Aarch64 | Isa::Riscv64, 32) => ".word",
            (Isa::Aarch64, 64) => ".xword",
            (Isa::Riscv64, 64) => ".quad",
            _ => unreachable!(),
        }
    }

    pub const fn platform(self) -> TargetPlatform {
        match self {
            Self::Darwin => TargetPlatform::Aarch64AppleDarwin,
            Self::Linux => TargetPlatform::Aarch64UnknownLinuxGnu,
            Self::LinuxRiscv64 => TargetPlatform::Riscv64UnknownLinuxGnu,
            Self::LinuxX86_64 => TargetPlatform::X86_64UnknownLinuxGnu,
        }
    }

    pub const fn isa(self) -> Isa {
        self.platform().isa()
    }

    pub const fn is_elf(self) -> bool {
        matches!(self.platform().object_format(), ObjectFormat::Elf)
    }

    pub const fn is_darwin(self) -> bool {
        matches!(self.platform().operating_system(), OperatingSystem::Darwin)
    }

    pub const fn is_linux(self) -> bool {
        matches!(self.platform().operating_system(), OperatingSystem::Linux)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum LoweringAbi {
    Aarch64(&'static super::aarch64::abi::Aarch64Abi),
    X86_64(&'static super::x86_64::abi::X86_64Abi),
}

impl LoweringAbi {
    pub(crate) fn for_target(target: Target) -> Self {
        match target {
            Target::Darwin => Self::Aarch64(&super::aarch64::abi::DARWIN),
            Target::Linux => Self::Aarch64(&super::aarch64::abi::LINUX),
            // RISC-V64 places its calls and entry arguments itself; the shared
            // lowering reads this value for the register counts only.
            Target::LinuxRiscv64 => Self::Aarch64(&super::riscv64::abi::SHARED_LOWERING),
            Target::LinuxX86_64 => Self::X86_64(&super::x86_64::abi::LINUX),
        }
    }

    /// The instruction set whose register names an `asm` clobber spells.
    /// RISC-V64 lowers through the AArch64 value; the names of its registers
    /// come from the scope of its lowering (`isa::riscv64::quad::scope`).
    pub(crate) fn register_names(self) -> Isa {
        match self {
            Self::Aarch64(_) => Isa::Aarch64,
            Self::X86_64(_) => Isa::X86_64,
        }
    }

    pub(crate) fn facts(self) -> &'static crate::generic::abi::AbiFacts {
        match self {
            Self::Aarch64(abi) => &abi.facts,
            Self::X86_64(abi) => &abi.facts,
        }
    }

    pub(crate) fn general_arguments(self) -> usize {
        self.facts().argument_banks[0].count()
    }
    pub(crate) fn general_results(self) -> usize {
        self.facts().result_banks[0].count()
    }
    pub(crate) fn record_register_bytes(self) -> u64 {
        match self {
            Self::Aarch64(abi) => abi.record_register_bytes,
            Self::X86_64(abi) => abi.record_register_bytes,
        }
    }
    pub(crate) fn aarch64(self) -> Result<&'static super::aarch64::abi::Aarch64Abi, String> {
        match self {
            Self::Aarch64(abi) => Ok(abi),
            Self::X86_64(_) => Err("AAPCS64 variadic lowering does not apply to x86-64".into()),
        }
    }
}
