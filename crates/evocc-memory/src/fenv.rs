//! Explicit target-library boundary. Core EvoIR never knows fenv_t's layout.
//! The two AArch64 runtimes share one layout, but not raise/update behavior.
//! The x86-64 glibc runtime spells the rounding modes, the exception bits and
//! `fenv_t` its own way.
use super::*;
use evocc_types::floating::{FpEnvironment, FpRounding, FpStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FenvRuntime {
    Aarch64Glibc,
    Aarch64Musl,
    X86_64Glibc,
}

impl FenvRuntime {
    /// The runtime of the library that `isa` links.
    #[must_use]
    pub const fn for_isa(isa: evocc_types::Isa) -> Self {
        match isa {
            evocc_types::Isa::X86_64 => Self::X86_64Glibc,
            evocc_types::Isa::Aarch64 | evocc_types::Isa::Riscv64 => Self::Aarch64Glibc,
        }
    }

    fn raised(self, flags: FpStatus) -> FpStatus {
        if self != Self::Aarch64Musl
            && flags.bits() & (FpStatus::OVERFLOW.bits() | FpStatus::UNDERFLOW.bits()) != 0
        {
            flags.union(FpStatus::INEXACT)
        } else {
            flags
        }
    }

    /// The value of `fegetround` for `rounding`. glibc on x86-64 returns the
    /// rounding field of the x87 control word.
    fn control(self, rounding: FpRounding) -> u32 {
        let field = match rounding {
            FpRounding::NearestEven => 0,
            FpRounding::Upward => 1,
            FpRounding::Downward => 2,
            FpRounding::TowardZero => 3,
        };
        match self {
            Self::X86_64Glibc => [0, 0x800, 0x400, 0xc00][field],
            _ => (field as u32) << 22,
        }
    }

    fn rounding(self, control: u32) -> Option<FpRounding> {
        [
            FpRounding::NearestEven,
            FpRounding::Upward,
            FpRounding::Downward,
            FpRounding::TowardZero,
        ]
        .into_iter()
        .find(|rounding| self.control(*rounding) == control)
    }

    /// The exception bits of C, in the spelling of `<fenv.h>`. x86-64 has
    /// a denormal bit between invalid and divide-by-zero, which C ignores.
    fn status(self, bits: u64) -> FpStatus {
        const X86: [u64; 5] = [0x01, 0x04, 0x08, 0x10, 0x20];
        let mut status = FpStatus::NONE;
        for (index, flag) in [
            FpStatus::INVALID,
            FpStatus::DIV_BY_ZERO,
            FpStatus::OVERFLOW,
            FpStatus::UNDERFLOW,
            FpStatus::INEXACT,
        ]
        .into_iter()
        .enumerate()
        {
            let spelled = if self == Self::X86_64Glibc {
                X86[index]
            } else {
                1 << index
            };
            if bits & spelled != 0 {
                status = status.union(flag);
            }
        }
        status
    }

    fn spelled(self, status: FpStatus) -> u64 {
        (0..5)
            .map(|index| 1u64 << index)
            .filter(|bit| status.bits() & *bit as u8 != 0)
            .map(|bit| {
                if self == Self::X86_64Glibc {
                    [0x01, 0x04, 0x08, 0x10, 0x20][bit.trailing_zeros() as usize]
                } else {
                    bit
                }
            })
            .sum()
    }

    /// The layout of `fexcept_t`: an `unsigned short` on x86-64.
    fn flag_layout(self) -> AccessLayout {
        if self == Self::X86_64Glibc {
            AccessLayout::new(2, 2)
        } else {
            AccessLayout::new(4, 4)
        }
    }

    /// The layout of `fenv_t`: the x87 environment of 28 bytes and `mxcsr`.
    fn environment_layout(self) -> AccessLayout {
        if self == Self::X86_64Glibc {
            AccessLayout::new(32, 4)
        } else {
            AccessLayout::new(8, 4)
        }
    }
}

impl WorldState {
    /// Pure numeric FP is admitted only in its fixed-RNE environment. Exact
    /// representation operations do not need this check. Sticky flags alone
    /// do not make the fixed environment incompatible.
    pub fn check_fixed_fp_environment(&self) -> Result<(), MemoryFault> {
        if self.fp_environment.rounding == FpRounding::NearestEven {
            Ok(())
        } else {
            Err(MemoryFault::FloatingEnvironment {
                control: FenvRuntime::Aarch64Glibc.control(self.fp_environment.rounding),
                status: u32::from(self.fp_environment.flags.bits()),
            })
        }
    }
}

impl MemoryState {
    fn load_fp_environment(
        &self,
        runtime: FenvRuntime,
        address: Pointer,
    ) -> Result<FpEnvironment, MemoryFault> {
        // FE_DFL_ENV is a runtime sentinel, not a fabricated memory object.
        if self.pointer_address(PointerValue::object(address))? == u64::MAX {
            return Ok(FpEnvironment::default());
        }
        let bytes = self.load_bytes(address, runtime.environment_layout())?;
        let bytes = bytes.bytes();
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        if runtime == FenvRuntime::X86_64Glibc {
            // The x87 control word, the x87 status word and `mxcsr` hold the
            // rounding mode and the flags; the two modes must agree.
            let (control, status, mxcsr) = (word(0) & 0xffff, word(4) & 0xffff, word(28));
            let error = || MemoryFault::FloatingEnvironment {
                control,
                status: mxcsr,
            };
            let rounding = runtime.rounding(control & 0xc00).ok_or_else(error)?;
            if runtime.rounding((mxcsr >> 3) & 0xc00) != Some(rounding) {
                return Err(error());
            }
            return Ok(FpEnvironment {
                rounding,
                flags: runtime.status(u64::from((status | mxcsr) & 0x3d)),
            });
        }
        let (control, status) = (word(0), word(4));
        let error = || MemoryFault::FloatingEnvironment { control, status };
        if status & !31 != 0 {
            return Err(error());
        }
        Ok(FpEnvironment {
            rounding: runtime.rounding(control).ok_or_else(error)?,
            flags: runtime.status(u64::from(status)),
        })
    }

    fn store_fp_environment(
        &self,
        runtime: FenvRuntime,
        address: Pointer,
        env: FpEnvironment,
    ) -> Result<Self, MemoryFault> {
        let control = runtime.control(env.rounding);
        let bytes = if runtime == FenvRuntime::X86_64Glibc {
            let flags = runtime.spelled(env.flags) as u32;
            let mut image = [0u8; 32];
            image[0..2].copy_from_slice(&((0x37f | control) as u16).to_le_bytes());
            image[4..6].copy_from_slice(&(flags as u16).to_le_bytes());
            image[8..10].copy_from_slice(&0xffffu16.to_le_bytes());
            image[28..32].copy_from_slice(&(0x1f80 | (control << 3) | flags).to_le_bytes());
            image.to_vec()
        } else {
            [
                control.to_le_bytes(),
                u32::from(env.flags.bits()).to_le_bytes(),
            ]
            .concat()
        };
        self.store_bytes(
            address,
            runtime.environment_layout(),
            &ByteSequence::try_from_bytes(bytes)?,
        )
    }

    /// Execute a selected target runtime model, returning both explicit state
    /// snapshots. No host fenv, ambient table, or unmodeled callback is used.
    pub fn call_library_with_world(
        &self,
        world: &WorldState,
        runtime: FenvRuntime,
        name: &str,
        arguments: &[LibraryValue],
    ) -> Result<(Self, WorldState, LibraryValue), MemoryFault> {
        use LibraryValue::{Integer, Pointer as Address};
        let fenv_name = matches!(
            name,
            "fegetround"
                | "fesetround"
                | "fetestexcept"
                | "feclearexcept"
                | "feraiseexcept"
                | "fegetexceptflag"
                | "fesetexceptflag"
                | "fegetenv"
                | "fesetenv"
                | "feholdexcept"
                | "feupdateenv"
        );
        if fenv_name
            && (self.config.byte_order != ByteOrder::Little
                || self.config.pointer_layout != AccessLayout::new(8, 8))
        {
            return Err(MemoryFault::ExternalFunction { name: name.into() });
        }
        let mut env = world.fp_environment();
        let mut memory = self.clone();
        let result = match (name, arguments) {
            ("fegetround", []) => u64::from(runtime.control(env.rounding)),
            ("fesetround", [Integer(value)]) => match runtime.rounding(*value as u32) {
                Some(rounding) => {
                    env.rounding = rounding;
                    0
                }
                None => 1,
            },
            ("fetestexcept", [Integer(value)]) => runtime.spelled(
                FpStatus::from_bits(env.flags.bits() & runtime.status(*value).bits()).unwrap(),
            ),
            ("feclearexcept", [Integer(value)]) => {
                env = env.cleared(runtime.status(*value));
                0
            }
            ("feraiseexcept", [Integer(value)]) => {
                env = env.raised(runtime.raised(runtime.status(*value)));
                0
            }
            ("fegetexceptflag", [Address(destination), Integer(value)]) => {
                memory = self.store_integer(
                    *destination,
                    runtime.flag_layout(),
                    u128::from(
                        runtime.spelled(
                            FpStatus::from_bits(env.flags.bits() & runtime.status(*value).bits())
                                .unwrap(),
                        ),
                    ),
                )?;
                0
            }
            ("fesetexceptflag", [Address(source), Integer(value)]) => {
                let flags = self.load_integer(*source, runtime.flag_layout())?;
                env = env
                    .cleared(runtime.status(*value))
                    .raised(runtime.status(flags as u64 & *value));
                0
            }
            ("fegetenv" | "feholdexcept", [Address(destination)]) => {
                memory = self.store_fp_environment(runtime, *destination, env)?;
                if name == "feholdexcept" {
                    env = env.cleared(FpStatus::ALL);
                }
                0
            }
            ("fesetenv" | "feupdateenv", [Address(source)]) => {
                let restored = self.load_fp_environment(runtime, *source)?;
                env = if name == "feupdateenv" {
                    restored.raised(runtime.raised(env.flags))
                } else {
                    restored
                };
                0
            }
            _ => {
                let (memory, result) = self.call_library(name, arguments)?;
                return Ok((memory, world.clone(), result));
            }
        };
        Ok((memory, world.with_fp_environment(env), Integer(result)))
    }
}
