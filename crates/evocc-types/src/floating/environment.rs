//! Explicit, host-independent floating state and target status adaptation.
//! This API does not by itself enable source strict-FP or binary128 execution.
use super::*;
use rustc_apfloat::ieee::{IeeeFloat, Semantics};

// An internal arithmetic range check, never an interchange format. Preserve
// Quad's 113-bit precision, but admit the exponent of any product or quotient
// of two binary128 values. In particular Quad itself is not wide enough to
// diagnose directed overflow at its own maximum exponent. No value of this
// type is parsed from or serialized to representation bits.
struct ExtendedExponentQuad;
impl Semantics for ExtendedExponentQuad {
    const BITS: usize = 128;
    const EXP_BITS: usize = 15;
    const MIN_EXP: i32 = -65534;
    const MAX_EXP: i32 = 65535;
}
type RangeQuad = IeeeFloat<ExtendedExponentQuad>;

// The precision of binary32 and binary64 with the exponent range of
// `ExtendedExponentQuad`: the "unbounded exponent range" of IEEE 754 for
// detecting tininess after rounding. The range must reach below the smallest
// binary128 subnormal, or a narrowing of that value would round to zero and
// not be tiny. No value of these types is ever serialized.
struct WideSingle;
impl Semantics for WideSingle {
    const BITS: usize = 39;
    const EXP_BITS: usize = 15;
    const MIN_EXP: i32 = -65534;
    const MAX_EXP: i32 = 65535;
}
struct WideDouble;
impl Semantics for WideDouble {
    const BITS: usize = 68;
    const EXP_BITS: usize = 15;
    const MIN_EXP: i32 = -65534;
    const MAX_EXP: i32 = 65535;
}
// The same for the x87 format: 64 bits of significand, the integer bit
// included.
struct WideX87;
impl Semantics for WideX87 {
    const BITS: usize = 79;
    const EXP_BITS: usize = 15;
    const MIN_EXP: i32 = -65534;
    const MAX_EXP: i32 = 65535;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FpRounding {
    #[default]
    NearestEven,
    Upward,
    Downward,
    TowardZero,
}

impl FpRounding {
    fn engine(self) -> Round {
        match self {
            Self::NearestEven => Round::NearestTiesToEven,
            Self::Upward => Round::TowardPositive,
            Self::Downward => Round::TowardNegative,
            Self::TowardZero => Round::TowardZero,
        }
    }
}

/// What a target does where IEEE 754 leaves a choice: the NaN that an
/// operation returns, the default NaN of binary128 and the moment at which
/// tininess is detected.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FpModel {
    /// The admitted AArch64 profile: a NaN operand propagates quieted,
    /// tininess is detected before rounding and binary128 comes from the
    /// AArch64 hosted runtime.
    #[default]
    Aarch64,
    /// RISC-V F and D, and the libgcc soft-float binary128: every NaN result
    /// is the positive quiet NaN without payload, INVALID follows a signaling
    /// NaN or an invalid operation, and tininess is detected after rounding.
    Riscv64,
    /// x86-64 SSE2: the first NaN operand propagates quieted, with its sign and
    /// payload, and INVALID follows any signaling operand. An invalid operation
    /// without a NaN operand gives the negative quiet NaN, the real indefinite.
    /// Tininess is detected after rounding.
    X86_64,
}

impl FpModel {
    /// The model of the code that `isa` runs.
    #[must_use]
    pub const fn for_isa(isa: crate::Isa) -> Self {
        match isa {
            crate::Isa::Aarch64 => Self::Aarch64,
            crate::Isa::Riscv64 => Self::Riscv64,
            crate::Isa::X86_64 => Self::X86_64,
        }
    }

    /// The model of an operation that names none. The x87 format exists in
    /// the x86-64 model only, so an operand of that format decides.
    pub(super) const fn implied(kinds: [FloatKind; 2]) -> Self {
        if matches!(kinds[0], FloatKind::X87) || matches!(kinds[1], FloatKind::X87) {
            Self::X86_64
        } else {
            Self::Aarch64
        }
    }
}

/// Five logical status bits, deliberately independent of libc's fenv_t.
/// Their serialization uses the low five AArch64 FPSR bits, not TestFloat's
/// reversed exception encoding. IDC/QC are not members of this C environment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct FpStatus(u8);

impl FpStatus {
    pub const NONE: Self = Self(0);
    pub const INVALID: Self = Self(1);
    pub const DIV_BY_ZERO: Self = Self(2);
    pub const OVERFLOW: Self = Self(4);
    pub const UNDERFLOW: Self = Self(8);
    pub const INEXACT: Self = Self(16);
    pub const ALL: Self = Self(31);

    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits & !31 == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }
    pub const fn bits(self) -> u8 {
        self.0
    }
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    fn engine(status: Status) -> Self {
        let mut result = Self::NONE;
        for (input, output) in [
            (Status::INVALID_OP, Self::INVALID),
            (Status::DIV_BY_ZERO, Self::DIV_BY_ZERO),
            (Status::OVERFLOW, Self::OVERFLOW),
            (Status::UNDERFLOW, Self::UNDERFLOW),
            (Status::INEXACT, Self::INEXACT),
        ] {
            if status.contains(input) {
                result = result.union(output);
            }
        }
        result
    }
}

#[must_use = "both the value and status belong to strict execution"]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FpResult<T> {
    pub value: T,
    pub status: FpStatus,
}

/// Value-semantic state owned by a logical thread's world snapshot. There is
/// no ambient Rust state, target register access or process-wide environment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct FpEnvironment {
    pub rounding: FpRounding,
    pub flags: FpStatus,
}

impl FpEnvironment {
    pub fn raised(self, status: FpStatus) -> Self {
        Self {
            flags: self.flags.union(status),
            ..self
        }
    }
    pub fn cleared(self, mask: FpStatus) -> Self {
        Self {
            flags: self.flags.without(mask),
            ..self
        }
    }
}

/// The real indefinite of the x87: negative, exponent all ones, the integer
/// bit and the quiet bit set, no payload.
const X87_INDEFINITE: u128 = (1u128 << 79) | (0x7fffu128 << 64) | 0xc000_0000_0000_0000;

/// An operation whose exact result `wide_tiny` rounds.
enum Exact {
    Binary(FiniteOp, FloatBits, FloatBits),
    Fma(FloatBits, FloatBits, FloatBits),
    Convert(FloatBits),
}

fn wide_tiny<W>(minimum_exponent: i32, round: Round, operation: Exact) -> bool
where
    W: Float,
    Half: FloatConvert<W>,
    BFloat: FloatConvert<W>,
    Single: FloatConvert<W>,
    Double: FloatConvert<W>,
    Quad: FloatConvert<W>,
    X87DoubleExtended: FloatConvert<W>,
{
    // Operands of one format convert exactly, and a conversion rounds once.
    let widen = |value: FloatBits, round| -> W {
        with_format!(value.kind, F, {
            let converted: rustc_apfloat::StatusAnd<W> =
                F::from_bits(value.bits).convert_r(round, &mut false);
            converted.value
        })
    };
    let exact = Round::TowardZero;
    let result: W = match operation {
        Exact::Binary(op, a, b) => {
            let (a, b) = (widen(a, exact), widen(b, exact));
            match op {
                FiniteOp::Add => a.add_r(b, round),
                FiniteOp::Sub => a.sub_r(b, round),
                FiniteOp::Mul => a.mul_r(b, round),
                FiniteOp::Div => a.div_r(b, round),
            }
            .value
        }
        Exact::Fma(a, b, c) => {
            widen(a, exact)
                .mul_add_r(widen(b, exact), widen(c, exact), round)
                .value
        }
        Exact::Convert(value) => widen(value, round),
    };
    result.is_finite_non_zero() && result.abs() < W::from_u128(1).value.scalbn(minimum_exponent)
}

impl FloatBits {
    fn executable_scalar(self) -> bool {
        matches!(
            self.kind,
            FloatKind::F32 | FloatKind::F64 | FloatKind::F128 | FloatKind::X87
        )
    }

    /// Whether an operation of the hardware computes with this encoding. Only
    /// the x87 format has encodings that arithmetic refuses: an unnormal (a
    /// zero integer bit with a nonzero exponent), a pseudo-denormal, a
    /// pseudo-infinity and a pseudo-NaN. The hardware turns them into the
    /// default NaN; the model does not follow it (EvoIR 3.13.7).
    #[must_use]
    pub fn is_canonical(self) -> bool {
        if self.kind != FloatKind::X87 {
            return true;
        }
        let integer_bit = (self.bits >> 63) & 1;
        let exponent = (self.bits >> 64) & 0x7fff;
        if exponent == 0 {
            integer_bit == 0
        } else {
            integer_bit == 1
        }
    }

    pub(super) fn default_nan(self, model: FpModel) -> Self {
        if self.kind == FloatKind::X87 {
            // The real indefinite of the x87: negative, quiet, no payload.
            return Self {
                bits: X87_INDEFINITE,
                ..self
            };
        }
        // The real indefinite of x86 has the sign bit set.
        let negative = if model == FpModel::X86_64 {
            1u128
                << match self.kind {
                    FloatKind::F16 | FloatKind::BF16 => 15,
                    FloatKind::F32 => 31,
                    FloatKind::F64 => 63,
                    FloatKind::F128 => 127,
                    FloatKind::X87 => unreachable!("handled above"),
                }
        } else {
            0
        };
        Self {
            bits: negative
                | match self.kind {
                    FloatKind::F16 => 0x7e00,
                    FloatKind::BF16 => 0x7fc0,
                    FloatKind::F32 => 0x7fc00000,
                    FloatKind::F64 => 0x7ff8000000000000,
                    // The qualified AArch64 hosted TFmode runtime uses all-one
                    // fraction bits for an invalid operation without NaN inputs;
                    // libgcc on RISC-V and x86-64 returns the quiet NaN with no payload.
                    FloatKind::F128 if model != FpModel::Aarch64 => {
                        0x7fff8000000000000000000000000000
                    }
                    FloatKind::F128 => 0x7fffffffffffffffffffffffffffffff,
                    FloatKind::X87 => unreachable!("handled above"),
                },
            ..self
        }
    }

    /// The x87 rule (Intel SDM, Table 4-7): a quiet NaN before a signaling
    /// one, and among NaNs of one kind the larger significand, quieted. On a
    /// tie the positive operand wins. A signaling operand raises INVALID.
    fn x87_nan(operands: &[Self]) -> Option<FpResult<Self>> {
        let significand = |value: &Self| value.bits & 0xffff_ffff_ffff_ffff;
        let chosen =
            operands
                .iter()
                .filter(|value| value.is_nan())
                .fold(None::<Self>, |best, value| match best {
                    None => Some(*value),
                    Some(held) => {
                        let (a, b) = (held.is_signaling(), value.is_signaling());
                        let wins = if a != b {
                            a
                        } else if significand(value) != significand(&held) {
                            significand(value) > significand(&held)
                        } else {
                            held.bits >> 79 == 1 && value.bits >> 79 == 0
                        };
                        Some(if wins { *value } else { held })
                    }
                });
        let value = chosen?.quieted();
        let status = if operands.iter().any(|value| value.is_signaling()) {
            FpStatus::INVALID
        } else {
            FpStatus::NONE
        };
        Some(FpResult { value, status })
    }

    fn target_nan(model: FpModel, operands: &[Self]) -> Option<FpResult<Self>> {
        if operands.iter().any(|value| value.kind == FloatKind::X87) {
            return Self::x87_nan(operands);
        }
        if model == FpModel::X86_64 {
            // The first source operand wins, signaling or not, and a
            // signaling operand in any position raises INVALID.
            let first = operands.iter().find(|value| value.is_nan())?;
            return Some(FpResult {
                value: first.quieted(),
                status: if operands.iter().any(|value| value.is_signaling()) {
                    FpStatus::INVALID
                } else {
                    FpStatus::NONE
                },
            });
        }
        if model == FpModel::Riscv64 {
            let first = operands.iter().find(|value| value.is_nan())?;
            return Some(FpResult {
                value: first.default_nan(model),
                status: if operands.iter().any(|value| value.is_signaling()) {
                    FpStatus::INVALID
                } else {
                    FpStatus::NONE
                },
            });
        }
        for signaling in [true, false] {
            for &value in operands {
                if value.is_nan() && (!signaling || value.is_signaling()) {
                    return Some(FpResult {
                        value: value.quieted(),
                        status: if signaling {
                            FpStatus::INVALID
                        } else {
                            FpStatus::NONE
                        },
                    });
                }
            }
        }
        None
    }

    /// APFloat detects tininess after rounding. The admitted Arm profile
    /// detects it before rounding: a tiny inexact value rounding up to the
    /// minimum normal still raises UFC. Only that boundary needs a second,
    /// directed evaluation; no approximate host arithmetic is involved.
    fn target_result(
        self,
        model: FpModel,
        raw: rustc_apfloat::StatusAnd<u128>,
        toward_zero: impl FnOnce() -> u128,
        beyond_exponent_range: impl FnOnce() -> bool,
        tiny_after_rounding: impl FnOnce() -> bool,
    ) -> FpResult<Self> {
        let mut value = Self {
            bits: raw.value,
            ..self
        };
        let mut status = FpStatus::engine(raw.status);
        if model != FpModel::Aarch64 {
            // The engine rounds into the subnormal range before it decides.
            // IEEE 754 rounds as if the exponent range were unbounded.
            status = status.without(FpStatus::UNDERFLOW);
            if status.contains(FpStatus::INEXACT) && tiny_after_rounding() {
                status = status.union(FpStatus::UNDERFLOW);
            }
        }
        let (sign, minimum, largest) = match self.kind {
            FloatKind::F16 => (1u128 << 15, 1u128 << 10, 0x7bff),
            FloatKind::BF16 => (1u128 << 15, 1u128 << 7, 0x7f7f),
            FloatKind::F32 => (1u128 << 31, 1u128 << 23, 0x7f7fffff),
            FloatKind::F64 => (1u128 << 63, 1u128 << 52, 0x7fefffffffffffff),
            FloatKind::F128 => (
                1u128 << 127,
                1u128 << 112,
                0x7ffeffffffffffffffffffffffffffff,
            ),
            FloatKind::X87 => (
                1u128 << 79,
                (1u128 << 64) | (1u128 << 63),
                (0x7ffeu128 << 64) | 0xffff_ffff_ffff_ffff,
            ),
        };
        if model == FpModel::Aarch64
            && status.contains(FpStatus::INEXACT)
            && !status.contains(FpStatus::UNDERFLOW)
            && value.bits & !sign == minimum
            && toward_zero() & !sign < minimum
        {
            status = status.union(FpStatus::UNDERFLOW);
        }
        // This APFloat pin drops OVERFLOW when overflow_result chooses the
        // largest finite value. A wider toward-zero calculation distinguishes
        // exponent overflow from merely rounding down just above max-finite.
        if status.contains(FpStatus::INEXACT)
            && !status.contains(FpStatus::OVERFLOW)
            && value.bits & !sign == largest
            && beyond_exponent_range()
        {
            status = status.union(FpStatus::OVERFLOW);
        }
        if value.is_nan() {
            value = value.default_nan(model);
        }
        FpResult { value, status }
    }

    pub fn target_binary_round(
        self,
        other: Self,
        op: FiniteOp,
        rounding: FpRounding,
    ) -> Option<FpResult<Self>> {
        let model = FpModel::implied([self.kind, other.kind]);
        self.target_binary_round_in(model, other, op, rounding)
    }

    pub fn target_binary_round_in(
        self,
        model: FpModel,
        other: Self,
        op: FiniteOp,
        rounding: FpRounding,
    ) -> Option<FpResult<Self>> {
        if self.kind != other.kind
            || !self.executable_scalar()
            || !(self.is_canonical() && other.is_canonical())
            || (self.kind == FloatKind::X87 && model != FpModel::X86_64)
        {
            return None;
        }
        if let Some(nan) = Self::target_nan(model, &[self, other]) {
            return Some(nan);
        }
        let evaluate = |round| {
            with_format!(self.kind, F, {
                let a = F::from_bits(self.bits);
                let b = F::from_bits(other.bits);
                match op {
                    FiniteOp::Add => a.add_r(b, round),
                    FiniteOp::Sub => a.sub_r(b, round),
                    FiniteOp::Mul => a.mul_r(b, round),
                    FiniteOp::Div => a.div_r(b, round),
                }
                .map(Float::to_bits)
            })
        };
        Some(self.target_result(
            model,
            evaluate(rounding.engine()),
            || evaluate(Round::TowardZero).value,
            || {
                let a = self.as_range_quad();
                let b = other.as_range_quad();
                let result = match op {
                    FiniteOp::Add => a.add_r(b, Round::TowardZero),
                    FiniteOp::Sub => a.sub_r(b, Round::TowardZero),
                    FiniteOp::Mul => a.mul_r(b, Round::TowardZero),
                    FiniteOp::Div => a.div_r(b, Round::TowardZero),
                };
                self.beyond_range(result.value)
            },
            || self.tiny_after_rounding(rounding.engine(), Exact::Binary(op, self, other)),
        ))
    }

    /// Explicit a*b+c, one rounding. Arm FMADD examines NaNs in addend, a, b
    /// order. The qualified hosted binary128 fmal has the same signaling
    /// priority, but quiet multiplicand NaNs precede a quiet addend. A quiet
    /// addend does not hide invalid zero*infinity in either implementation.
    pub fn target_fma_round(
        self,
        multiplier: Self,
        addend: Self,
        rounding: FpRounding,
    ) -> Option<FpResult<Self>> {
        self.target_fma_round_in(FpModel::Aarch64, multiplier, addend, rounding)
    }

    pub fn target_fma_round_in(
        self,
        model: FpModel,
        multiplier: Self,
        addend: Self,
        rounding: FpRounding,
    ) -> Option<FpResult<Self>> {
        if self.kind != multiplier.kind
            || self.kind != addend.kind
            || !self.executable_scalar()
            || self.kind == FloatKind::X87
        {
            return None;
        }
        // The hosted `fma` of x86-64 computes `x * y + z` in SSE2 where it
        // meets a NaN, so it looks at the operands in that order. A product
        // of zero and infinity gives the indefinite also beside a NaN addend.
        let order = if model == FpModel::X86_64 {
            [self, multiplier, addend]
        } else {
            [addend, self, multiplier]
        };
        if let Some(mut nan) = Self::target_nan(model, &order) {
            if self.kind == FloatKind::F128 && nan.status == FpStatus::NONE {
                nan = Self::target_nan(model, &[self, multiplier, addend]).unwrap();
            }
            let infinity = |v: Self| !v.is_finite() && !v.is_nan();
            if (model == FpModel::X86_64 || !nan.status.contains(FpStatus::INVALID))
                && ((self.is_zero() && infinity(multiplier))
                    || (multiplier.is_zero() && infinity(self)))
            {
                return Some(FpResult {
                    value: self.default_nan(model),
                    status: FpStatus::INVALID,
                });
            }
            return Some(nan);
        }
        let evaluate = |round| {
            with_format!(
                self.kind,
                F,
                F::from_bits(self.bits)
                    .mul_add_r(
                        F::from_bits(multiplier.bits),
                        F::from_bits(addend.bits),
                        round,
                    )
                    .map(Float::to_bits)
            )
        };
        Some(self.target_result(
            model,
            evaluate(rounding.engine()),
            || evaluate(Round::TowardZero).value,
            || {
                self.beyond_range(
                    self.as_range_quad()
                        .mul_add_r(
                            multiplier.as_range_quad(),
                            addend.as_range_quad(),
                            Round::TowardZero,
                        )
                        .value,
                )
            },
            || {
                let operation = Exact::Fma(self, multiplier, addend);
                self.tiny_after_rounding(rounding.engine(), operation)
            },
        ))
    }

    fn as_range_quad(self) -> RangeQuad {
        fn convert<F: FloatConvert<RangeQuad>>(value: F) -> RangeQuad {
            value.convert_r(Round::TowardZero, &mut false).value
        }
        with_format!(self.kind, F, convert(F::from_bits(self.bits)))
    }

    /// Whether `operation`, rounded to the precision of this format with an
    /// unbounded exponent range, is nonzero and below the minimum normal
    /// number.
    fn tiny_after_rounding(self, round: Round, operation: Exact) -> bool {
        match self.kind {
            FloatKind::F32 => wide_tiny::<IeeeFloat<WideSingle>>(-126, round, operation),
            FloatKind::F64 => wide_tiny::<IeeeFloat<WideDouble>>(-1022, round, operation),
            FloatKind::F128 => wide_tiny::<RangeQuad>(-16382, round, operation),
            FloatKind::F16 | FloatKind::BF16 => false,
            FloatKind::X87 => wide_tiny::<IeeeFloat<WideX87>>(-16382, round, operation),
        }
    }

    fn beyond_range(self, value: RangeQuad) -> bool {
        let threshold = match self.kind {
            FloatKind::F16 => 16,
            FloatKind::F32 | FloatKind::BF16 => 128,
            FloatKind::F64 => 1024,
            FloatKind::F128 | FloatKind::X87 => 16384,
        };
        value.abs() >= RangeQuad::from_u128(1).value.scalbn(threshold)
    }

    /// `signaling` distinguishes FCMP-like quiet predicates from FCMPE-like
    /// ordered C comparisons. Unordered is a numeric outcome, not poison.
    pub fn target_compare(
        self,
        other: Self,
        signaling: bool,
    ) -> Option<FpResult<Option<Ordering>>> {
        if self.kind != other.kind
            || !self.executable_scalar()
            || !(self.is_canonical() && other.is_canonical())
        {
            return None;
        }
        Some(FpResult {
            value: self.compare(other),
            status: if self.is_signaling()
                || other.is_signaling()
                || (signaling && (self.is_nan() || other.is_nan()))
            {
                FpStatus::INVALID
            } else {
                FpStatus::NONE
            },
        })
    }

    /// A half format is a source or a target here too: a conversion is the
    /// one numeric operation on it (EvoIR 3.13.6).
    pub fn target_convert_round(
        self,
        kind: FloatKind,
        rounding: FpRounding,
    ) -> Option<FpResult<Self>> {
        let model = FpModel::implied([self.kind, kind]);
        self.target_convert_round_in(model, kind, rounding)
    }

    pub fn target_convert_round_in(
        self,
        model: FpModel,
        kind: FloatKind,
        rounding: FpRounding,
    ) -> Option<FpResult<Self>> {
        if !self.is_canonical()
            || ((self.kind == FloatKind::X87 || kind == FloatKind::X87) && model != FpModel::X86_64)
        {
            return None;
        }
        if self.kind == kind {
            return Some(FpResult {
                value: self,
                status: FpStatus::NONE,
            });
        }
        if !self.is_finite() {
            return Some(FpResult {
                value: self.target_convert_in(model, kind)?,
                status: if self.is_signaling() {
                    FpStatus::INVALID
                } else {
                    FpStatus::NONE
                },
            });
        }
        fn convert<
            F: Float
                + FloatConvert<Half>
                + FloatConvert<BFloat>
                + FloatConvert<Single>
                + FloatConvert<Double>
                + FloatConvert<Quad>
                + FloatConvert<X87DoubleExtended>,
        >(
            value: F,
            kind: FloatKind,
            round: Round,
        ) -> rustc_apfloat::StatusAnd<u128> {
            with_format!(kind, T, {
                let result: rustc_apfloat::StatusAnd<T> = value.convert_r(round, &mut false);
                result.map(Float::to_bits)
            })
        }
        let evaluate =
            |round| with_format!(self.kind, F, convert(F::from_bits(self.bits), kind, round));
        let target = Self { kind, bits: 0 };
        Some(target.target_result(
            model,
            evaluate(rounding.engine()),
            || evaluate(Round::TowardZero).value,
            || target.beyond_range(self.as_range_quad()),
            || target.tiny_after_rounding(rounding.engine(), Exact::Convert(self)),
        ))
    }

    pub fn from_signed_round(kind: FloatKind, value: i128, rounding: FpRounding) -> FpResult<Self> {
        let result = with_format!(
            kind,
            F,
            F::from_i128_r(value, rounding.engine()).map(Float::to_bits)
        );
        Self::integer_result(kind, result, value.unsigned_abs())
    }

    pub fn from_unsigned_round(
        kind: FloatKind,
        value: u128,
        rounding: FpRounding,
    ) -> FpResult<Self> {
        let result = with_format!(
            kind,
            F,
            F::from_u128_r(value, rounding.engine()).map(Float::to_bits)
        );
        Self::integer_result(kind, result, value)
    }

    /// An integer is never tiny. A magnitude at or above the binade past the
    /// largest finite value overflows, also when a directed rounding gives
    /// the largest finite value; this APFloat pin drops OVERFLOW there. Only
    /// binary16 has such a binade below 2^128.
    fn integer_result(
        kind: FloatKind,
        result: rustc_apfloat::StatusAnd<u128>,
        magnitude: u128,
    ) -> FpResult<Self> {
        let mut status = FpStatus::engine(result.status);
        if kind == FloatKind::F16 && magnitude >= 1 << 16 {
            status = status.union(FpStatus::OVERFLOW).union(FpStatus::INEXACT);
        }
        FpResult {
            value: Self {
                kind,
                bits: result.value,
            },
            status,
        }
    }

    /// C always truncates toward zero. Out-of-domain input has no C value;
    /// status never turns APFloat's invalid fallback into a defined conversion.
    pub fn to_integer_status(self, width: u16, signed: bool) -> Option<FpResult<Option<u128>>> {
        if !(1..=128).contains(&width) || !self.is_canonical() {
            return None;
        }
        let result = with_format!(self.kind, F, {
            let value = F::from_bits(self.bits);
            if signed {
                value
                    // APFloat's signed conversion delegates positive values
                    // to an unsigned width-1 conversion; width zero panics.
                    // Convert the singleton signed width through bits<2>,
                    // then enforce its actual {-1, 0} domain below.
                    .to_i128_r(usize::from(width.max(2)), Round::TowardZero, &mut false)
                    .map(|v| v as u128)
            } else {
                value.to_u128_r(usize::from(width), Round::TowardZero, &mut false)
            }
        });
        let status = FpStatus::engine(result.status);
        if signed && width == 1 && result.value != 0 && result.value != u128::MAX {
            return Some(FpResult {
                value: None,
                status: FpStatus::INVALID,
            });
        }
        Some(FpResult {
            value: (!status.contains(FpStatus::INVALID)).then_some(result.value),
            status,
        })
    }
}
