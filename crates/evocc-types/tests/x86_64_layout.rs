use evocc_types::{
    CanonicalType, ComplexBase, FloatKind, FunctionParameters, IntRank, Isa, ObjectFormat,
    OperatingSystem, TargetDataLayout, TargetPlatform, TypeInterner, TypeKind, TypeLayout,
    VaListKind,
};

#[test]
fn sysv_layout_has_signed_characters_and_array_variadics() {
    let platform = TargetPlatform::parse("x86_64-unknown-linux-gnu").unwrap();
    let target = platform.layout();
    assert_eq!(platform.isa(), Isa::X86_64);
    assert_eq!(platform.object_format(), ObjectFormat::Elf);
    assert_eq!(platform.operating_system(), OperatingSystem::Linux);
    assert_eq!(target, TargetDataLayout::x86_64_unknown_linux_gnu());
    assert!(target.plain_char_is_signed());
    assert_eq!(target.wide_character_rank(), IntRank::Int);
    assert_eq!(
        target.with_short_wchar(true).wide_character_rank(),
        IntRank::UShort
    );
    assert_eq!(target.va_list_kind(), VaListKind::SysvArray);
    assert_eq!(target.va_list_layout(), TypeLayout::new(24, 8));
    assert!(!target.va_list_is_pointer());
    assert!(!target.anonymous_arguments_on_stack());
    assert_eq!(target.isa().memory_barrier(false), "mfence");
    assert_eq!(target.isa().memory_barrier(true), "lfence");
    for arm in [
        TargetPlatform::Aarch64AppleDarwin,
        TargetPlatform::Aarch64UnknownLinuxGnu,
    ] {
        assert_ne!(platform.evoir_layout_key(), arm.evoir_layout_key());
    }
}

#[test]
fn long_double_format_and_storage_are_not_binary128() {
    let target = TargetDataLayout::x86_64_unknown_linux_gnu();
    assert_eq!(target.float_format(FloatKind::F128), FloatKind::X87);
    assert_eq!(target.complex_format(ComplexBase::CF128), ComplexBase::CX87);
    let mut types = TypeInterner::new();
    for (kind, layout) in [
        (TypeKind::Float(FloatKind::F128), TypeLayout::new(16, 16)),
        (TypeKind::Float(FloatKind::X87), TypeLayout::new(16, 16)),
        (
            TypeKind::Complex(ComplexBase::CF128),
            TypeLayout::new(32, 16),
        ),
        (TypeKind::BuiltinVaList, TypeLayout::new(24, 8)),
    ] {
        let ty = types.intern(CanonicalType {
            kind,
            qualifiers: Default::default(),
        });
        assert_eq!(target.layout_of(&types, ty), Ok(layout));
    }
}

#[test]
fn extended_constants_enter_target_arithmetic_only_in_the_x86_64_model() {
    use evocc_types::floating::{FiniteOp, FloatBits, FpModel, FpRounding};
    let one = FloatBits::parse(FloatKind::X87, "1.0").unwrap();
    assert_eq!(one.bits(), 0x3fff8000000000000000);
    assert_eq!(one.kind(), FloatKind::X87);
    assert!(FloatBits::from_bits(FloatKind::X87, 1 << 80).is_none());
    // The other models have no x87 format.
    for model in [FpModel::Aarch64, FpModel::Riscv64] {
        assert!(one.target_binary_in(model, one, FiniteOp::Add).is_none());
        assert!(one.target_convert_in(model, FloatKind::F128).is_none());
    }
    // A call that names no model takes the one that has the format.
    assert_eq!(
        one.target_binary(one, FiniteOp::Add).unwrap().bits(),
        0x4000_8000_0000_0000_0000
    );
    // A comparison has no model; the arithmetic is `tests/x87_model.rs`.
    assert!(one.target_compare(one, false).is_some());
    let quad = FloatBits::parse(FloatKind::F128, "1.0").unwrap();
    assert_ne!(one.bits(), quad.bits());
    for value in [one, quad] {
        assert!(value
            .target_convert_round_in(FpModel::Aarch64, FloatKind::X87, FpRounding::NearestEven)
            .is_none());
    }
}

#[test]
fn function_alignment_preserves_an_explicit_alignment() {
    let target = TargetDataLayout::x86_64_unknown_linux_gnu();
    let mut types = TypeInterner::new();
    let result = types.intern(CanonicalType {
        kind: TypeKind::Int(IntRank::Int),
        qualifiers: Default::default(),
    });
    for (aligned, expected) in [(None, 1), (Some(16), 16)] {
        let ty = types.intern(CanonicalType {
            kind: TypeKind::Function {
                return_type: result,
                parameters: FunctionParameters::Prototype {
                    types: vec![],
                    variadic: false,
                },
            },
            qualifiers: evocc_types::Qualifiers {
                aligned,
                ..Default::default()
            },
        });
        assert_eq!(target.alignof_type(&types, ty), Ok(expected));
        assert_eq!(target.sizeof_type(&types, ty), Ok(1));
    }
}
