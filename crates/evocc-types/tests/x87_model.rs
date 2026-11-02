//! The x87 model of `FpModel::X86_64` (EvoIR 3.13.7). The rows of
//! `tests/fixtures/x87-model-rows.txt` are what the x87 produces under
//! `qemu-x86_64 -cpu qemu64` (QEMU 10.0.11): random operands near the
//! exponent limits in the four rounding modes, every pair of NaN operands,
//! the default NaN, tininess after rounding, and the narrowing and widening
//! of NaNs. Rosetta gives the same rows, except for the denormal-operand
//! flag, which the model does not have.

use evocc_types::{
    floating::{FiniteOp, FloatBits, FpModel, FpRounding, FpStatus},
    FloatKind,
};

const ROWS: &str = include_str!("../../../tests/fixtures/x87-model-rows.txt");
const MODEL: FpModel = FpModel::X86_64;

fn bits(kind: FloatKind, hex: &str) -> FloatBits {
    FloatBits::from_bits(kind, u128::from_str_radix(hex, 16).unwrap()).unwrap()
}

fn x87(hex: &str) -> FloatBits {
    bits(FloatKind::X87, hex)
}

/// The x87 status word, without the denormal and stack bits.
fn status(word: &str) -> FpStatus {
    let word = u32::from_str_radix(word, 16).unwrap();
    [
        (0x01, FpStatus::INVALID),
        (0x04, FpStatus::DIV_BY_ZERO),
        (0x08, FpStatus::OVERFLOW),
        (0x10, FpStatus::UNDERFLOW),
        (0x20, FpStatus::INEXACT),
    ]
    .iter()
    .filter(|(bit, _)| word & bit != 0)
    .fold(FpStatus::NONE, |all, (_, one)| all.union(*one))
}

fn rounding(mode: &str) -> FpRounding {
    match mode {
        "0" => FpRounding::NearestEven,
        "1" => FpRounding::Downward,
        "2" => FpRounding::Upward,
        _ => FpRounding::TowardZero,
    }
}

#[test]
fn the_rows_of_the_hardware_are_the_rows_of_the_model() {
    let (mut binary, mut conversions) = (0, 0);
    for line in ROWS.lines().filter(|line| !line.starts_with('#')) {
        let f: Vec<&str> = line.split_whitespace().collect();
        match f[0] {
            "bin" => {
                let op = match f[1] {
                    "+" => FiniteOp::Add,
                    "-" => FiniteOp::Sub,
                    "*" => FiniteOp::Mul,
                    _ => FiniteOp::Div,
                };
                let got = x87(f[3])
                    .target_binary_round_in(MODEL, x87(f[4]), op, rounding(f[2]))
                    .unwrap();
                assert_eq!(
                    (got.value.bits(), got.status),
                    (x87(f[5]).bits(), status(f[6])),
                    "{line}"
                );
                binary += 1;
            }
            "cvt" => {
                let (source, target, input, want) = match f[1] {
                    "to32" => (FloatKind::X87, FloatKind::F32, f[2], f[3]),
                    "to64" => (FloatKind::X87, FloatKind::F64, f[2], f[3]),
                    "from32" => (FloatKind::F32, FloatKind::X87, f[2], f[3]),
                    _ => (FloatKind::F64, FloatKind::X87, f[2], f[3]),
                };
                let got = bits(source, input)
                    .target_convert_round_in(MODEL, target, FpRounding::NearestEven)
                    .unwrap();
                assert_eq!(
                    (got.value.bits(), got.status),
                    (bits(target, want).bits(), status(f[4])),
                    "{line}"
                );
                conversions += 1;
            }
            other => panic!("unknown row kind {other}"),
        }
    }
    assert!(binary > 2000 && conversions == 16, "{binary} {conversions}");
}

#[test]
fn an_encoding_that_the_hardware_refuses_is_not_computed() {
    let one = x87("3fff8000000000000000");
    for pattern in [
        "3fff0000000000000000", // an unnormal: nonzero exponent, integer bit clear
        "00008000000000000001", // a pseudo-denormal: zero exponent, integer bit set
        "7fff0000000000000000", // a pseudo-infinity
        "7fff0000000000000001", // a pseudo-NaN
    ] {
        let bad = x87(pattern);
        assert!(!bad.is_canonical(), "{pattern}");
        assert!(bad
            .target_binary_round_in(MODEL, one, FiniteOp::Add, FpRounding::NearestEven)
            .is_none());
        assert!(one
            .target_binary_round_in(MODEL, bad, FiniteOp::Mul, FpRounding::NearestEven)
            .is_none());
        assert!(bad.target_compare(one, false).is_none());
        assert!(bad
            .target_convert_round_in(MODEL, FloatKind::F64, FpRounding::NearestEven)
            .is_none());
        assert!(bad.to_integer_status(64, true).is_none());
    }
    for pattern in [
        "00000000000000000000", // zero
        "00000000000000000001", // the smallest denormal
        "00018000000000000000", // the smallest normal
        "7ffe8000000000000000",
        "7fff8000000000000000", // infinity
        "7fffc000000000000001", // a quiet NaN
        "7fff8000000000000001", // a signaling NaN
    ] {
        assert!(x87(pattern).is_canonical(), "{pattern}");
    }
}

#[test]
fn a_conversion_to_an_integer_truncates_and_an_overflow_has_no_value() {
    let value = |text: &str| FloatBits::parse(FloatKind::X87, text).unwrap();
    let truncated =
        |text: &str, width, signed| value(text).to_integer_status(width, signed).unwrap();
    // 0.5 and -1.5 are inexact.
    assert_eq!(truncated("0.5", 32, true).value, Some(0));
    assert_eq!(truncated("0.5", 32, true).status, FpStatus::INEXACT);
    // A signed result is sign-extended to 128 bits.
    assert_eq!(truncated("-1.5", 32, true).value, Some((-1i128) as u128));
    // The edges of the 64-bit ranges are exact in a 64-bit significand.
    assert_eq!(
        truncated("9223372036854775807", 64, true).value,
        Some(u128::from(i64::MAX as u64))
    );
    assert_eq!(truncated("9223372036854775808", 64, true).value, None);
    assert_eq!(
        truncated("9223372036854775808", 64, true).status,
        FpStatus::INVALID
    );
    assert_eq!(
        truncated("18446744073709551615", 64, false).value,
        Some(u128::from(u64::MAX))
    );
    assert_eq!(truncated("18446744073709551616", 64, false).value, None);
    assert_eq!(truncated("-1", 64, false).value, None);
    assert_eq!(truncated("-0.9", 64, false).value, Some(0));
}

#[test]
fn an_integer_converts_exactly_up_to_64_bits() {
    for value in [0i128, 1, -1, i64::MAX as i128, i64::MIN as i128, 1 << 62] {
        let converted =
            FloatBits::from_signed_round(FloatKind::X87, value, FpRounding::NearestEven);
        assert_eq!(converted.status, FpStatus::NONE, "{value}");
    }
    let top = FloatBits::from_unsigned_round(
        FloatKind::X87,
        u128::from(u64::MAX),
        FpRounding::NearestEven,
    );
    assert_eq!(top.status, FpStatus::NONE);
    assert_eq!(top.value.bits(), 0x403e_ffff_ffff_ffff_ffff);
    // 2^64 + 1 needs 65 bits.
    let odd =
        FloatBits::from_unsigned_round(FloatKind::X87, (1u128 << 64) + 1, FpRounding::NearestEven);
    assert_eq!(odd.status, FpStatus::INEXACT);
    let up = FloatBits::from_unsigned_round(FloatKind::X87, (1u128 << 64) + 1, FpRounding::Upward);
    assert_eq!(up.value.bits(), 0x403f_8000_0000_0000_0001);
}

#[test]
fn the_comparisons_follow_the_hardware() {
    let quiet = x87("7fffc000000000000001");
    let signaling = x87("7fff8000000000000001");
    let one = x87("3fff8000000000000000");
    // `fucomip` raises INVALID for a signaling NaN, `fcomip` for any NaN.
    assert_eq!(
        quiet.target_compare(one, false).unwrap().status,
        FpStatus::NONE
    );
    assert_eq!(
        quiet.target_compare(one, true).unwrap().status,
        FpStatus::INVALID
    );
    assert_eq!(
        signaling.target_compare(one, false).unwrap().status,
        FpStatus::INVALID
    );
    assert_eq!(quiet.target_compare(one, true).unwrap().value, None);
    assert_eq!(
        one.target_compare(one, true).unwrap().value,
        Some(std::cmp::Ordering::Equal)
    );
}
