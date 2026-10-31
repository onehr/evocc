pub use evocc_types::Isa;
use evocc_types::{ObjectFormat, OperatingSystem, TargetPlatform};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Target {
    #[default]
    Darwin,
    Linux,
    LinuxX86_64,
}

impl Target {
    pub(crate) const fn integer_directive(self, bits: u16) -> &'static str {
        match (self.isa(), bits) {
            (_, 8) => ".byte",
            (Isa::X86_64, 16) => ".short",
            (Isa::X86_64, 32) => ".long",
            (Isa::X86_64, 64) => ".quad",
            (Isa::Aarch64, 16) => ".hword",
            (Isa::Aarch64, 32) => ".word",
            (Isa::Aarch64, 64) => ".xword",
            _ => unreachable!(),
        }
    }

    pub const fn platform(self) -> TargetPlatform {
        match self {
            Self::Darwin => TargetPlatform::Aarch64AppleDarwin,
            Self::Linux => TargetPlatform::Aarch64UnknownLinuxGnu,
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
            Target::LinuxX86_64 => Self::X86_64(&super::x86_64::abi::LINUX),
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

impl Target {
    /// Section 8: "symbols get the platform prefix (`_` on Darwin)".
    #[must_use]
    pub const fn symbol_prefix(self) -> &'static str {
        match self {
            Self::Darwin => "_",
            Self::Linux | Self::LinuxX86_64 => "",
        }
    }

    /// A label the assembler keeps out of the symbol table.
    pub(crate) const fn label_prefix(self) -> &'static str {
        match self {
            Self::Darwin => "L",
            Self::Linux | Self::LinuxX86_64 => ".L",
        }
    }

    /// ELF retains the producer note in `.comment`; Mach-O has no counterpart.
    pub(crate) const fn producer_ident(self) -> Option<&'static str> {
        match self {
            Self::Darwin => None,
            Self::Linux => Some(concat!(
                ".ident \"EvoCC ",
                env!("CARGO_PKG_VERSION"),
                " aarch64-unknown-linux-gnu\""
            )),
            Self::LinuxX86_64 => Some(concat!(
                ".ident \"EvoCC ",
                env!("CARGO_PKG_VERSION"),
                " x86_64-unknown-linux-gnu\""
            )),
        }
    }

    pub(crate) const fn text_section(self) -> &'static str {
        match self {
            Self::Darwin => ".section __TEXT,__text,regular,pure_instructions",
            Self::Linux | Self::LinuxX86_64 => ".text",
        }
    }

    pub(crate) const fn data_section(self) -> &'static str {
        match self {
            Self::Darwin => ".section __DATA,__data",
            Self::Linux | Self::LinuxX86_64 => ".data",
        }
    }

    pub(crate) const fn read_only_section(self) -> &'static str {
        match self {
            // __cstring can coalesce at embedded NULs; preserve the complete
            // object, including wide code units, in ordinary constant storage.
            Self::Darwin => ".section __TEXT,__const",
            Self::Linux | Self::LinuxX86_64 => ".section .rodata,\"a\",%progbits",
        }
    }

    /// Section 8's third data section: the one whose contents an object file
    /// does not store, only reserves.
    ///
    /// ELF spells it `.bss`. Mach-O has no directive of that name; the
    /// zero-filled section of `__DATA` is named the same way any other section
    /// is, with the `zerofill` attribute that tells the assembler to reserve
    /// the space instead of writing it.
    pub(crate) const fn bss_section(self) -> &'static str {
        match self {
            Self::Darwin => ".section __DATA,__bss,zerofill",
            Self::Linux | Self::LinuxX86_64 => ".bss",
        }
    }

    /// The name a target is selected by.
    #[must_use]
    pub const fn mnemonic(self) -> &'static str {
        match self {
            Self::Darwin => "darwin-arm64",
            Self::Linux => "linux-aarch64",
            Self::LinuxX86_64 => "linux-x86_64",
        }
    }

    /// Read a target name.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "darwin-arm64" | "darwin" => Some(Self::Darwin),
            "linux-aarch64" | "linux" => Some(Self::Linux),
            "linux-x86_64" => Some(Self::LinuxX86_64),
            _ => None,
        }
    }

    /// Section 4: the page-relative pair, "`@f@FUNCPAGE` / `@f@FUNCPAGEOFF`
    /// for a function symbol. ELF ADRP's unmodified symbol operand requests
    /// the page relocation in both GNU as and LLVM's integrated assembler;
    /// the paired ADD uses `:lo12:`.
    pub(crate) fn adrp_operand(self, symbol: &str, page: &str) -> String {
        match self {
            Self::Darwin => format!("{}{symbol}@{page}", self.symbol_prefix()),
            Self::Linux | Self::LinuxX86_64 => symbol.to_owned(),
        }
    }

    pub(crate) fn pageoff_operand(self, symbol: &str) -> String {
        match self {
            Self::Darwin => format!("{}{symbol}@PAGEOFF", self.symbol_prefix()),
            Self::Linux | Self::LinuxX86_64 => format!(":lo12:{symbol}"),
        }
    }
}
