//! The assembler spelling of each target: symbol and label prefixes, the
//! section directives, the producer note and the AArch64 page operands.

use crate::Target;

impl Target {
    /// Section 8: "symbols get the platform prefix (`_` on Darwin)".
    #[must_use]
    pub const fn symbol_prefix(self) -> &'static str {
        match self {
            Self::Darwin => "_",
            Self::Linux | Self::LinuxRiscv64 | Self::LinuxX86_64 => "",
        }
    }

    /// A label the assembler keeps out of the symbol table.
    pub(super) const fn label_prefix(self) -> &'static str {
        match self {
            Self::Darwin => "L",
            Self::Linux | Self::LinuxRiscv64 | Self::LinuxX86_64 => ".L",
        }
    }

    /// The producer note this backend leaves in the object.
    ///
    /// ELF keeps `.ident` strings in a `.comment` section that survives into
    /// a linked image, so an image can be asked which compiler produced the
    /// code inside it. Mach-O has no counterpart, so Darwin emits none.
    pub(crate) const fn producer_ident(self) -> Option<&'static str> {
        match self {
            Self::Darwin => None,
            Self::Linux => Some(concat!(
                ".ident \"EvoCC ",
                env!("CARGO_PKG_VERSION"),
                " aarch64-unknown-linux-gnu\""
            )),
            Self::LinuxRiscv64 => Some(concat!(
                ".ident \"EvoCC ",
                env!("CARGO_PKG_VERSION"),
                " riscv64-unknown-linux-gnu\""
            )),
            Self::LinuxX86_64 => Some(concat!(
                ".ident \"EvoCC ",
                env!("CARGO_PKG_VERSION"),
                " x86_64-unknown-linux-gnu\""
            )),
        }
    }

    pub(super) const fn text_section(self) -> &'static str {
        match self {
            Self::Darwin => ".section __TEXT,__text,regular,pure_instructions",
            Self::Linux | Self::LinuxRiscv64 | Self::LinuxX86_64 => ".text",
        }
    }

    pub(super) const fn data_section(self) -> &'static str {
        match self {
            Self::Darwin => ".section __DATA,__data",
            Self::Linux | Self::LinuxRiscv64 | Self::LinuxX86_64 => ".data",
        }
    }

    pub(super) const fn read_only_section(self) -> &'static str {
        match self {
            // __cstring can coalesce at embedded NULs; preserve the complete
            // object, including wide code units, in ordinary constant storage.
            Self::Darwin => ".section __TEXT,__const",
            Self::Linux | Self::LinuxRiscv64 | Self::LinuxX86_64 => {
                ".section .rodata,\"a\",%progbits"
            }
        }
    }

    /// Section 8's third data section: the one whose contents an object file
    /// does not store, only reserves.
    ///
    /// ELF spells it `.bss`. Mach-O has no directive of that name; the
    /// zero-filled section of `__DATA` is named the same way any other section
    /// is, with the `zerofill` attribute that tells the assembler to reserve
    /// the space instead of writing it.
    pub(super) const fn bss_section(self) -> &'static str {
        match self {
            Self::Darwin => ".section __DATA,__bss,zerofill",
            Self::Linux | Self::LinuxRiscv64 | Self::LinuxX86_64 => ".bss",
        }
    }

    /// The directive of a 64-bit data word. GNU as and the LLVM assembler for
    /// RISC-V both reject `.xword`.
    pub(super) const fn dword_directive(self) -> &'static str {
        match self {
            Self::Darwin | Self::Linux => ".xword",
            Self::LinuxRiscv64 | Self::LinuxX86_64 => ".quad",
        }
    }

    /// The name a target is selected by.
    #[must_use]
    pub const fn mnemonic(self) -> &'static str {
        match self {
            Self::Darwin => "darwin-arm64",
            Self::Linux => "linux-aarch64",
            Self::LinuxRiscv64 => "linux-riscv64",
            Self::LinuxX86_64 => "linux-x86_64",
        }
    }

    /// Read a target name.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "darwin-arm64" | "darwin" => Some(Self::Darwin),
            "linux-aarch64" | "linux" => Some(Self::Linux),
            "linux-riscv64" => Some(Self::LinuxRiscv64),
            "linux-x86_64" => Some(Self::LinuxX86_64),
            _ => None,
        }
    }

    /// Section 4: the page-relative pair, "`@f@FUNCPAGE` / `@f@FUNCPAGEOFF`
    /// for a function symbol. ELF ADRP's unmodified symbol operand requests
    /// the page relocation in both GNU as and LLVM's integrated assembler;
    /// the paired ADD uses `:lo12:`.
    pub(super) fn adrp_operand(self, symbol: &str, page: &str) -> String {
        match self {
            Self::Darwin => format!("{}{symbol}@{page}", self.symbol_prefix()),
            Self::Linux | Self::LinuxX86_64 => symbol.to_owned(),
            Self::LinuxRiscv64 => unreachable!("RISC-V64 code spells its own relocations"),
        }
    }

    pub(super) fn pageoff_operand(self, symbol: &str) -> String {
        match self {
            Self::Darwin => format!("{}{symbol}@PAGEOFF", self.symbol_prefix()),
            Self::Linux | Self::LinuxX86_64 => format!(":lo12:{symbol}"),
            Self::LinuxRiscv64 => unreachable!("RISC-V64 code spells its own relocations"),
        }
    }
}
