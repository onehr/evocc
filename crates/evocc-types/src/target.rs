use crate::TargetDataLayout;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Isa {
    Aarch64,
    Riscv64,
}

impl Isa {
    /// The instruction of a C fence. On RISC-V an acquire fence orders
    /// earlier loads before later accesses, and every other order is a full
    /// fence.
    pub const fn memory_barrier(self, acquire_only: bool) -> &'static str {
        match (self, acquire_only) {
            (Self::Aarch64, true) => "dmb ishld",
            (Self::Aarch64, false) => "dmb ish",
            (Self::Riscv64, true) => "fence r,rw",
            (Self::Riscv64, false) => "fence rw,rw",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OperatingSystem {
    Darwin,
    Linux,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectFormat {
    MachO,
    Elf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetPlatform {
    Aarch64UnknownLinuxGnu,
    Aarch64AppleDarwin,
    Riscv64UnknownLinuxGnu,
}

impl TargetPlatform {
    pub fn parse(triple: &str) -> Option<Self> {
        match triple {
            "aarch64-unknown-linux-gnu" => Some(Self::Aarch64UnknownLinuxGnu),
            "aarch64-apple-darwin" => Some(Self::Aarch64AppleDarwin),
            "riscv64-unknown-linux-gnu" => Some(Self::Riscv64UnknownLinuxGnu),
            _ => None,
        }
    }

    pub const fn isa(self) -> Isa {
        match self {
            Self::Aarch64UnknownLinuxGnu | Self::Aarch64AppleDarwin => Isa::Aarch64,
            Self::Riscv64UnknownLinuxGnu => Isa::Riscv64,
        }
    }

    pub const fn operating_system(self) -> OperatingSystem {
        match self {
            Self::Aarch64UnknownLinuxGnu | Self::Riscv64UnknownLinuxGnu => OperatingSystem::Linux,
            Self::Aarch64AppleDarwin => OperatingSystem::Darwin,
        }
    }

    pub const fn object_format(self) -> ObjectFormat {
        match self {
            Self::Aarch64UnknownLinuxGnu | Self::Riscv64UnknownLinuxGnu => ObjectFormat::Elf,
            Self::Aarch64AppleDarwin => ObjectFormat::MachO,
        }
    }

    pub const fn layout(self) -> TargetDataLayout {
        match self {
            Self::Aarch64UnknownLinuxGnu => TargetDataLayout::aarch64_unknown_linux_gnu(),
            Self::Aarch64AppleDarwin => TargetDataLayout::aarch64_apple_darwin(),
            Self::Riscv64UnknownLinuxGnu => TargetDataLayout::riscv64_unknown_linux_gnu(),
        }
    }

    pub const fn evoir_layout_key(self) -> &'static str {
        match self {
            Self::Aarch64UnknownLinuxGnu => {
                "aarch64-unknown-linux-gnu/evoir-layout-v4-hfa-natural-alignment\n"
            }
            Self::Aarch64AppleDarwin => {
                "aarch64-apple-darwin/evoir-layout-v1-long-double-binary64\n"
            }
            Self::Riscv64UnknownLinuxGnu => {
                "riscv64-unknown-linux-gnu/evoir-layout-v1-lp64d-pointer-va-list\n"
            }
        }
    }
}

impl TargetDataLayout {
    /// RV64GC with the LP64D convention, as GCC 14 lays it out
    /// (`docs/design/riscv64-linux.md`, Section 3.2): an unsigned plain
    /// `char`, a signed `int` `wchar_t`, a pointer `va_list` and binary128
    /// `long double`. A narrow integer argument or result is extended by its
    /// type to 32 bits.
    #[must_use]
    pub const fn riscv64_unknown_linux_gnu() -> Self {
        Self {
            platform: TargetPlatform::Riscv64UnknownLinuxGnu,
            short_wchar: false,
            int_wchar: true,
            signed_char: false,
            pointer_va_list: true,
            anonymous_on_stack: false,
            binary64_long_double: false,
            narrow_call_extension: true,
            sixteen_byte_lock_free: false,
            power_of_two_atomics: false,
            clang_atomic_builtins: false,
            compiler_rt_complex: false,
            long_long_masks: false,
            bfloat16_constants: false,
            mixed_half_composites: false,
            clang_extensions: false,
        }
    }

    pub const fn platform(&self) -> TargetPlatform {
        self.platform
    }

    pub const fn isa(&self) -> Isa {
        self.platform.isa()
    }

    pub const fn anonymous_arguments_on_stack(&self) -> bool {
        self.anonymous_on_stack
    }

    pub const fn va_list_is_pointer(&self) -> bool {
        self.pointer_va_list
    }

    pub const fn with_variadic_abi(
        mut self,
        pointer_va_list: bool,
        anonymous_on_stack: bool,
    ) -> Self {
        self.pointer_va_list = pointer_va_list;
        self.anonymous_on_stack = anonymous_on_stack;
        self
    }
}
