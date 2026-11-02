use super::{DriverOptions, DARWIN_TARGET, SUPPORTED_TARGET};

/// The RISC-V64 command-line options.
#[path = "riscv64.rs"]
pub(super) mod riscv64;

pub(super) const RISCV64_TARGET: &str = "riscv64-unknown-linux-gnu";
pub(super) const X86_64_TARGET: &str = "x86_64-unknown-linux-gnu";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DriverTarget {
    Aarch64UnknownLinuxGnu,
    Aarch64AppleDarwin,
    Riscv64UnknownLinuxGnu,
    X86_64UnknownLinuxGnu,
}

/// The `wchar_t` macros of the selected target, spelled as its compiler
/// prints them. GCC 14 on Linux defines `__WCHAR_MIN__`; Apple clang defines
/// no minimum and marks an unsigned `wchar_t` with `__WCHAR_UNSIGNED__`.
/// `None` leaves a name undefined.
pub(super) fn wide_character_macros(
    options: &crate::DriverOptions,
) -> [(&'static str, Option<String>); 7] {
    let rank = options.target_layout().wide_character_rank();
    let bits = evocc_chir::integer::integer_type_for_rank(rank).bits();
    let size = Some((bits / 8).to_string());
    let width = Some(bits.to_string());
    let (type_name, minimum, maximum, unsigned) = match (options.target, rank) {
        (DriverTarget::Aarch64AppleDarwin, evocc_types::IntRank::Int) => {
            ("int", None, "2147483647", None)
        }
        (DriverTarget::Aarch64AppleDarwin, evocc_types::IntRank::UShort) => {
            ("unsigned short", None, "65535", Some("1".to_owned()))
        }
        (DriverTarget::Aarch64UnknownLinuxGnu, evocc_types::IntRank::UInt) => {
            ("unsigned int", Some("0U".to_owned()), "0xffffffffU", None)
        }
        (
            DriverTarget::Aarch64UnknownLinuxGnu | DriverTarget::X86_64UnknownLinuxGnu,
            evocc_types::IntRank::UShort,
        ) => ("short unsigned int", Some("0U".to_owned()), "0xffffU", None),
        (DriverTarget::X86_64UnknownLinuxGnu, evocc_types::IntRank::Int) => (
            "int",
            Some("(-__WCHAR_MAX__ - 1)".to_owned()),
            "0x7fffffff",
            None,
        ),
        (DriverTarget::Riscv64UnknownLinuxGnu, rank) => riscv64_wide_character(rank),
        _ => unreachable!("each target has one wchar_t of each width"),
    };
    [
        ("__ARM_SIZEOF_WCHAR_T", options.target.acle(size.clone())),
        ("__SIZEOF_WCHAR_T__", size),
        ("__WCHAR_WIDTH__", width),
        ("__WCHAR_MIN__", minimum),
        ("__WCHAR_MAX__", Some(maximum.to_owned())),
        ("__WCHAR_TYPE__", Some(type_name.to_owned())),
        ("__WCHAR_UNSIGNED__", unsigned),
    ]
}

impl DriverTarget {
    pub(super) fn parse(triple: &str) -> Result<Self, String> {
        match triple {
            SUPPORTED_TARGET => Ok(Self::Aarch64UnknownLinuxGnu),
            DARWIN_TARGET => Ok(Self::Aarch64AppleDarwin),
            RISCV64_TARGET => Ok(Self::Riscv64UnknownLinuxGnu),
            X86_64_TARGET => Ok(Self::X86_64UnknownLinuxGnu),
            _ => Err(format!(
                "unsupported target `{triple}`; supported targets are `{SUPPORTED_TARGET}`, `{DARWIN_TARGET}`, `{RISCV64_TARGET}` and `{X86_64_TARGET}`"
            )),
        }
    }

    pub(super) fn triple(self) -> &'static str {
        match self {
            Self::Aarch64UnknownLinuxGnu => SUPPORTED_TARGET,
            Self::Aarch64AppleDarwin => DARWIN_TARGET,
            Self::Riscv64UnknownLinuxGnu => RISCV64_TARGET,
            Self::X86_64UnknownLinuxGnu => X86_64_TARGET,
        }
    }

    /// The target of the machine that runs the driver. The cc actions use it
    /// when the command line names no target.
    pub(super) fn host() -> Self {
        if cfg!(target_os = "macos") {
            Self::Aarch64AppleDarwin
        } else if cfg!(target_arch = "riscv64") {
            Self::Riscv64UnknownLinuxGnu
        } else if cfg!(target_arch = "x86_64") {
            Self::X86_64UnknownLinuxGnu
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

    pub(super) fn is_x86_64(self) -> bool {
        self == Self::X86_64UnknownLinuxGnu
    }

    /// The value of an ACLE macro, which exists for AArch64 only.
    pub(super) fn acle(self, value: Option<String>) -> Option<String> {
        value.filter(|_| self.platform().isa() == evocc_types::Isa::Aarch64)
    }

    pub(super) fn default_signed_char(self) -> bool {
        match self {
            Self::Aarch64AppleDarwin | Self::X86_64UnknownLinuxGnu => true,
            Self::Aarch64UnknownLinuxGnu | Self::Riscv64UnknownLinuxGnu => false,
        }
    }

    /// The multiarch directory name of the target's Debian headers.
    pub(super) fn linux_multiarch(self) -> &'static str {
        match self {
            Self::X86_64UnknownLinuxGnu => "x86_64-linux-gnu",
            Self::Riscv64UnknownLinuxGnu => "riscv64-linux-gnu",
            Self::Aarch64UnknownLinuxGnu | Self::Aarch64AppleDarwin => "aarch64-linux-gnu",
        }
    }

    /// The platform of the image that holds the target's GCC. The RISC-V64
    /// image is a Linux ARM64 image whose GCC 14 is a cross compiler.
    pub(super) fn container_platform(self) -> &'static str {
        if self.is_x86_64() {
            "linux/amd64"
        } else {
            "linux/arm64"
        }
    }

    /// The image whose GCC assembles and links for the target when the host
    /// is not the target. `tools/ladder/subject.py` assembles with the same
    /// AArch64 image; the RISC-V64 image is the probe image of
    /// `docs/design/riscv64-linux.md`, Section 5.2.
    pub(super) fn container_image(self) -> &'static str {
        match self {
            Self::X86_64UnknownLinuxGnu => "evo-nexlab-amd64:sealed",
            Self::Riscv64UnknownLinuxGnu => "evo-riscv64-probe:20261028",
            Self::Aarch64UnknownLinuxGnu | Self::Aarch64AppleDarwin => "evo-nexlab:sealed",
        }
    }

    pub(super) fn validate_options(self, args: &[String]) -> Result<(), String> {
        if self.is_x86_64() {
            for arg in args {
                if [
                    "--isel-opt",
                    "--regalloc-opt",
                    "--frame-opt",
                    "-mbranch-protection",
                    "-mstack-protector-guard-reg",
                    "-mstack-protector-guard-offset",
                ]
                .iter()
                .any(|key| {
                    arg == key
                        || arg
                            .strip_prefix(key)
                            .is_some_and(|rest| rest.starts_with('='))
                }) || matches!(
                    arg.as_str(),
                    "-mgeneral-regs-only"
                        | "-mno-general-regs-only"
                        | "-mstrict-align"
                        | "-mno-strict-align"
                        | "-ffixed-x18"
                        | "-mcmodel=tiny"
                        | "-mstack-protector-guard=sysreg"
                ) {
                    return Err(format!("unsupported option `{arg}` for {}", self.triple()));
                }
            }
        }
        Ok(())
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
            Self::X86_64UnknownLinuxGnu => evocc_types::TargetPlatform::X86_64UnknownLinuxGnu,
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

impl crate::DriverOptions {
    /// The choices for the thread objects of the unit: the option
    /// `-ftls-model`, and on x86-64 the placement that the rule of GCC needs.
    /// Code for a shared object is the code of `-fpic` and `-fPIC`.
    pub(crate) fn tls_options(&self) -> evocc_types::TlsOptions {
        evocc_types::TlsOptions {
            model: self.tls_model,
            placement: matches!(self.target, DriverTarget::X86_64UnknownLinuxGnu).then_some(
                evocc_types::TlsPlacement {
                    shared_library: matches!(
                        self.position_independence,
                        crate::PositionIndependence::Pic(_)
                    ),
                    optimize: self.optimization != 0,
                },
            ),
        }
    }
}
