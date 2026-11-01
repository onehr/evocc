//! The x86-64 floating-point model (`docs/design/x86-64-linux.md`, Section
//! 3.10). The default NaN, the conversions and the tininess boundary are what
//! SSE2 produces under `qemu-x86_64 -cpu qemu64` (QEMU 10.0.11). The priority
//! among NaN operands is the first-source rule of the Intel SDM, Table 4-7,
//! which Rosetta follows: QEMU applies the x87 rule to SSE and so prefers the
//! larger significand (`x86_64_floating_units` records the pairs).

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

const X86: FpModel = FpModel::X86_64;
const NEAREST: FpRounding = FpRounding::NearestEven;

fn binary(model: FpModel, a: FloatBits, b: FloatBits, op: FiniteOp) -> (u128, FpStatus) {
    let result = a.target_binary_round_in(model, b, op, NEAREST).unwrap();
    (result.value.bits(), result.status)
}

fn fused(a: FloatBits, b: FloatBits, c: FloatBits) -> (u128, FpStatus) {
    let result = a.target_fma_round_in(X86, b, c, NEAREST).unwrap();
    (result.value.bits(), result.status)
}

#[test]
fn the_model_follows_the_instruction_set() {
    assert_eq!(FpModel::default(), FpModel::Aarch64);
    assert_eq!(
        FpModel::for_isa(evocc_types::Isa::Aarch64),
        FpModel::Aarch64
    );
    assert_eq!(FpModel::for_isa(evocc_types::Isa::X86_64), X86);
}

#[test]
fn an_invalid_operation_gives_the_negative_indefinite() {
    for (zero, infinity, indefinite, positive) in [
        (single(0), single(0x7f800000), 0xffc00000, 0x7fc00000),
        (
            double(0),
            double(0x7ff0000000000000),
            0xfff8000000000000,
            0x7ff8000000000000,
        ),
    ] {
        for (a, b, op) in [
            (zero, zero, FiniteOp::Div),
            (infinity, infinity, FiniteOp::Sub),
            (zero, infinity, FiniteOp::Mul),
            (infinity, infinity, FiniteOp::Div),
        ] {
            assert_eq!(binary(X86, a, b, op), (indefinite, FpStatus::INVALID));
            // The AArch64 default NaN is positive.
            assert_eq!(
                binary(FpModel::Aarch64, a, b, op),
                (positive, FpStatus::INVALID)
            );
        }
    }
}

#[test]
fn the_first_nan_operand_propagates_quieted_and_a_signaling_operand_raises_invalid() {
    let (qa, qb) = (double(0x7ff8000000000001), double(0xfff8000000000002));
    let (sa, sb) = (double(0x7ff0000000000003), double(0xfff0000000000004));
    let one = double(0x3ff0000000000000);
    for op in [FiniteOp::Add, FiniteOp::Sub, FiniteOp::Mul, FiniteOp::Div] {
        // One NaN operand, in either position: SSE2 and QEMU agree.
        assert_eq!(
            binary(X86, qa, one, op),
            (0x7ff8000000000001, FpStatus::NONE)
        );
        assert_eq!(
            binary(X86, one, qb, op),
            (0xfff8000000000002, FpStatus::NONE)
        );
        assert_eq!(
            binary(X86, sa, one, op),
            (0x7ff8000000000003, FpStatus::INVALID)
        );
        assert_eq!(
            binary(X86, one, sb, op),
            (0xfff8000000000004, FpStatus::INVALID)
        );
        // Two NaN operands: the first source operand, also when the second
        // is the signaling one, and INVALID whenever one of them signals.
        assert_eq!(
            binary(X86, qa, qb, op),
            (0x7ff8000000000001, FpStatus::NONE)
        );
        assert_eq!(
            binary(X86, qb, qa, op),
            (0xfff8000000000002, FpStatus::NONE)
        );
        assert_eq!(
            binary(X86, sa, qb, op),
            (0x7ff8000000000003, FpStatus::INVALID)
        );
        assert_eq!(
            binary(X86, qa, sb, op),
            (0x7ff8000000000001, FpStatus::INVALID)
        );
        assert_eq!(
            binary(X86, sb, sa, op),
            (0xfff8000000000004, FpStatus::INVALID)
        );
    }
    // The AArch64 model prefers the signaling NaN in any position.
    assert_eq!(
        binary(FpModel::Aarch64, qa, sb, FiniteOp::Add),
        (0xfff8000000000004, FpStatus::INVALID)
    );
}

/// The hosted `fma` computes `x * y + z` in SSE2 where an operand is a NaN, so
/// the order is x, y, z, and a product of zero and infinity gives the
/// indefinite beside a NaN addend.
#[test]
fn a_fused_multiply_add_takes_the_first_nan_of_x_y_and_z() {
    let (qa, qb) = (double(0x7ff8000000000001), double(0xfff8000000000002));
    let sa = double(0x7ff0000000000003);
    let one = double(0x3ff0000000000000);
    let (zero, infinity) = (double(0), double(0x7ff0000000000000));
    assert_eq!(fused(qa, one, qb), (0x7ff8000000000001, FpStatus::NONE));
    assert_eq!(fused(one, qa, qb), (0x7ff8000000000001, FpStatus::NONE));
    assert_eq!(fused(one, one, qb), (0xfff8000000000002, FpStatus::NONE));
    assert_eq!(fused(sa, one, one), (0x7ff8000000000003, FpStatus::INVALID));
    assert_eq!(fused(one, one, sa), (0x7ff8000000000003, FpStatus::INVALID));
    assert_eq!(
        fused(zero, infinity, qa),
        (0xfff8000000000000, FpStatus::INVALID)
    );
    assert_eq!(
        fused(infinity, zero, sa),
        (0xfff8000000000000, FpStatus::INVALID)
    );
    assert_eq!(fused(one, one, one), (0x4000000000000000, FpStatus::NONE));
}

#[test]
fn a_conversion_between_the_formats_keeps_the_sign_and_the_leading_payload() {
    let convert = |value: FloatBits, kind| {
        let result = value.target_convert_round_in(X86, kind, NEAREST).unwrap();
        (result.value.bits(), result.status)
    };
    assert_eq!(
        convert(double(0x7ff8000000000001), FloatKind::F32),
        (0x7fc00000, FpStatus::NONE)
    );
    assert_eq!(
        convert(double(0xfff8000000000002), FloatKind::F32),
        (0xffc00000, FpStatus::NONE)
    );
    assert_eq!(
        convert(double(0xfff0000000000004), FloatKind::F32),
        (0xffc00000, FpStatus::INVALID)
    );
    assert_eq!(
        convert(single(0x7fc00001), FloatKind::F64),
        (0x7ff8000020000000, FpStatus::NONE)
    );
    assert_eq!(
        convert(single(0x7f800003), FloatKind::F64),
        (0x7ff8000060000000, FpStatus::INVALID)
    );
    assert_eq!(
        convert(single(0xff800004), FloatKind::F64),
        (0xfff8000080000000, FpStatus::INVALID)
    );
}

/// `(1 + 2^(1-p)) * min_normal * (1 - 2^(1-p))` is below the minimum normal
/// number, and rounding it at full precision already reaches that number. SSE2
/// reports the inexact result alone, as RISC-V does; the AArch64 profile also
/// reports underflow.
#[test]
fn tininess_is_detected_after_rounding() {
    for (a, b, minimum) in [
        (single(0x00800001), single(0x3f7ffffe), 0x00800000_u128),
        (
            double(0x0010000000000001),
            double(0x3feffffffffffffe),
            0x0010000000000000,
        ),
    ] {
        assert_eq!(
            binary(X86, a, b, FiniteOp::Mul),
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
        binary(X86, single(0x00800000), single(0x3f7fffff), FiniteOp::Mul),
        (0x00800000, FpStatus::UNDERFLOW.union(FpStatus::INEXACT))
    );
    // An exact subnormal result is not.
    assert_eq!(
        binary(X86, single(0x00800000), single(0x40000000), FiniteOp::Div),
        (0x00400000, FpStatus::NONE)
    );
}
