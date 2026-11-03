//! The register classes of EvoMIR Section 2.2.

/// A register class of EvoMIR Section 2.
///
/// `gpr32` and `gpr64` name the same physical register file viewed at two
/// widths; `flags` is the single condition-code register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RegClass {
    Gpr32,
    Gpr64,
    Simd32,
    Simd64,
    Simd128,
    /// A 16-byte GNU vector in an SSE register (x86-64): the registers of a
    /// `simd128`, which no x87 form takes.
    Vec128,
    Flags,
}

impl RegClass {
    /// The canonical spelling of Appendix A.
    #[must_use]
    pub const fn mnemonic(self) -> &'static str {
        match self {
            Self::Gpr32 => "gpr32",
            Self::Gpr64 => "gpr64",
            Self::Simd32 => "simd32",
            Self::Simd64 => "simd64",
            Self::Simd128 => "simd128",
            Self::Vec128 => "vec128",
            Self::Flags => "flags",
        }
    }

    /// The register width in bits, for the two general classes.
    #[must_use]
    pub const fn bit_width(self) -> Option<u16> {
        match self {
            Self::Gpr32 => Some(32),
            Self::Gpr64 => Some(64),
            Self::Simd32 => Some(32),
            Self::Simd64 => Some(64),
            Self::Simd128 | Self::Vec128 => Some(128),
            Self::Flags => None,
        }
    }

    /// The class with this Appendix A spelling.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        [
            Self::Gpr32,
            Self::Gpr64,
            Self::Simd32,
            Self::Simd64,
            Self::Simd128,
            Self::Vec128,
            Self::Flags,
        ]
        .into_iter()
        .find(|class| class.mnemonic() == text)
    }

    #[must_use]
    pub const fn is_simd(self) -> bool {
        matches!(
            self,
            Self::Simd32 | Self::Simd64 | Self::Simd128 | Self::Vec128
        )
    }
}
