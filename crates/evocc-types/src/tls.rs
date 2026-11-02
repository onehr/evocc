//! The model of a thread-local object (design Section 3.8).

/// The requested ELF TLS addressing contract. It is independent of C linkage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TlsModel {
    #[default]
    GeneralDynamic,
    LocalDynamic,
    InitialExec,
    LocalExec,
}
impl TlsModel {
    pub const fn mnemonic(self) -> &'static str {
        match self {
            Self::GeneralDynamic => "global_dynamic",
            Self::LocalDynamic => "local_dynamic",
            Self::InitialExec => "initial_exec",
            Self::LocalExec => "local_exec",
        }
    }
    /// The order of GCC: a model with a higher rank is cheaper and binds the
    /// object closer to the executable.
    pub const fn rank(self) -> u8 {
        match self {
            Self::GeneralDynamic => 0,
            Self::LocalDynamic => 1,
            Self::InitialExec => 2,
            Self::LocalExec => 3,
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "global_dynamic" | "global-dynamic" => Some(Self::GeneralDynamic),
            "local_dynamic" | "local-dynamic" => Some(Self::LocalDynamic),
            "initial_exec" | "initial-exec" => Some(Self::InitialExec),
            "local_exec" | "local-exec" => Some(Self::LocalExec),
            _ => None,
        }
    }
}

/// What x86-64 needs to choose the model of a thread object as GCC does:
/// whether the unit is code for a shared object (`-fPIC`, `-fpic`), and
/// whether it is optimized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TlsPlacement {
    pub shared_library: bool,
    pub optimize: bool,
}

/// The choices of the driver for the thread objects of one unit: the option
/// `-ftls-model`, and the placement when the target chooses as GCC does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TlsOptions {
    pub model: TlsModel,
    pub placement: Option<TlsPlacement>,
}
