//! The mark of a record: its size and alignment, and how its target classifies
//! it for the registers.

use super::*;
use evocc_types::{Isa, Lp64dPiece, Lp64dPieces, TargetPlatform};

/// The shape of the record `ty`. On AArch64 it carries the homogeneous
/// aggregate class. On x86-64 it carries the SysV class of each eightbyte. On
/// RISC-V64 a named argument or result carries the scalars that LP64D passes
/// in floating-point registers; an anonymous argument travels in integer
/// registers whatever its members are. A shape carries one of these keys.
pub(super) fn mark_shape(
    types: &TypeInterner,
    target: &TargetDataLayout,
    ty: TypeId,
    span: SourceSpan,
    named: bool,
) -> Result<RecordShape, LowerError> {
    let layout = target
        .layout_of(types, ty)
        .map_err(|source| LowerError::Layout { ty, span, source })?;
    let mut shape = RecordShape::new(layout.size_bytes, layout.align_bytes);
    match target.isa() {
        Isa::Aarch64 => {
            shape.vector = homogeneous_vector_aggregate(types, target, ty);
            shape.floating = evocc_chir::homogeneous_floating_aggregate(types, target, ty);
            // GCC 14 on AArch64 Linux places a record by the alignment of its
            // members, whatever `aligned` says of the record (AAPCS64 C.8 as
            // `aarch64_function_arg_alignment` reads it).
            if target.platform() == TargetPlatform::Aarch64UnknownLinuxGnu
                && layout.align_bytes == 16
                && shape.vector.is_none()
                && shape.floating.is_none()
            {
                if let Some(TypeKind::Struct(tag) | TypeKind::Union(tag)) =
                    types.get(ty).map(|ty| &ty.kind)
                {
                    let members = target
                        .record_layout(types, *tag)
                        .map_err(|source| LowerError::Layout { ty, span, source })?
                        .member_align_bytes();
                    shape.abi_align = (members < 16).then_some(8);
                }
            }
        }
        Isa::X86_64 => {
            shape.sysv = Some(
                evocc_chir::floating::sysv_record_classes(types, target, ty)
                    .map_err(|source| LowerError::Layout { ty, span, source })?,
            );
        }
        Isa::Riscv64 if named => {
            shape.lp64d = match classify(types, target, ty) {
                Class::Pieces(pieces) => Some(pieces),
                Class::Integer | Class::Unsupported => None,
            };
        }
        Isa::Riscv64 => {}
    }
    Ok(shape)
}

/// What LP64D does with a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Class {
    /// Integer registers, or the stack.
    Integer,
    /// A float with at most one other scalar: floating-point registers, when
    /// the banks have room.
    Pieces(Lp64dPieces),
    /// A shape whose placement GCC 14 and Clang 19 do not agree on, or that
    /// the backend has not measured.
    Unsupported,
}

/// Why a walk stopped.
enum Stop {
    /// GCC's `riscv_flatten_aggregate_field` returned -1.
    Integer,
    Unsupported,
}

/// Flatten `ty` as GCC 14 does (`riscv_flatten_aggregate_field` with the
/// zero-width bit-fields of the GCC 10 ABI ignored): only a `struct` or a
/// complex type is flattened, a union never, and a record with more than two
/// scalars, a pointer, a `__int128` or a `long double` goes to the integer
/// registers. A pointer is no integer scalar there, so { float; void * } is an
/// integer record.
pub(super) fn classify(types: &TypeInterner, target: &TargetDataLayout, ty: TypeId) -> Class {
    let flattened = types
        .get(ty)
        .is_some_and(|ty| matches!(ty.kind, TypeKind::Struct(_) | TypeKind::Complex(_)));
    if !flattened {
        return Class::Integer;
    }
    let mut walk = Walk {
        types,
        target,
        pieces: Vec::new(),
    };
    match walk.field(ty, 0) {
        Err(Stop::Unsupported) => Class::Unsupported,
        Err(Stop::Integer) => Class::Integer,
        Ok(()) if walk.pieces.iter().any(|piece| piece.float) => {
            // Pieces that overlap, or that start outside the record, are no
            // mark; a shape that GCC 14 passes so is not measured.
            let size = target.layout_of(types, ty).map(|layout| layout.size_bytes);
            match (Lp64dPieces::new(&walk.pieces), size) {
                (Some(pieces), Ok(size)) if pieces.valid(size) => Class::Pieces(pieces),
                (Some(_), _) => Class::Unsupported,
                (None, _) => Class::Integer,
            }
        }
        Ok(()) => Class::Integer,
    }
}

struct Walk<'a> {
    types: &'a TypeInterner,
    target: &'a TargetDataLayout,
    pieces: Vec<Lp64dPiece>,
}

impl Walk<'_> {
    fn push(&mut self, offset: u64, float: bool, bytes: u64) -> Result<(), Stop> {
        let offset = u32::try_from(offset).map_err(|_| Stop::Unsupported)?;
        if self.pieces.len() == 2 {
            return Err(Stop::Integer);
        }
        self.pieces.push(Lp64dPiece {
            offset,
            float,
            bits: u8::try_from(bytes * 8).map_err(|_| Stop::Unsupported)?,
        });
        Ok(())
    }

    fn size(&self, ty: TypeId) -> Result<u64, Stop> {
        self.target
            .layout_of(self.types, ty)
            .map(|layout| layout.size_bytes)
            .map_err(|_| Stop::Unsupported)
    }

    /// An integer or float scalar of at most one register.
    fn scalar(&mut self, ty: TypeId, offset: u64, float: bool) -> Result<(), Stop> {
        match self.size(ty)? {
            bytes @ (1 | 2 | 4 | 8) if !float || bytes >= 2 => self.push(offset, float, bytes),
            16 => Err(Stop::Integer),
            _ => Err(Stop::Unsupported),
        }
    }

    fn field(&mut self, ty: TypeId, offset: u64) -> Result<(), Stop> {
        let kind = &self.types.get(ty).ok_or(Stop::Unsupported)?.kind;
        match kind {
            TypeKind::Int(_) | TypeKind::Enum(_) => self.scalar(ty, offset, false),
            TypeKind::Float(kind) if *kind != evocc_types::FloatKind::BF16 => {
                self.scalar(ty, offset, true)
            }
            // A binary16 scalar is a floating-point scalar of two bytes, which
            // travels NaN-boxed in a floating-point register.
            TypeKind::TargetBuiltin(builtin)
                if builtin.half_format() == Some(evocc_types::FloatKind::F16) =>
            {
                self.scalar(ty, offset, true)
            }
            TypeKind::Complex(base) => {
                // Only a complex type that opens the record is two pieces.
                if !self.pieces.is_empty() {
                    return Err(Stop::Integer);
                }
                let part = self.size(ty)? / 2;
                let float = !matches!(base, evocc_types::ComplexBase::Integer(_));
                self.scalar_part(part, offset, float)
            }
            TypeKind::Array { element, bound } => match bound {
                ArrayBound::Fixed(0) => Err(Stop::Unsupported),
                ArrayBound::Fixed(count) => self.array(*element, *count, offset),
                _ => Err(Stop::Integer),
            },
            TypeKind::Struct(tag) => self.record(*tag, offset),
            TypeKind::TargetBuiltin(_) => Err(Stop::Unsupported),
            _ => Err(Stop::Integer),
        }
    }

    /// The two parts of a complex scalar.
    fn scalar_part(&mut self, part: u64, offset: u64, float: bool) -> Result<(), Stop> {
        match part {
            bytes @ (1 | 2 | 4 | 8) if !float || bytes >= 4 => {
                self.push(offset, float, bytes)?;
                self.push(offset + bytes, float, bytes)
            }
            16 => Err(Stop::Integer),
            _ => Err(Stop::Unsupported),
        }
    }

    /// The pieces of one element, repeated. An element without a piece makes
    /// the array no aggregate of scalars.
    fn array(&mut self, element: TypeId, count: u64, offset: u64) -> Result<(), Stop> {
        let mut inner = Walk {
            types: self.types,
            target: self.target,
            pieces: Vec::new(),
        };
        inner.field(element, 0)?;
        if inner.pieces.is_empty() {
            return Err(Stop::Integer);
        }
        let stride = self.size(element)?;
        for index in 0..count {
            for piece in &inner.pieces {
                let at = offset + index * stride + u64::from(piece.offset);
                self.push(at, piece.float, piece.bytes())?;
            }
        }
        Ok(())
    }

    fn record(&mut self, tag: evocc_types::TagId, offset: u64) -> Result<(), Stop> {
        let types = self.types;
        let Some(TagState::Complete(TagDefinition::Struct(fields))) =
            types.tag(tag).map(|tag| &tag.state)
        else {
            return Err(Stop::Integer);
        };
        let layout = self
            .target
            .record_layout(types, tag)
            .map_err(|_| Stop::Unsupported)?;
        for member in &layout.fields {
            let at = offset + member.byte_offset;
            let Some(bits) = member.bit_field else {
                self.field(fields[member.field_index].ty, at)?;
                continue;
            };
            // GCC 10 and later ignore a zero-width bit-field.
            if bits.width_bits == 0 {
                continue;
            }
            // The piece is the smallest register-sized unit that holds the
            // field, at the byte of its first bit. A field that starts inside
            // a byte follows another bit-field, so the record has no floating
            // piece and only the byte counts.
            let bytes = u64::from(bits.width_bits).div_ceil(8).next_power_of_two();
            self.push(at, false, bytes)?;
        }
        Ok(())
    }
}
