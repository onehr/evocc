//! Binary128 for RISC-V64 (`docs/design/riscv64-linux.md`, Section 3.4).
//!
//! FLEN is 64, so no register holds a binary128 value. Lowering keeps one as
//! a pair of `gpr64` registers, low half first, exactly as it keeps a
//! `bits<128>`, and the external ABI passes it in the integer convention. An
//! operation is a call of the libgcc helper that the target measures
//! (`crate::floating::helpers`); the call carries its uses, definitions and
//! clobbers like any other, and sets or reads the environment when it is
//! strict. A helper that returns a pair, a word or a floating-point value
//! defines the registers of that kind.
//!
//! The thread-local flag set by `scope` is what lets the shared rules see
//! that a binary128 value is a pair: `is_pair` and `class_of` ask it.

use std::cell::Cell;

use evocc_evoir::{FloatingInst, FloatingOp};
use evocc_types::{
    floating::{FloatBits, FpRounding},
    FloatKind,
};

use crate::lower::*;

thread_local! {
    static QUAD_IN_GPRS: Cell<bool> = const { Cell::new(false) };
}

/// While the value lives, lowering for RISC-V64 holds a binary128 value in two
/// general registers.
pub(crate) struct Scope(bool);

impl Drop for Scope {
    fn drop(&mut self) {
        QUAD_IN_GPRS.with(|flag| flag.set(self.0));
    }
}

/// Open the scope when `target` is RISC-V64.
pub(crate) fn scope(target: Target) -> Scope {
    let before = QUAD_IN_GPRS.with(Cell::get);
    QUAD_IN_GPRS.with(|flag| flag.set(target.isa() == crate::Isa::Riscv64));
    Scope(before)
}

/// Whether `ty` is a binary128 value that lives in two general registers.
pub(crate) fn pair(ty: &EvoIRType) -> bool {
    *ty == EvoIRType::F128 && QUAD_IN_GPRS.with(Cell::get)
}

/// Whether lowering is holding binary128 in general registers.
pub(crate) fn in_general_registers() -> bool {
    QUAD_IN_GPRS.with(Cell::get)
}

/// The registers that a helper's result of type `ty` arrives in.
fn result_classes(ty: &EvoIRType) -> Vec<RegClass> {
    match ty {
        EvoIRType::F128 | EvoIRType::Bits(128) => vec![RegClass::Gpr64; 2],
        EvoIRType::F32 => vec![RegClass::Simd32],
        EvoIRType::F64 => vec![RegClass::Simd64],
        EvoIRType::Bits(1..=32) => vec![RegClass::Gpr32],
        _ => vec![RegClass::Gpr64],
    }
}

/// An argument register for a helper: a word is sign-extended to 64 bits, as
/// every LP64D argument is.
fn argument(l: &mut Lowerer, out: &mut Vec<MInst>, value: VReg) -> VReg {
    if value.class == RegClass::Gpr32 {
        l.sign_extend(out, value, 32, Width::X)
    } else {
        value
    }
}

fn call(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    symbol: &str,
    args: Vec<VReg>,
    strict: bool,
) -> Result<Vec<VReg>, String> {
    let helper =
        crate::floating::helpers::qualified(symbol).ok_or("unqualified binary128 helper")?;
    let args = args.into_iter().map(|arg| argument(l, out, arg)).collect();
    // A word comes back sign-extended in a 64-bit register; inside, its upper
    // half is zero.
    let (mut results, mut values, mut words) = (Vec::new(), Vec::new(), Vec::new());
    for class in result_classes(helper.result_type()) {
        if class == RegClass::Gpr32 {
            let wide = l.fresh(RegClass::Gpr64);
            let word = l.fresh(RegClass::Gpr32);
            words.push(MInst::Mov {
                dst: word,
                src: wide,
            });
            results.push(wide);
            values.push(word);
        } else {
            let reg = l.fresh(class);
            results.push(reg);
            values.push(reg);
        }
    }
    out.push(MInst::FpEnvCheck { strict });
    out.push(MInst::Bl {
        symbol: symbol.into(),
        args,
        results,
        fp_mode: Some(if strict {
            crate::FpCallMode::Strict
        } else {
            crate::FpCallMode::Fixed
        }),
        returns_twice: false,
    });
    out.extend(words);
    Ok(values)
}

fn magnitude_less(l: &mut Lowerer, out: &mut Vec<MInst>, lo: VReg, hi: VReg, bound: u128) -> VReg {
    let blo = l.word(out, bound as u64);
    let bhi = l.word(out, (bound >> 64) as u64);
    let high_less = l.compare_into(out, hi, bhi, Width::X, Cond::Lo);
    let high_equal = l.compare_into(out, hi, bhi, Width::X, Cond::Eq);
    let low_less = l.compare_into(out, lo, blo, Width::X, Cond::Lo);
    let tied = l.both(out, high_equal, low_less);
    l.binary(out, BinOp::Orr, high_less, tied, Width::W)
}

/// Truncation is defined on a half-open interval. Compare encodings only, so
/// even signaling NaNs raise nothing while the C undefined-behavior predicate
/// is evaluated.
fn defined(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    (lo, hi): (VReg, VReg),
    width: u16,
    signed: bool,
) -> VReg {
    let magnitude = l.word_binary_imm(out, BinOp::And, hi, 0x7fffffffffffffff);
    let exponent = width - u16::from(signed);
    let positive = FloatBits::parse(FloatKind::F128, &format!("0x1p{exponent}"))
        .unwrap()
        .bits();
    let negative = if signed {
        FloatBits::from_unsigned_round(FloatKind::F128, (1u128 << exponent) + 1, FpRounding::Upward)
            .value
            .bits()
    } else {
        FloatBits::parse(FloatKind::F128, "1").unwrap().bits()
    };
    let yes_positive = magnitude_less(l, out, lo, magnitude, positive);
    let yes_negative = magnitude_less(l, out, lo, magnitude, negative);
    let flags = l.fresh(RegClass::Flags);
    out.push(MInst::CmpImm {
        dst: flags,
        lhs: hi,
        imm: 0,
        width: Width::X,
    });
    let dst = l.fresh(RegClass::Gpr32);
    out.push(MInst::Csel {
        dst,
        flags,
        lhs: yes_negative,
        rhs: yes_positive,
        cond: Cond::Lt,
        width: Width::W,
    });
    dst
}

/// The pair `(lo, hi)` with every bit zero where `predicate` is zero.
fn select_zero(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    (lo, hi): (VReg, VReg),
    predicate: VReg,
) -> (VReg, VReg) {
    (
        floating_select_zero(l, out, lo, predicate),
        floating_select_zero(l, out, hi, predicate),
    )
}

/// An invalid operation for a strict conversion whose input is rejected: a
/// signaling conversion of a NaN raises INVALID and nothing else.
fn raise_invalid(l: &mut Lowerer, out: &mut Vec<MInst>, valid: VReg) {
    let zero = l.fresh(RegClass::Gpr32);
    out.push(MInst::MovImm { dst: zero, imm: 0 });
    let invalid = l.compare_into(out, valid, zero, Width::W, Cond::Eq);
    let nan = l.fresh(RegClass::Gpr32);
    out.push(MInst::MovImm {
        dst: nan,
        imm: 0x7fc00000,
    });
    let bits = floating_select_zero(l, out, nan, invalid);
    let src = l.fresh(RegClass::Simd32);
    out.push(MInst::Floating {
        dst: src,
        op: FloatingOp::FromBits,
        kind: FloatKind::F32,
        args: vec![bits],
        strict: false,
        integer_bits: 0,
    });
    let dst = l.fresh(RegClass::Gpr32);
    out.push(MInst::Floating {
        dst,
        op: FloatingOp::ToSigned,
        kind: FloatKind::F32,
        args: vec![src],
        strict: true,
        integer_bits: 32,
    });
}

/// Lower one operation on binary128 values, or one whose result is one.
pub(crate) fn lower_operation(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    operation: &FloatingInst,
    strict: bool,
) -> Result<(), String> {
    use FloatingOp::*;
    match operation.op {
        Constant(_) | FromBits | ToBits | Neg => bit_forms(l, out, operation),
        ToIntDefined { width, signed } => {
            let input = l.pair(&operation.arguments[0])?;
            let dst = defined(l, out, input, width, signed);
            l.bind(&operation.result, dst);
            Ok(())
        }
        FromSigned | FromUnsigned => from_integer(l, out, operation, strict),
        ToSigned | ToUnsigned => to_integer(l, out, operation, strict),
        Convert => convert(l, out, operation, strict),
        Add | Sub | Mul | Div | Fma => arithmetic(l, out, operation, strict),
        Oeq | Une | Olt | Ole | Ogt | Oge | QuietOlt | QuietOle | QuietOgt | QuietOge => {
            compare(l, out, operation, strict)
        }
        ComplexMul { .. } | ComplexDiv { .. } => Err("complex parts lower to helper calls".into()),
    }
}

/// The forms that move or change bits and raise nothing.
fn bit_forms(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    operation: &FloatingInst,
) -> Result<(), String> {
    let result = &operation.result;
    match operation.op {
        FloatingOp::Constant(bits) => {
            let low = l.word(out, bits as u64);
            let high = l.word(out, (bits >> 64) as u64);
            l.bind_pair(result, low, high);
        }
        FloatingOp::Neg => {
            let (lo, hi) = l.pair(&operation.arguments[0])?;
            let hi = l.word_binary_imm(out, BinOp::Eor, hi, 1u64 << 63);
            l.bind_pair(result, lo, hi);
        }
        _ => {
            let (lo, hi) = l.pair(&operation.arguments[0])?;
            l.bind_pair(result, lo, hi);
        }
    }
    Ok(())
}

/// The libgcc helper that converts an integer of `bits` bits to binary128.
fn integer_suffix(bits: u16) -> &'static str {
    match bits {
        1..=32 => "si",
        33..=64 => "di",
        _ => "ti",
    }
}

fn from_integer(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    operation: &FloatingInst,
    strict: bool,
) -> Result<(), String> {
    let signed = operation.op == FloatingOp::FromSigned;
    let input = &operation.arguments[0];
    let bits = significant_bits(&input.ty);
    let args = if bits == 128 {
        l.registers(input)?
    } else {
        let input = l.reg(input)?;
        let width = width_of(input.class);
        vec![if signed {
            l.sign_extend(out, input, bits, width)
        } else {
            l.zero_extend(out, input, bits, width)
        }]
    };
    let symbol = format!(
        "__float{}{}tf",
        if signed { "" } else { "un" },
        integer_suffix(bits)
    );
    let results = call(l, out, &symbol, args, strict)?;
    l.bind_pair(&operation.result, results[0], results[1]);
    Ok(())
}

/// The total conversion of EvoIR: the helper sees the operand only where
/// truncation fits, and zero elsewhere.
fn to_integer(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    operation: &FloatingInst,
    strict: bool,
) -> Result<(), String> {
    let signed = operation.op == FloatingOp::ToSigned;
    let result = &operation.result;
    let bits = significant_bits(&result.ty);
    let input = l.pair(&operation.arguments[0])?;
    let valid = defined(l, out, input, bits, signed);
    if strict {
        raise_invalid(l, out, valid);
    }
    let (lo, hi) = select_zero(l, out, input, valid);
    let symbol = format!(
        "__fix{}tf{}",
        if signed { "" } else { "uns" },
        integer_suffix(bits)
    );
    let outputs = call(l, out, &symbol, vec![lo, hi], strict)?;
    if bits == 128 {
        l.bind_pair(result, outputs[0], outputs[1]);
    } else {
        let dst = l.zero_extend(out, outputs[0], bits, width_of(outputs[0].class));
        l.bind(result, dst);
    }
    Ok(())
}

fn convert(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    operation: &FloatingInst,
    strict: bool,
) -> Result<(), String> {
    let source = &operation.arguments[0];
    let result = &operation.result;
    if source.ty == result.ty {
        if pair(&source.ty) {
            let (lo, hi) = l.pair(source)?;
            l.bind_pair(result, lo, hi);
        } else {
            let input = l.reg(source)?;
            l.bind(result, input);
        }
        return Ok(());
    }
    let (symbol, args) = match (&source.ty, &result.ty) {
        (EvoIRType::F32, EvoIRType::F128) => ("__extendsftf2", vec![l.reg(source)?]),
        (EvoIRType::F64, EvoIRType::F128) => ("__extenddftf2", vec![l.reg(source)?]),
        (EvoIRType::F128, EvoIRType::F32) => ("__trunctfsf2", l.registers(source)?),
        (EvoIRType::F128, EvoIRType::F64) => ("__trunctfdf2", l.registers(source)?),
        _ => return Err("unqualified quad format conversion".into()),
    };
    let results = call(l, out, symbol, args, strict)?;
    if pair(&result.ty) {
        l.bind_pair(result, results[0], results[1]);
    } else {
        l.bind(result, results[0]);
    }
    Ok(())
}

fn arithmetic(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    operation: &FloatingInst,
    strict: bool,
) -> Result<(), String> {
    let mut args = Vec::new();
    for argument in &operation.arguments {
        args.extend(l.registers(argument)?);
    }
    let symbol = match operation.op {
        FloatingOp::Add => "__addtf3",
        FloatingOp::Sub => "__subtf3",
        FloatingOp::Mul => "__multf3",
        FloatingOp::Div => "__divtf3",
        _ => "fmal",
    };
    let results = call(l, out, symbol, args, strict)?;
    l.bind_pair(&operation.result, results[0], results[1]);
    Ok(())
}

/// A comparison asks libgcc for the sign of the order. A quiet predicate
/// first asks whether the operands are ordered, and compares zeros when they
/// are not, so that only a signaling NaN raises INVALID.
fn compare(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    operation: &FloatingInst,
    strict: bool,
) -> Result<(), String> {
    use FloatingOp::*;
    let op = operation.op;
    let mut pairs = Vec::new();
    for argument in &operation.arguments {
        pairs.push(l.pair(argument)?);
    }
    let mut ordered = None;
    if matches!(op, QuietOlt | QuietOle | QuietOgt | QuietOge) {
        let args = pairs.iter().flat_map(|(lo, hi)| [*lo, *hi]).collect();
        let unordered = call(l, out, "__unordtf2", args, strict)?[0];
        let zero = l.fresh(RegClass::Gpr32);
        out.push(MInst::MovImm { dst: zero, imm: 0 });
        let valid = l.compare_into(out, unordered, zero, Width::W, Cond::Eq);
        pairs = pairs
            .into_iter()
            .map(|value| select_zero(l, out, value, valid))
            .collect();
        ordered = Some(valid);
    }
    let (symbol, cond) = match op {
        Oeq => ("__eqtf2", Cond::Eq),
        Une => ("__eqtf2", Cond::Ne),
        Olt | QuietOlt => ("__letf2", Cond::Lt),
        Ole | QuietOle => ("__letf2", Cond::Le),
        Ogt | QuietOgt => ("__getf2", Cond::Gt),
        _ => ("__getf2", Cond::Ge),
    };
    let args = pairs.iter().flat_map(|(lo, hi)| [*lo, *hi]).collect();
    let raw = call(l, out, symbol, args, strict)?[0];
    let zero = l.fresh(RegClass::Gpr32);
    out.push(MInst::MovImm { dst: zero, imm: 0 });
    let mut dst = l.compare_into(out, raw, zero, Width::W, cond);
    if let Some(valid) = ordered {
        dst = l.both(out, dst, valid);
    }
    l.bind(&operation.result, dst);
    Ok(())
}

/// The parts of a binary128 complex product or quotient. libgcc's helper
/// returns its 32 bytes through memory, so a frame slot is the hidden pointer,
/// the first argument; the four operands follow as pairs, and the last half
/// of the fourth takes the first stack word. The parts are loaded afterwards.
pub(crate) fn complex_parts(
    l: &mut Lowerer,
    out: &mut Vec<MInst>,
    (first, second): (&FloatingInst, Option<&FloatingInst>),
    (symbol, strict): (&str, bool),
) -> Result<(), String> {
    let slot = l.fresh(RegClass::Gpr64);
    out.push(MInst::FrameSlot {
        dst: slot,
        origin: RECORD_ORIGIN_BASE + l.record_origins,
        size: 32,
        align: 16,
    });
    l.record_origins += 1;
    let mut args = vec![slot];
    for argument in &first.arguments {
        args.extend(l.registers(argument)?);
    }
    out.push(MInst::FpEnvCheck { strict });
    out.push(MInst::Bl {
        symbol: symbol.into(),
        args,
        results: Vec::new(),
        fp_mode: Some(if strict {
            crate::FpCallMode::Strict
        } else {
            crate::FpCallMode::Fixed
        }),
        returns_twice: false,
    });
    for operation in std::iter::once(first).chain(second) {
        let imaginary = matches!(
            operation.op,
            FloatingOp::ComplexMul { imaginary: true } | FloatingOp::ComplexDiv { imaginary: true }
        );
        let (low, high) = l.fresh_pair();
        for (dst, offset) in [(low, 0), (high, 8)] {
            out.push(MInst::Load {
                align: 0,
                dst,
                base: slot,
                offset: offset + 16 * i64::from(imaginary),
                kind: LoadKind::X,
                volatile: false,
                mask: None,
                transport: false,
            });
        }
        l.bind_pair(&operation.result, low, high);
    }
    Ok(())
}
