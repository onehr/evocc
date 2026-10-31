//! The assembler spelling of each target: symbol and label prefixes, the
//! section directives, the producer note and the AArch64 page operands.

use crate::Target;
use evocc_evoir::Module;
use std::fmt::Write as _;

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
    pub(crate) const fn label_prefix(self) -> &'static str {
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

    pub(crate) const fn text_section(self) -> &'static str {
        match self {
            Self::Darwin => ".section __TEXT,__text,regular,pure_instructions",
            Self::Linux | Self::LinuxRiscv64 | Self::LinuxX86_64 => ".text",
        }
    }

    pub(crate) const fn data_section(self) -> &'static str {
        match self {
            Self::Darwin => ".section __DATA,__data",
            Self::Linux | Self::LinuxRiscv64 | Self::LinuxX86_64 => ".data",
        }
    }

    pub(crate) const fn read_only_section(self) -> &'static str {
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
    pub(crate) const fn bss_section(self) -> &'static str {
        match self {
            Self::Darwin => ".section __DATA,__bss,zerofill",
            Self::Linux | Self::LinuxRiscv64 | Self::LinuxX86_64 => ".bss",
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
    pub(crate) fn adrp_operand(self, symbol: &str, page: &str) -> String {
        match self {
            Self::Darwin => format!("{}{symbol}@{page}", self.symbol_prefix()),
            Self::Linux | Self::LinuxX86_64 => symbol.to_owned(),
            Self::LinuxRiscv64 => unreachable!("RISC-V64 code spells its own relocations"),
        }
    }

    pub(crate) fn pageoff_operand(self, symbol: &str) -> String {
        match self {
            Self::Darwin => format!("{}{symbol}@PAGEOFF", self.symbol_prefix()),
            Self::Linux | Self::LinuxX86_64 => format!(":lo12:{symbol}"),
            Self::LinuxRiscv64 => unreachable!("RISC-V64 code spells its own relocations"),
        }
    }
}

pub(super) fn emit_lifecycle(text: &mut String, target: Target, module: &Module) {
    let prefix = target.symbol_prefix();
    for r in &module.lifecycle {
        let section = match (target, r.phase) {
            (
                Target::Linux | Target::LinuxX86_64 | Target::LinuxRiscv64,
                evocc_evoir::LifecyclePhase::Constructor,
            ) => {
                format!(".section .init_array.{:05},\"aw\",%init_array", r.priority)
            }
            (
                Target::Linux | Target::LinuxX86_64 | Target::LinuxRiscv64,
                evocc_evoir::LifecyclePhase::Destructor,
            ) => {
                format!(".section .fini_array.{:05},\"aw\",%fini_array", r.priority)
            }
            (Target::Darwin, evocc_evoir::LifecyclePhase::Constructor) => {
                ".section __DATA,__mod_init_func,mod_init_funcs".into()
            }
            (Target::Darwin, evocc_evoir::LifecyclePhase::Destructor) => {
                ".section __DATA,__mod_term_func,mod_term_funcs".into()
            }
        };
        let _ = writeln!(
            text,
            "\n{section}\n.p2align 3\n{} {prefix}{}",
            target.integer_directive(64),
            r.function
        );
    }
    if !module.lifecycle.is_empty() {
        let _ = writeln!(text, "{}", target.text_section());
    }
}
