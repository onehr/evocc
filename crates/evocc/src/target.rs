use super::{DARWIN_TARGET, SUPPORTED_TARGET};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DriverTarget {
    Aarch64UnknownLinuxGnu,
    Aarch64AppleDarwin,
    X86_64UnknownLinuxGnu,
}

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
        _ => unreachable!("each target has one wchar_t of each width"),
    };
    [
        (
            "__ARM_SIZEOF_WCHAR_T",
            (!options.target.is_x86_64())
                .then(|| size.clone())
                .flatten(),
        ),
        ("__SIZEOF_WCHAR_T__", size),
        ("__WCHAR_WIDTH__", width),
        ("__WCHAR_MIN__", minimum),
        ("__WCHAR_MAX__", Some(maximum.to_owned())),
        ("__WCHAR_TYPE__", Some(type_name.to_owned())),
        ("__WCHAR_UNSIGNED__", unsigned),
    ]
}

impl DriverTarget {
    pub(super) fn triple(self) -> &'static str {
        match self {
            Self::Aarch64UnknownLinuxGnu => SUPPORTED_TARGET,
            Self::Aarch64AppleDarwin => DARWIN_TARGET,
            Self::X86_64UnknownLinuxGnu => "x86_64-unknown-linux-gnu",
        }
    }

    /// The target of the machine that runs the driver. The cc actions use it
    /// when the command line names no target.
    pub(super) fn host() -> Self {
        if cfg!(target_os = "macos") {
            Self::Aarch64AppleDarwin
        } else if cfg!(target_arch = "x86_64") {
            Self::X86_64UnknownLinuxGnu
        } else {
            Self::Aarch64UnknownLinuxGnu
        }
    }

    pub(super) fn is_darwin(self) -> bool {
        self == Self::Aarch64AppleDarwin
    }

    pub(super) fn is_x86_64(self) -> bool {
        self == Self::X86_64UnknownLinuxGnu
    }

    pub(super) fn default_signed_char(self) -> bool {
        match self {
            Self::Aarch64AppleDarwin | Self::X86_64UnknownLinuxGnu => true,
            Self::Aarch64UnknownLinuxGnu => false,
        }
    }

    pub(super) fn linux_multiarch(self) -> &'static str {
        if self.is_x86_64() {
            "x86_64-linux-gnu"
        } else {
            "aarch64-linux-gnu"
        }
    }

    pub(super) fn container_platform(self) -> &'static str {
        if self.is_x86_64() {
            "linux/amd64"
        } else {
            "linux/arm64"
        }
    }

    pub(super) fn container_image(self) -> &'static str {
        if self.is_x86_64() {
            "evo-nexlab-amd64:sealed"
        } else {
            "evo-nexlab:sealed"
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
            Self::X86_64UnknownLinuxGnu => evocc_types::TargetPlatform::X86_64UnknownLinuxGnu,
        }
    }
}
