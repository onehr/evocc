//! The load and store forms of Section 4.

/// The load forms of Section 4.
///
/// `P` is the pointer-width load that reconstructs the out-of-band provenance
/// of EvoIR Section 5.3. Section 4 spells only the byte widths, so the
/// distinction between an eight-byte integer load and a pointer load is a
/// recorded gap; without it an EvoMIR interpreter cannot agree with the EvoIR
/// interpreter on a pointer load, which Section 9.1 requires of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LoadKind {
    B,
    H,
    W,
    X,
    Sb,
    Sh,
    Sw,
    P,
    Pf,
    /// `ldr h`: two bytes into the `h` view of a `simd32` register, whose
    /// other bits become zero. A binary16 HFA member travels in it.
    Hv,
    S,
    D,
    Q,
    /// `ldr t`: ten bytes into the low 80 bits of a `simd128` register, whose
    /// other bits become zero. An x87 `long double` travels so (x86-64 only).
    T,
}

impl LoadKind {
    pub const fn atomic_suffix(self) -> &'static str {
        match self {
            Self::B => "b",
            Self::H => "h",
            Self::W => "w",
            Self::X => "x",
            Self::P => "p",
            Self::Pf => "pf",
            Self::Hv => "hv",
            Self::S => "s",
            Self::Sb => "sb",
            Self::Sh => "sh",
            Self::Sw => "sw",
            Self::D => "d",
            Self::Q => "q",
            Self::T => "t",
        }
    }
    pub fn from_atomic_suffix(suffix: &str) -> Option<Self> {
        [Self::B, Self::H, Self::W, Self::X, Self::P, Self::Pf]
            .into_iter()
            .find(|kind| kind.atomic_suffix() == suffix)
    }
    #[must_use]
    pub const fn mnemonic(self) -> &'static str {
        match self {
            Self::B => "ldrb",
            Self::H => "ldrh",
            Self::W => "ldr.w",
            Self::X => "ldr.x",
            Self::Sb => "ldrsb",
            Self::Sh => "ldrsh",
            Self::Sw => "ldrsw",
            Self::P => "ldr.p",
            Self::Pf => "ldr.pf",
            Self::Hv => "ldr.h",
            Self::S => "ldr.s",
            Self::D => "ldr.d",
            Self::Q => "ldr.q",
            Self::T => "ldr.t",
        }
    }

    #[must_use]
    pub fn from_mnemonic(text: &str) -> Option<Self> {
        Some(match text {
            "ldrb" => Self::B,
            "ldrh" => Self::H,
            "ldr.w" => Self::W,
            "ldr.x" => Self::X,
            "ldrsb" => Self::Sb,
            "ldrsh" => Self::Sh,
            "ldrsw" => Self::Sw,
            "ldr.p" => Self::P,
            "ldr.pf" => Self::Pf,
            "ldr.h" => Self::Hv,
            "ldr.s" => Self::S,
            "ldr.d" => Self::D,
            "ldr.q" => Self::Q,
            "ldr.t" => Self::T,
            _ => return None,
        })
    }

    /// Accessed bytes.
    #[must_use]
    pub const fn size_bytes(self) -> u64 {
        match self {
            Self::B | Self::Sb => 1,
            Self::H | Self::Sh | Self::Hv => 2,
            Self::W | Self::Sw | Self::S => 4,
            Self::X | Self::P | Self::Pf | Self::D => 8,
            Self::T => 10,
            Self::Q => 16,
        }
    }

    #[must_use]
    pub const fn is_signed(self) -> bool {
        matches!(self, Self::Sb | Self::Sh | Self::Sw)
    }

    /// Whether the form loads an integer into a general register, the only
    /// loads that can carry a mask (Section 4.1).
    #[must_use]
    pub const fn is_integer(self) -> bool {
        matches!(
            self,
            Self::B | Self::H | Self::W | Self::X | Self::Sb | Self::Sh | Self::Sw
        )
    }
}

/// The store forms of Section 4, with the same pointer distinction as
/// [`LoadKind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StoreKind {
    B,
    H,
    W,
    X,
    P,
    /// `str h`: the `h` view of a `simd32` register, two bytes.
    Hv,
    S,
    D,
    Q,
    /// `str t`: the low ten bytes of a `simd128` register (x86-64 only).
    T,
}

impl StoreKind {
    #[must_use]
    pub const fn mnemonic(self) -> &'static str {
        match self {
            Self::B => "strb",
            Self::H => "strh",
            Self::W => "str.w",
            Self::X => "str.x",
            Self::P => "str.p",
            Self::Hv => "str.h",
            Self::S => "str.s",
            Self::D => "str.d",
            Self::Q => "str.q",
            Self::T => "str.t",
        }
    }

    #[must_use]
    pub fn from_mnemonic(text: &str) -> Option<Self> {
        Some(match text {
            "strb" => Self::B,
            "strh" => Self::H,
            "str.w" => Self::W,
            "str.x" => Self::X,
            "str.p" => Self::P,
            "str.h" => Self::Hv,
            "str.s" => Self::S,
            "str.d" => Self::D,
            "str.q" => Self::Q,
            "str.t" => Self::T,
            _ => return None,
        })
    }

    /// Whether the form stores a SIMD register.
    #[must_use]
    pub const fn is_vector(self) -> bool {
        matches!(self, Self::S | Self::D | Self::Q | Self::T)
    }

    #[must_use]
    pub const fn size_bytes(self) -> u64 {
        match self {
            Self::B => 1,
            Self::H | Self::Hv => 2,
            Self::W | Self::S => 4,
            Self::X | Self::P | Self::D => 8,
            Self::T => 10,
            Self::Q => 16,
        }
    }

    /// Whether the form stores an integer from a general register, the only
    /// stores that can carry a mask (Section 4.1).
    #[must_use]
    pub const fn is_integer(self) -> bool {
        matches!(self, Self::B | Self::H | Self::W | Self::X)
    }
}
