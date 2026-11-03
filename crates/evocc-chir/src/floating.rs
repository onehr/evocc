//! Scalar classification and representation builtins, not library calls.
use crate::{CHirExpr, ExprFacts};
use evocc_common::SourceSpan;
use evocc_types::floating::FloatBits;
use evocc_types::FloatKind;
use evocc_types::{
    ArrayBound, ComplexBase, LayoutError, SysvClass, SysvClasses, TagDefinition, TagState,
    TargetDataLayout, TypeId, TypeInterner, TypeKind,
};

/// What an eightbyte holds: the classes of the psABI (3.2.3) that a record
/// of at most 16 bytes can reach.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Eightbyte {
    NoClass,
    Integer,
    Sse,
    SseUp,
    X87,
    X87Up,
    Memory,
}

impl Eightbyte {
    /// The merge of two classes, by the rules (a) to (f) of the psABI.
    fn merge(self, other: Self) -> Self {
        use Eightbyte::{Integer, Memory, NoClass, X87Up, X87};
        match (self, other) {
            (a, b) if a == b => a,
            (NoClass, b) => b,
            (a, NoClass) => a,
            (Memory, _) | (_, Memory) => Memory,
            (Integer, _) | (_, Integer) => Integer,
            (X87 | X87Up, _) | (_, X87 | X87Up) => Memory,
            _ => Self::Sse,
        }
    }

    fn register_class(self) -> SysvClass {
        match self {
            Self::Integer => SysvClass::Integer,
            Self::Sse => SysvClass::Sse,
            Self::SseUp => SysvClass::SseUp,
            _ => SysvClass::NoClass,
        }
    }
}

/// The classes of a record or of a complex type. A bare `_Complex long
/// double` is COMPLEX_X87; a record that holds one is memory, as is any
/// record where an x87 eightbyte meets another class. A record of exactly one
/// `long double` is X87 and X87UP, which GCC 14 returns in `%st(0)`.
pub fn sysv_record_classes(
    types: &TypeInterner,
    target: &TargetDataLayout,
    ty: TypeId,
) -> Result<SysvClasses, LayoutError> {
    let layout = target.layout_of(types, ty)?;
    if matches!(
        types.get(ty).map(|ty| &ty.kind),
        Some(TypeKind::Complex(ComplexBase::CF128))
    ) && target.float_format(FloatKind::F128) == FloatKind::X87
    {
        return Ok(SysvClasses::ComplexX87);
    }
    let mut classifier = SysvClassifier {
        types,
        target,
        classes: [Eightbyte::NoClass; 2],
    };
    if layout.size_bytes == 0 {
        return Ok(SysvClasses::Empty);
    }
    if layout.size_bytes > 16 || !classifier.classify(ty, 0)? {
        return Ok(SysvClasses::Memory);
    }
    // psABI 3.2.3: an SSEUP that does not follow an SSE becomes SSE.
    let [first, mut second] = classifier.classes;
    if second == Eightbyte::SseUp && first != Eightbyte::Sse {
        second = Eightbyte::Sse;
    }
    Ok(match (first, second) {
        (Eightbyte::X87, Eightbyte::X87Up) => SysvClasses::X87,
        // X87UP follows X87 only; anything else of the class is memory.
        _ if [first, second].iter().any(|class| {
            matches!(class, Eightbyte::X87 | Eightbyte::X87Up | Eightbyte::Memory)
        }) =>
        {
            SysvClasses::Memory
        }
        _ if layout.size_bytes <= 8 => SysvClasses::One(first.register_class()),
        _ => SysvClasses::Two(first.register_class(), second.register_class()),
    })
}

struct SysvClassifier<'a> {
    types: &'a TypeInterner,
    target: &'a TargetDataLayout,
    classes: [Eightbyte; 2],
}

impl SysvClassifier<'_> {
    fn merge(&mut self, offset: u64, bytes: u64, class: Eightbyte) -> bool {
        let Some(end) = offset.checked_add(bytes).filter(|end| *end <= 16) else {
            return false;
        };
        if bytes == 0 {
            return true;
        }
        for index in offset / 8..=(end - 1) / 8 {
            let slot = &mut self.classes[index as usize];
            *slot = slot.merge(class);
        }
        true
    }

    fn classify(&mut self, ty: TypeId, offset: u64) -> Result<bool, LayoutError> {
        let layout = self.target.layout_of(self.types, ty)?;
        if layout.size_bytes == 0 {
            return Ok(true);
        }
        let kind = &self.types.get(ty).ok_or(LayoutError::UnknownType(ty))?.kind;
        // GCC 14 checks the alignment of a scalar, not of the array, struct or
        // union around it (`classify_argument`).
        let scalar = !matches!(
            kind,
            TypeKind::Array { .. } | TypeKind::Struct(_) | TypeKind::Union(_)
        );
        if scalar {
            let alignment = self.target.abi_alignment_of(self.types, ty)?;
            if !offset.is_multiple_of(u64::from(alignment)) {
                return Ok(false);
            }
        }
        match kind {
            TypeKind::Int(_)
            | TypeKind::Enum(_)
            | TypeKind::GnuInt128(_)
            | TypeKind::Pointer(_)
            | TypeKind::Complex(ComplexBase::Integer(_)) => {
                Ok(self.merge(offset, layout.size_bytes, Eightbyte::Integer))
            }
            // An x87 value fills two eightbytes: X87, then X87UP.
            TypeKind::Float(kind) if self.target.float_format(*kind) == FloatKind::X87 => Ok(self
                .merge(offset, 8, Eightbyte::X87)
                && self.merge(offset + 8, 8, Eightbyte::X87Up)),
            TypeKind::Float(kind)
                if matches!(
                    self.target.float_format(*kind),
                    FloatKind::F16 | FloatKind::BF16 | FloatKind::F32 | FloatKind::F64
                ) =>
            {
                Ok(self.merge(offset, layout.size_bytes, Eightbyte::Sse))
            }
            TypeKind::TargetBuiltin(b) if b.half_format().is_some() => {
                Ok(self.merge(offset, layout.size_bytes, Eightbyte::Sse))
            }
            TypeKind::Complex(ComplexBase::CF16 | ComplexBase::CF32 | ComplexBase::CF64) => {
                Ok(self.merge(offset, layout.size_bytes, Eightbyte::Sse))
            }
            // GCC 14: a vector of 1, 2 or 4 bytes is INTEGER, one of 8 bytes
            // is SSE and one of 16 bytes is SSE and SSEUP. A vector of one
            // `float` or `double` lane is memory, and so is a wider one.
            TypeKind::Vector { element, lanes, .. } => {
                let floating = matches!(
                    self.types.get(*element).map(|ty| &ty.kind),
                    Some(TypeKind::Float(_))
                );
                Ok(match layout.size_bytes {
                    1 | 2 | 4 if !floating => {
                        self.merge(offset, layout.size_bytes, Eightbyte::Integer)
                    }
                    8 if !(floating && *lanes == 1) => self.merge(offset, 8, Eightbyte::Sse),
                    16 => {
                        self.merge(offset, 8, Eightbyte::Sse)
                            && self.merge(offset + 8, 8, Eightbyte::SseUp)
                    }
                    _ => false,
                })
            }
            TypeKind::Array {
                element,
                bound: ArrayBound::Fixed(count),
            } => {
                let element_size = self.target.layout_of(self.types, *element)?.size_bytes;
                if element_size == 0 {
                    return Ok(true);
                }
                for index in 0..*count {
                    let start = offset
                        .checked_add(
                            index
                                .checked_mul(element_size)
                                .ok_or(LayoutError::ArithmeticOverflow)?,
                        )
                        .ok_or(LayoutError::ArithmeticOverflow)?;
                    if !self.classify(*element, start)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            TypeKind::Struct(tag) | TypeKind::Union(tag) => {
                let tag_info = self.types.tag(*tag).ok_or(LayoutError::UnknownTag(*tag))?;
                let TagState::Complete(
                    TagDefinition::Struct(fields) | TagDefinition::Union(fields),
                ) = &tag_info.state
                else {
                    return Err(LayoutError::IncompleteTag(*tag));
                };
                let record = self.target.record_layout(self.types, *tag)?;
                let union = matches!(kind, TypeKind::Union(_));
                for (field, placed) in fields.iter().zip(&record.fields) {
                    if let Some(bits) = placed.bit_field {
                        if bits.width_bits == 0 {
                            // GCC 14 ignores an unnamed zero-width bit-field in
                            // a struct. In a union it makes the first eightbyte
                            // of the union INTEGER, which Clang 19 does not.
                            if union && !self.merge(offset, 1, Eightbyte::Integer) {
                                return Ok(false);
                            }
                            continue;
                        }
                        let bit = u64::from(bits.bit_offset);
                        let first = offset + bits.storage_byte_offset + bit / 8;
                        let bytes = (bit % 8 + u64::from(bits.width_bits)).div_ceil(8);
                        if !self.merge(first, bytes, Eightbyte::Integer) {
                            return Ok(false);
                        }
                    } else if placed.layout.size_bytes > 0
                        && !self.classify(field.ty, offset + placed.byte_offset)?
                    {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatingBuiltin {
    IsNan,
    IsInf,
    IsInfSign,
    IsFinite,
    IsNormal,
    SignBit,
    Abs,
    CopySign,
    IsGreater,
    IsGreaterEqual,
    IsLess,
    IsLessEqual,
    IsLessGreater,
    IsUnordered,
    /// `__builtin_fpclassify`: the class value for NaN, infinity, normal,
    /// subnormal and zero, in that order. They were integer constant
    /// expressions in the source, converted to `int`.
    FpClassify([i32; 5]),
}

impl FloatingBuiltin {
    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            Self::IsGreater
                | Self::IsGreaterEqual
                | Self::IsLess
                | Self::IsLessEqual
                | Self::IsLessGreater
                | Self::IsUnordered
        )
    }
}

#[derive(Debug, Clone)]
pub struct FloatingExpr<'arena> {
    pub op: FloatingBuiltin,
    pub operands: Vec<&'arena CHirExpr<'arena>>,
    pub facts: ExprFacts,
    pub span: SourceSpan,
}

/// Whether an expression of a half type has the binary32 value of an
/// evaluation rather than a half value (EvoIR 3.13.6): an arithmetic
/// operator, negation or a half constant, or a conditional or comma
/// expression that can select one. A conditional of a half type evaluates
/// in binary32, as in GCC 14, so an arm that is not a half value, an integer
/// arm, converts to binary32 directly. `is_half` tells whether an arm has a
/// half type. Lowering reaches the same placement from the value types; the
/// interpreter applies this predicate.
#[must_use]
pub fn half_carrier<'a>(
    expression: &'a CHirExpr<'a>,
    is_half: &mut dyn FnMut(&'a CHirExpr<'a>) -> bool,
) -> bool {
    use crate::{BinaryOp, FloatSuffix, UnaryOp};
    match expression {
        CHirExpr::Binary(BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div, ..)
        | CHirExpr::Unary(UnaryOp::Neg, ..) => true,
        CHirExpr::FloatLit(literal, _) => {
            matches!(literal.suffix, FloatSuffix::F16 | FloatSuffix::BF16)
        }
        CHirExpr::Unary(UnaryOp::Plus, operand, _) | CHirExpr::EvaluateOnce(operand, _) => {
            half_carrier(operand, is_half)
        }
        CHirExpr::Ternary(_, left, right, _) | CHirExpr::Elvis(left, right, _) => [left, right]
            .into_iter()
            .any(|arm| !is_half(arm) || half_carrier(arm, is_half)),
        CHirExpr::Comma(_, right, _) | CHirExpr::Binary(BinaryOp::Comma, _, right, _) => {
            half_carrier(right, is_half)
        }
        _ => false,
    }
}

/// Representation masks are shared by constant, interpreted and IR lowering.
pub fn masks(kind: FloatKind) -> Option<(u128, u128)> {
    match kind {
        FloatKind::F32 => Some((0x80000000, 0x7f800000)),
        FloatKind::F64 => Some((0x8000000000000000, 0x7ff0000000000000)),
        FloatKind::F128 => Some((1 << 127, 0x7fff << 112)),
        // The explicit integer bit belongs to the infinity pattern, so
        // `magnitude > exponent` is a NaN of canonical encoding.
        FloatKind::X87 => Some((1 << 79, (0x7fff << 64) | (1 << 63))),
        _ => None,
    }
}

/// The bits of the positive quiet NaN of `kind` that carries the low bits of
/// `payload`. A half literal has the value of a binary32 (C23 H.3).
pub fn quiet_nan_bits(kind: FloatKind, payload: u128) -> u128 {
    match kind {
        FloatKind::F32 => 0x7fc0_0000 | (payload & 0x3f_ffff),
        FloatKind::F128 => (0x7fff8u128 << 108) | (payload & ((1 << 111) - 1)),
        // The integer bit and the quiet bit are set.
        FloatKind::X87 => (0x7fffu128 << 64) | (3u128 << 62) | (payload & ((1 << 62) - 1)),
        _ => 0x7ff8_0000_0000_0000 | (payload & 0x7_ffff_ffff_ffff),
    }
}

pub fn evaluate(op: FloatingBuiltin, arguments: &[FloatBits]) -> Option<u128> {
    use FloatingBuiltin::*;
    let a = *arguments.first()?;
    let (sign, exponent) = masks(a.kind())?;
    if op.is_comparison() {
        use std::cmp::Ordering::{Equal, Greater, Less};
        let b = *arguments.get(1)?;
        if a.kind() != b.kind() {
            return None;
        }
        let order = a.compare(b);
        return Some(u128::from(match op {
            IsGreater => order == Some(Greater),
            IsGreaterEqual => matches!(order, Some(Greater | Equal)),
            IsLess => order == Some(Less),
            IsLessEqual => matches!(order, Some(Less | Equal)),
            IsLessGreater => matches!(order, Some(Less | Greater)),
            IsUnordered => order.is_none(),
            _ => unreachable!(),
        }));
    }
    let bits = a.bits();
    let magnitude = bits & !sign;
    Some(match op {
        IsNan => u128::from(magnitude > exponent),
        IsInf => u128::from(magnitude == exponent),
        IsInfSign => {
            if magnitude == exponent {
                if bits & sign == 0 {
                    1
                } else {
                    u128::from(u32::MAX)
                }
            } else {
                0
            }
        }
        IsFinite => u128::from(magnitude < exponent),
        IsNormal => u128::from(magnitude & exponent != 0 && magnitude < exponent),
        FpClassify(classes) => {
            let class = if magnitude > exponent {
                classes[0]
            } else if magnitude == exponent {
                classes[1]
            } else if magnitude & exponent != 0 {
                classes[2]
            } else if magnitude != 0 {
                classes[3]
            } else {
                classes[4]
            };
            u128::from(class as u32)
        }
        SignBit => u128::from(bits & sign != 0),
        Abs => magnitude,
        CopySign => {
            let b = *arguments.get(1)?;
            if a.kind() != b.kind() {
                return None;
            }
            magnitude | (b.bits() & sign)
        }
        IsGreater | IsGreaterEqual | IsLess | IsLessEqual | IsLessGreater | IsUnordered => {
            unreachable!()
        }
    })
}
