use super::{DriverOptions, DARWIN_TARGET, SUPPORTED_TARGET};

/// The RISC-V64 command-line options.
#[path = "riscv64.rs"]
pub(super) mod riscv64;

pub(super) const RISCV64_TARGET: &str = "riscv64-unknown-linux-gnu";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DriverTarget {
    Aarch64UnknownLinuxGnu,
    Aarch64AppleDarwin,
    Riscv64UnknownLinuxGnu,
}

impl DriverTarget {
    pub(super) fn parse(triple: &str) -> Result<Self, String> {
        match triple {
            SUPPORTED_TARGET => Ok(Self::Aarch64UnknownLinuxGnu),
            DARWIN_TARGET => Ok(Self::Aarch64AppleDarwin),
            RISCV64_TARGET => Ok(Self::Riscv64UnknownLinuxGnu),
            _ => Err(format!(
                "unsupported target `{triple}`; supported targets are `{SUPPORTED_TARGET}`, `{DARWIN_TARGET}` and `{RISCV64_TARGET}`"
            )),
        }
    }

    pub(super) fn triple(self) -> &'static str {
        match self {
            Self::Aarch64UnknownLinuxGnu => SUPPORTED_TARGET,
            Self::Aarch64AppleDarwin => DARWIN_TARGET,
            Self::Riscv64UnknownLinuxGnu => RISCV64_TARGET,
        }
    }

    /// The target of the machine that runs the driver. The cc actions use it
    /// when the command line names no target.
    pub(super) fn host() -> Self {
        if cfg!(target_os = "macos") {
            Self::Aarch64AppleDarwin
        } else if cfg!(target_arch = "riscv64") {
            Self::Riscv64UnknownLinuxGnu
        } else {
            Self::Aarch64UnknownLinuxGnu
        }
    }

    pub(super) fn is_darwin(self) -> bool {
        self == Self::Aarch64AppleDarwin
    }

    pub(super) fn is_riscv64(self) -> bool {
        self == Self::Riscv64UnknownLinuxGnu
    }

    /// The value of an ACLE macro, which exists for AArch64 only.
    pub(super) fn acle(self, value: Option<String>) -> Option<String> {
        value.filter(|_| self.platform().isa() == evocc_types::Isa::Aarch64)
    }

    pub(super) fn is_linux(self) -> bool {
        matches!(
            self.platform().operating_system(),
            evocc_types::OperatingSystem::Linux
        )
    }

    pub(super) fn platform(self) -> evocc_types::TargetPlatform {
        match self {
            Self::Aarch64UnknownLinuxGnu => evocc_types::TargetPlatform::Aarch64UnknownLinuxGnu,
            Self::Aarch64AppleDarwin => evocc_types::TargetPlatform::Aarch64AppleDarwin,
            Self::Riscv64UnknownLinuxGnu => evocc_types::TargetPlatform::Riscv64UnknownLinuxGnu,
        }
    }
}

/// The `wchar_t` macros of GCC 14 for RV64GC: `int`, or `unsigned short`
/// under `-fshort-wchar`. Neither defines `__WCHAR_UNSIGNED__`.
pub(super) fn riscv64_wide_character(
    rank: evocc_types::IntRank,
) -> (&'static str, Option<String>, &'static str, Option<String>) {
    match rank {
        evocc_types::IntRank::UShort => {
            ("short unsigned int", Some("0".to_owned()), "0xffff", None)
        }
        _ => (
            "int",
            Some("(-__WCHAR_MAX__ - 1)".to_owned()),
            "0x7fffffff",
            None,
        ),
    }
}

/// The functions that native code keeps although nothing references them:
/// the selected proof entries, and on RISC-V64 every function with the `used`
/// or `retain` attribute, so that such a function reaches emission or is
/// refused by name and never disappears.
pub(super) fn native_roots(
    options: &DriverOptions,
    unit: &evocc_chir::CHirUnit<'_>,
) -> Vec<String> {
    if options.proof.is_some() {
        return options.core_entries.clone();
    }
    if !options.target.is_riscv64() {
        return Vec::new();
    }
    let Ok(linkage) = unit.symbol_linkage() else {
        return Vec::new();
    };
    unit.iter()
        .filter_map(|declaration| {
            let evocc_chir::CHirDecl::Function(function) = declaration else {
                return None;
            };
            function
                .attributes
                .iter()
                .any(|attribute| matches!(attribute.semantic_name(), Some("used" | "retain")))
                .then(|| {
                    linkage
                        .function_name(function.symbol, &function.name.spelling)
                        .to_owned()
                })
        })
        .collect()
}

/// The machine target of RISC-V64 code and the address model of the command
/// line, which ELF admits in both forms.
pub(super) fn riscv64_code(
    options: &DriverOptions,
) -> (evocc_mir::Target, evocc_mir::RelocationModel) {
    (
        evocc_mir::Target::LinuxRiscv64,
        options.position_independence.relocation(),
    )
}
