//! The RISC-V64 floating-point model (`docs/design/riscv64-linux.md`, Section
//! 3.10). Every expected bit pattern and status comes from the F and D
//! instructions and the libgcc binary128 helpers under QEMU, as the design's
//! `nanbox`, `floating` and `tiny_boundary` probes record them.

use evocc_types::{
    floating::{FiniteOp, FloatBits, FpModel, FpRounding, FpStatus},
    FloatKind,
};

fn single(bits: u128) -> FloatBits {
    FloatBits::from_bits(FloatKind::F32, bits).unwrap()
}
fn double(bits: u128) -> FloatBits {
    FloatBits::from_bits(FloatKind::F64, bits).unwrap()
}
fn quad(bits: u128) -> FloatBits {
    FloatBits::from_bits(FloatKind::F128, bits).unwrap()
}

const RISCV: FpModel = FpModel::Riscv64;
const NEAREST: FpRounding = FpRounding::NearestEven;

fn binary(model: FpModel, a: FloatBits, b: FloatBits, op: FiniteOp) -> (u128, FpStatus) {
    let result = a.target_binary_round_in(model, b, op, NEAREST).unwrap();
    (result.value.bits(), result.status)
}

#[test]
fn the_model_follows_the_instruction_set() {
    assert_eq!(FpModel::default(), FpModel::Aarch64);
    assert_eq!(
        FpModel::for_isa(evocc_types::Isa::Aarch64),
        FpModel::Aarch64
    );
    assert_eq!(FpModel::for_isa(evocc_types::Isa::Riscv64), RISCV);
}

#[test]
fn every_nan_result_is_the_canonical_one() {
    let one = [single(0x3f800000), double(0x3ff0000000000000)];
    let quiet = [single(0x7fc00123), double(0x7ff8000000000123)];
    let signaling = [single(0x7f800123), double(0x7ff0000000000123)];
    let canonical = [0x7fc00000, 0x7ff8000000000000];
    for index in 0..2 {
        for op in [FiniteOp::Add, FiniteOp::Sub, FiniteOp::Mul, FiniteOp::Div] {
            // A quiet NaN keeps no payload and raises nothing, in either
            // operand position.
            assert_eq!(
                binary(RISCV, quiet[index], one[index], op),
                (canonical[index], FpStatus::NONE)
            );
            assert_eq!(
                binary(RISCV, one[index], quiet[index], op),
                (canonical[index], FpStatus::NONE)
            );
            // A signaling NaN raises INVALID, and so does a pair.
            assert_eq!(
                binary(RISCV, signaling[index], one[index], op),
                (canonical[index], FpStatus::INVALID)
            );
            assert_eq!(
                binary(RISCV, quiet[index], signaling[index], op),
                (canonical[index], FpStatus::INVALID)
            );
        }
    }
}

#[test]
fn the_aarch64_model_still_propagates_the_payload() {
    let quiet = double(0x7ff8000000000123);
    let one = double(0x3ff0000000000000);
    let result = quiet
        .target_binary_round(one, FiniteOp::Add, NEAREST)
        .unwrap();
    assert_eq!(result.value.bits(), 0x7ff8000000000123);
    let aarch64 = quiet
        .target_binary_round_in(FpModel::Aarch64, one, FiniteOp::Add, NEAREST)
        .unwrap();
    assert_eq!(aarch64, result);
}

#[test]
fn invalid_operations_without_a_nan_operand_give_the_canonical_nan() {
    let zero = double(0);
    let infinity = double(0x7ff0000000000000);
    for (a, b, op) in [
        (zero, zero, FiniteOp::Div),
        (infinity, infinity, FiniteOp::Sub),
        (zero, infinity, FiniteOp::Mul),
        (infinity, infinity, FiniteOp::Div),
    ] {
        assert_eq!(
            binary(RISCV, a, b, op),
            (0x7ff8000000000000, FpStatus::INVALID)
        );
    }
    // Division of a finite number by zero is an infinity, not a NaN.
    assert_eq!(
        binary(RISCV, double(0x3ff0000000000000), zero, FiniteOp::Div),
        (0x7ff0000000000000, FpStatus::DIV_BY_ZERO)
    );
}

#[test]
fn a_fused_multiply_add_raises_invalid_for_zero_times_infinity_beside_a_quiet_nan() {
    let zero = double(0);
    let infinity = double(0x7ff0000000000000);
    let quiet = double(0x7ff8000000000123);
    let one = double(0x3ff0000000000000);
    let invalid = |a: FloatBits, b: FloatBits, c: FloatBits| {
        let result = a.target_fma_round_in(RISCV, b, c, NEAREST).unwrap();
        (result.value.bits(), result.status)
    };
    assert_eq!(
        invalid(zero, infinity, quiet),
        (0x7ff8000000000000, FpStatus::INVALID)
    );
    assert_eq!(
        invalid(infinity, zero, quiet),
        (0x7ff8000000000000, FpStatus::INVALID)
    );
    assert_eq!(
        invalid(one, one, quiet),
        (0x7ff8000000000000, FpStatus::NONE)
    );
    assert_eq!(
        invalid(quiet, one, double(0x7ff0000000000001)),
        (0x7ff8000000000000, FpStatus::INVALID)
    );
    // The AArch64 model gives the addend's payload where RISC-V gives none.
    assert_eq!(
        one.target_fma_round(one, quiet, NEAREST)
            .unwrap()
            .value
            .bits(),
        0x7ff8000000000123
    );
}

#[test]
fn narrowing_gives_the_canonical_nan_and_the_extension_to_binary128_keeps_the_payload() {
    let convert = |value: FloatBits, kind| {
        let result = value.target_convert_round_in(RISCV, kind, NEAREST).unwrap();
        (result.value.bits(), result.status)
    };
    assert_eq!(
        convert(single(0x7fc00123), FloatKind::F64),
        (0x7ff8000000000000, FpStatus::NONE)
    );
    assert_eq!(
        convert(single(0x7f800123), FloatKind::F64),
        (0x7ff8000000000000, FpStatus::INVALID)
    );
    assert_eq!(
        convert(double(0x7ff8000000000123), FloatKind::F32),
        (0x7fc00000, FpStatus::NONE)
    );
    assert_eq!(
        convert(double(0x7ff0000000000123), FloatKind::F32),
        (0x7fc00000, FpStatus::INVALID)
    );
    // libgcc's __extenddftf2 widens the payload and quiets a signaling NaN.
    assert_eq!(
        convert(double(0x7ff8000000000123), FloatKind::F128),
        (0x7fff8000000000123000000000000000, FpStatus::NONE)
    );
    assert_eq!(
        convert(double(0x7ff0000000000123), FloatKind::F128),
        (0x7fff8000000000123000000000000000, FpStatus::INVALID)
    );
    // Infinities and the sign of a zero are no NaN.
    assert_eq!(
        convert(double(0xfff0000000000000), FloatKind::F32),
        (0xff800000, FpStatus::NONE)
    );
    // __trunctfsf2 and __trunctfdf2 drop the sign and the payload.
    let negative = quad(0xffff8000000000000000000000000042);
    let signaling = quad(0xffff0000000000000000000000000001);
    assert_eq!(
        convert(negative, FloatKind::F32),
        (0x7fc00000, FpStatus::NONE)
    );
    assert_eq!(
        convert(negative, FloatKind::F64),
        (0x7ff8000000000000, FpStatus::NONE)
    );
    assert_eq!(
        convert(signaling, FloatKind::F32),
        (0x7fc00000, FpStatus::INVALID)
    );
    // __extenddftf2 keeps the sign.
    assert_eq!(
        convert(double(0xfff8000000000042), FloatKind::F128),
        (0xffff8000000000042000000000000000, FpStatus::NONE)
    );
}

#[test]
fn binary128_arithmetic_returns_the_libgcc_canonical_nan() {
    let one = quad(0x3fff0000000000000000000000000000);
    let quiet = quad(0x7fff8000000000000000000000000123);
    let signaling = quad(0x7fff0000000000000000000000000123);
    let canonical = 0x7fff8000000000000000000000000000;
    assert_eq!(
        binary(RISCV, quiet, one, FiniteOp::Add),
        (canonical, FpStatus::NONE)
    );
    assert_eq!(
        binary(RISCV, one, signaling, FiniteOp::Mul),
        (canonical, FpStatus::INVALID)
    );
    assert_eq!(
        binary(RISCV, quad(0), quad(0), FiniteOp::Div),
        (canonical, FpStatus::INVALID)
    );
    // The AArch64 hosted runtime sets every fraction bit.
    assert_eq!(
        binary(FpModel::Aarch64, quad(0), quad(0), FiniteOp::Div),
        (0x7fffffffffffffffffffffffffffffff, FpStatus::INVALID)
    );
}

/// `(1 + 2^(1-p)) * min_normal * (1 - 2^(1-p))` is below the minimum normal
/// number, and rounding it at full precision already reaches that number. The
/// F and D instructions and the libgcc helpers report the inexact result alone
/// (`tiny_boundary.txt`); the AArch64 profile also reports underflow.
#[test]
fn tininess_is_detected_after_rounding() {
    for (a, b, minimum) in [
        (single(0x00800001), single(0x3f7ffffe), 0x00800000_u128),
        (
            double(0x0010000000000001),
            double(0x3feffffffffffffe),
            0x0010000000000000,
        ),
        (
            quad(0x00010000000000000000000000000001),
            quad(0x3ffefffffffffffffffffffffffffffe),
            0x00010000000000000000000000000000,
        ),
    ] {
        assert_eq!(
            binary(RISCV, a, b, FiniteOp::Mul),
            (minimum, FpStatus::INEXACT),
            "{a:?}"
        );
        assert_eq!(
            binary(FpModel::Aarch64, a, b, FiniteOp::Mul),
            (minimum, FpStatus::UNDERFLOW.union(FpStatus::INEXACT)),
            "{a:?}"
        );
    }
    // A subnormal result of an inexact operation is still underflow.
    assert_eq!(
        binary(RISCV, single(0x00800000), single(0x3f7fffff), FiniteOp::Mul),
        (0x00800000, FpStatus::UNDERFLOW.union(FpStatus::INEXACT))
    );
    // An exact subnormal result is not.
    assert_eq!(
        binary(RISCV, single(0x00800000), single(0x40000000), FiniteOp::Div),
        (0x00400000, FpStatus::NONE)
    );
}

/// libgcc's `__trunctfsf2` and `__trunctfdf2` report UNDERFLOW and INEXACT for
/// the smallest binary128 subnormal, which rounds to zero. The unbounded
/// exponent range of the check reaches below that value.
#[test]
fn a_binary128_value_below_every_narrow_subnormal_underflows() {
    let smallest = quad(1);
    let negative = quad(0x80000000000000000000000000000001);
    let tiny = FpStatus::UNDERFLOW.union(FpStatus::INEXACT);
    for (value, bits32, bits64) in [(smallest, 0, 0), (negative, 0x80000000, 0x8000000000000000)] {
        let narrow = value
            .target_convert_round_in(RISCV, FloatKind::F32, NEAREST)
            .unwrap();
        assert_eq!((narrow.value.bits(), narrow.status), (bits32, tiny));
        let narrow = value
            .target_convert_round_in(RISCV, FloatKind::F64, NEAREST)
            .unwrap();
        assert_eq!((narrow.value.bits(), narrow.status), (bits64, tiny));
    }
    // Rounding upward gives the smallest subnormal of the format.
    let upward = smallest
        .target_convert_round_in(RISCV, FloatKind::F32, FpRounding::Upward)
        .unwrap();
    assert_eq!((upward.value.bits(), upward.status), (1, tiny));
}

#[test]
fn the_four_rounding_modes_agree_with_the_instructions() {
    // 1 + 2^-53 is half an ulp above 1 in binary64.
    let one = double(0x3ff0000000000000);
    let half_ulp = double(0x3ca0000000000000);
    for (rounding, bits) in [
        (FpRounding::NearestEven, 0x3ff0000000000000),
        (FpRounding::TowardZero, 0x3ff0000000000000),
        (FpRounding::Downward, 0x3ff0000000000000),
        (FpRounding::Upward, 0x3ff0000000000001),
    ] {
        let result = one
            .target_binary_round_in(RISCV, half_ulp, FiniteOp::Add, rounding)
            .unwrap();
        assert_eq!(
            (result.value.bits(), result.status),
            (bits, FpStatus::INEXACT)
        );
    }
}
