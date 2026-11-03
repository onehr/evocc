//! The alignment of a GNU vector (M6b). GCC 14 aligns a vector to its size on
//! x86-64 (`{ char c; v8si v; }` has 64 bytes), and to at most 16 bytes on
//! AArch64 and RISC-V64 (48 bytes). `_Alignof` is a front-end query and
//! `crates/evocc/tests/vector_forms.rs` measures it.

use evocc_types::{
    CanonicalType, FloatKind, GnuInt128Signedness, IntRank, Qualifiers, RecordField, SysvClass,
    SysvClasses, TagDefinition, TagKind, TargetDataLayout, TypeId, TypeInterner, TypeKind,
    VectorFamily,
};

fn plain(kind: TypeKind) -> CanonicalType {
    CanonicalType {
        kind,
        qualifiers: Qualifiers::default(),
    }
}

fn vector(types: &mut TypeInterner, element: TypeKind, lanes: u16) -> TypeId {
    let element = types.intern(plain(element));
    types.intern(plain(TypeKind::Vector {
        element,
        lanes,
        family: VectorFamily::Gnu,
    }))
}

#[test]
fn a_vector_is_aligned_to_its_size_on_x86_64_and_to_16_bytes_elsewhere() {
    let mut types = TypeInterner::new();
    let int = TypeKind::Int(IntRank::Int);
    let sizes = [(1, 4), (2, 8), (4, 16), (8, 32), (16, 64), (64, 256)];
    for (target, name, cap) in [
        (
            TargetDataLayout::x86_64_unknown_linux_gnu(),
            "x86-64",
            u64::MAX,
        ),
        (TargetDataLayout::riscv64_unknown_linux_gnu(), "riscv64", 16),
        (TargetDataLayout::aarch64_unknown_linux_gnu(), "aarch64", 16),
        (TargetDataLayout::aarch64_apple_darwin(), "darwin", 16),
    ] {
        for (lanes, bytes) in sizes {
            let ty = vector(&mut types, int.clone(), lanes);
            let layout = target.layout_of(&types, ty).unwrap();
            assert_eq!(layout.size_bytes, bytes, "{name} {bytes}");
            assert_eq!(
                u64::from(layout.align_bytes),
                bytes.min(cap),
                "{name} {bytes}"
            );
            assert_eq!(layout.align_bytes, target.vector_alignment(bytes));
        }
    }
}

#[test]
fn a_record_member_of_vector_type_is_offset_by_the_alignment_of_the_vector() {
    let mut types = TypeInterner::new();
    let char_ty = types.intern(plain(TypeKind::Int(IntRank::Char)));
    let v32 = vector(&mut types, TypeKind::Int(IntRank::Int), 8);
    let tag = types.declare_tag(TagKind::Struct, None);
    let record = types.intern(plain(TypeKind::Struct(tag)));
    let field = |name: &str, ty| RecordField {
        name: Some(name.to_owned()),
        ty,
        layout: Default::default(),
        bit_field: None,
    };
    types
        .complete_tag(
            tag,
            TagDefinition::Struct(vec![field("c", char_ty), field("v", v32)]),
        )
        .unwrap();
    for (target, size, align) in [
        (TargetDataLayout::x86_64_unknown_linux_gnu(), 64, 32),
        (TargetDataLayout::riscv64_unknown_linux_gnu(), 48, 16),
        (TargetDataLayout::aarch64_unknown_linux_gnu(), 48, 16),
    ] {
        let layout = target.layout_of(&types, record).unwrap();
        assert_eq!((layout.size_bytes, layout.align_bytes), (size, align));
    }
}

#[test]
fn the_vector_kinds_keep_their_lane_sizes() {
    let mut types = TypeInterner::new();
    let target = TargetDataLayout::x86_64_unknown_linux_gnu();
    for (element, lanes, bytes) in [
        (TypeKind::Float(FloatKind::F32), 4, 16),
        (TypeKind::Float(FloatKind::F64), 2, 16),
        (TypeKind::Int(IntRank::LongLong), 1, 8),
        (TypeKind::GnuInt128(GnuInt128Signedness::Signed), 1, 16),
    ] {
        let ty = vector(&mut types, element, lanes);
        assert_eq!(target.layout_of(&types, ty).unwrap().size_bytes, bytes);
    }
}

#[test]
fn sseup_follows_sse_and_nothing_else() {
    use SysvClass::{Integer, NoClass, Sse, SseUp};
    for (classes, size, valid) in [
        (SysvClasses::Two(Sse, SseUp), 16, true),
        (SysvClasses::Two(Sse, SseUp), 9, true),
        (SysvClasses::Two(Integer, SseUp), 16, false),
        (SysvClasses::Two(NoClass, SseUp), 16, false),
        (SysvClasses::Two(SseUp, Sse), 16, false),
        (SysvClasses::Two(SseUp, SseUp), 16, false),
        (SysvClasses::One(SseUp), 8, false),
    ] {
        assert_eq!(classes.valid(size), valid, "{classes}, size={size}");
    }
    assert_eq!(SysvClasses::Two(Sse, SseUp).to_string(), "sse.sseup");
    assert_eq!(
        "sse.sseup".parse::<SysvClasses>(),
        Ok(SysvClasses::Two(Sse, SseUp))
    );
}
