use super::*;

#[test]
fn transparent_union_attributes_roll_back_with_their_tag() {
    let mut types = TypeInterner::new();
    let tag = types.declare_tag(TagKind::Union, Some("U".to_owned()));
    let transaction = types.begin_transaction();
    assert!(types.set_transparent_union(tag));
    assert!(types.tag(tag).unwrap().transparent_union);
    types.rollback_transaction(&transaction).unwrap();
    assert!(!types.tag(tag).unwrap().transparent_union);
    let structure = types.declare_tag(TagKind::Struct, None);
    assert!(!types.set_transparent_union(structure));
}

// -----------------------------------------------------------------------
// CType exhaustiveness
// -----------------------------------------------------------------------

/// Every top-level C type specifier category must be representable.
/// This test is not about correctness — it is about whether the enum has
/// a variant for each kind of C type the parser must produce.
#[test]
fn type_universe_c11_is_exhaustive() {
    // Basic integer types
    let i = CType::Int(IntRank::Int);
    assert!(matches!(i, CType::Int(IntRank::Int)));

    let uc = CType::Int(IntRank::UChar);
    assert!(matches!(uc, CType::Int(IntRank::UChar)));

    // Floating
    assert!(matches!(CType::Float(FloatKind::F64), CType::Float(..)));

    // Pointer
    let ptr = CType::Pointer(Box::new(CType::Void), Qualifiers::default());
    assert!(matches!(ptr, CType::Pointer(..)));

    // Array (fixed, VLA, unbounded)
    let arr = CType::Array(Box::new(CType::Int(IntRank::Int)), ArrayBound::Fixed(10));
    assert!(matches!(arr, CType::Array(..)));

    // Struct
    let s = CType::Struct(StructDef {
        name: Some("S".into()),
        fields: vec![("x".into(), CType::Int(IntRank::Int))],
        is_packed: false,
    });
    assert!(matches!(s, CType::Struct(..)));

    // Function
    let f = CType::Function(FunctionProto {
        params: vec![CType::Int(IntRank::Int)],
        is_variadic: false,
        ret: Box::new(CType::Void),
    });
    assert!(matches!(f, CType::Function(..)));

    // GNU typeof
    let t = CType::TypeOf(Box::new(CType::Int(IntRank::Long)));
    assert!(matches!(t, CType::TypeOf(..)));
}

#[test]
fn int_rank_signedness_is_correct() {
    assert!(!IntRank::Bool.is_signed());
    assert!(!IntRank::UInt.is_signed());
    assert!(IntRank::Int.is_signed());
    assert!(IntRank::Long.is_signed());
}

fn canonical(kind: TypeKind) -> CanonicalType {
    CanonicalType {
        kind,
        qualifiers: Qualifiers::default(),
    }
}

#[test]
fn canonical_interner_rejects_unknown_or_mismatched_references() {
    let mut types = TypeInterner::new();
    let unknown_type = TypeId(91);
    assert_eq!(
        types.try_intern(canonical(TypeKind::Pointer(unknown_type))),
        Err(TypeInternError::UnknownType(unknown_type))
    );
    assert!(types.is_empty(), "a rejected key must not consume an ID");

    let structure = types.declare_tag(TagKind::Struct, Some("S".into()));
    assert_eq!(
        types.try_intern(canonical(TypeKind::Union(structure))),
        Err(TypeInternError::TagKindMismatch {
            tag: structure,
            expected: TagKind::Union,
            actual: TagKind::Struct,
        })
    );
    assert!(
        types.is_empty(),
        "a rejected tag key must not consume an ID"
    );
}

#[test]
fn tag_completion_errors_are_typed_and_transactional() {
    let mut types = TypeInterner::new();
    let structure = types.declare_tag(TagKind::Struct, Some("S".into()));

    assert_eq!(
        types.complete_tag(structure, TagDefinition::Union(Vec::new())),
        Err(TagCompletionError::KindMismatch {
            tag: structure,
            declared: TagKind::Struct,
            definition: TagKind::Union,
        })
    );
    assert!(matches!(
        &types.tag(structure).expect("declared tag").state,
        TagState::Incomplete
    ));

    let unknown_type = TypeId(37);
    assert_eq!(
        types.complete_tag(
            structure,
            TagDefinition::Struct(vec![RecordField {
                layout: Default::default(),
                name: Some("field".into()),
                ty: unknown_type,
                bit_field: None,
            }]),
        ),
        Err(TagCompletionError::UnknownType(unknown_type))
    );
    assert!(matches!(
        &types.tag(structure).expect("declared tag").state,
        TagState::Incomplete
    ));

    types
        .complete_tag(structure, TagDefinition::Struct(Vec::new()))
        .expect("matching first completion");
    assert_eq!(
        types.complete_tag(structure, TagDefinition::Struct(Vec::new())),
        Err(TagCompletionError::AlreadyComplete(structure))
    );

    let unknown_tag = TagId(73);
    assert_eq!(
        types.complete_tag(unknown_tag, TagDefinition::Enum(Vec::new())),
        Err(TagCompletionError::UnknownTag(unknown_tag))
    );
}

// -----------------------------------------------------------------------
// EvoIRType
// -----------------------------------------------------------------------

#[test]
fn evoir_type_universe_is_defined() {
    assert!(matches!(EvoIRType::Bits(32), EvoIRType::Bits(32)));
    assert_eq!(EvoIRType::Bits(64), EvoIRType::Bits(64));
    assert_ne!(EvoIRType::Bits(32), EvoIRType::Bits(64));

    assert!(matches!(
        EvoIRType::Ptr(AddressSpace::Global),
        EvoIRType::Ptr(..)
    ));
    assert_ne!(
        EvoIRType::Ptr(AddressSpace::Global),
        EvoIRType::Ptr(AddressSpace::Stack)
    );

    assert_eq!(EvoIRType::F32, EvoIRType::F32);
    assert!(matches!(EvoIRType::Mem(Region::All), EvoIRType::Mem(..)));
    assert!(matches!(EvoIRType::World, EvoIRType::World));
    assert_eq!(EvoIRType::Void, EvoIRType::Void);
}

// -----------------------------------------------------------------------
// TargetLayout determinism
// -----------------------------------------------------------------------

/// A trivial test layout that returns fixed sizes. Real layouts must
/// satisfy the same contract: determinism (same input → same output).
struct TestLayout;

impl TargetLayout for TestLayout {
    fn size_of(&self, ty: &CType) -> u64 {
        match ty {
            CType::Void => 0,
            CType::Int(r) => match r {
                IntRank::Bool
                | IntRank::Char
                | IntRank::SignedPlainChar
                | IntRank::SChar
                | IntRank::UChar => 1,
                IntRank::Short | IntRank::UShort => 2,
                IntRank::Int | IntRank::UInt => 4,
                _ => 8,
            },
            CType::Float(_) => 4,
            CType::Pointer(..) => 8,
            _ => 8,
        }
    }

    fn align_of(&self, ty: &CType) -> u32 {
        self.size_of(ty) as u32
    }

    fn field_offset(&self, _aggregate: &CType, field_index: usize) -> u64 {
        field_index as u64 * 8
    }

    fn bitfield_layout(&self, _base: &CType, _width_bits: u8) -> (u8, u64) {
        (0, 0)
    }
}

#[test]
fn target_layout_is_deterministic() {
    let layout = TestLayout;
    let t = CType::Int(IntRank::Int);

    let s1 = layout.size_of(&t);
    let s2 = layout.size_of(&t);
    assert_eq!(s1, s2, "size_of must be deterministic");

    let a1 = layout.align_of(&t);
    let a2 = layout.align_of(&t);
    assert_eq!(a1, a2, "align_of must be deterministic");
}

#[test]
fn aarch64_linux_target_reports_little_endian_byte_order() {
    let target = TargetDataLayout::aarch64_unknown_linux_gnu();
    assert_eq!(target.byte_order(), ByteOrder::Little);
    assert_eq!(target.pointer_layout(), TypeLayout::new(8, 8));
    assert_ne!(ByteOrder::Little, ByteOrder::Big);
}

#[test]
fn gnu_sizeof_does_not_make_void_or_functions_object_types() {
    let mut types = TypeInterner::new();
    let void = types.intern(canonical(TypeKind::Void));
    let function = types.intern(canonical(TypeKind::Function {
        return_type: void,
        parameters: FunctionParameters::Prototype {
            types: Vec::new(),
            variadic: false,
        },
    }));
    let target = TargetDataLayout::aarch64_unknown_linux_gnu();

    assert_eq!(target.sizeof_type(&types, void), Ok(1));
    assert_eq!(target.sizeof_type(&types, function), Ok(1));
    assert_eq!(target.alignof_type(&types, void), Ok(1));
    assert_eq!(target.alignof_type(&types, function), Ok(4));
    assert_eq!(
        target.layout_of(&types, void),
        Err(LayoutError::NonObjectType(void))
    );
    assert_eq!(
        target.layout_of(&types, function),
        Err(LayoutError::NonObjectType(function))
    );
}
