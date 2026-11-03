use evocc_types::{
    FloatAggregate, FloatKind, RecordShape, SysvClass, SysvClasses, VectorAggregate,
};

#[test]
fn class_count_and_size_agree() {
    for size in 0..=33 {
        for classes in [
            SysvClasses::Empty,
            SysvClasses::Memory,
            SysvClasses::One(SysvClass::NoClass),
            SysvClasses::One(SysvClass::Integer),
            SysvClasses::One(SysvClass::Sse),
            SysvClasses::Two(SysvClass::NoClass, SysvClass::NoClass),
            SysvClasses::Two(SysvClass::Integer, SysvClass::NoClass),
            SysvClasses::Two(SysvClass::NoClass, SysvClass::Sse),
            SysvClasses::Two(SysvClass::Sse, SysvClass::Integer),
            SysvClasses::X87,
            SysvClasses::ComplexX87,
        ] {
            let expected = match classes {
                SysvClasses::Empty => size == 0,
                SysvClasses::Memory => size != 0,
                SysvClasses::One(SysvClass::NoClass)
                | SysvClasses::Two(SysvClass::NoClass, SysvClass::NoClass) => false,
                SysvClasses::One(_) => size > 0 && size <= 8,
                SysvClasses::Two(_, _) => size > 8 && size <= 16,
                SysvClasses::X87 => size == 16,
                SysvClasses::ComplexX87 => size == 32,
            };
            assert_eq!(classes.valid(size), expected, "{classes}, size={size}");
            assert_eq!(classes.to_string().parse::<SysvClasses>().unwrap(), classes);
            for align in [0, 1, 2, 3, 8, 16, 32] {
                let mut shape = RecordShape::new(size, align);
                shape.sysv = Some(classes);
                assert_eq!(shape.valid(), expected && align.is_power_of_two());
            }
        }
    }
}

#[test]
fn record_cannot_combine_calling_conventions() {
    let mut shape = RecordShape::new(8, 8);
    shape.sysv = Some(SysvClasses::One(SysvClass::Sse));
    assert!(shape.valid());
    shape.floating = Some(FloatAggregate {
        kind: FloatKind::F64,
        count: 1,
        abi_align: 8,
    });
    assert!(!shape.valid());
    shape.floating = None;
    shape.vector = Some(VectorAggregate {
        lanes: 2,
        bits: 32,
        count: 1,
    });
    assert!(!shape.valid());
    shape.vector = None;
    shape.lp64d = evocc_types::Lp64dPieces::new(&[evocc_types::Lp64dPiece {
        offset: 0,
        float: true,
        bits: 64,
    }]);
    assert!(!shape.valid());
    shape.sysv = None;
    assert!(shape.valid());
}

#[test]
fn class_spelling_has_no_aliases_or_extra_pieces() {
    for text in [
        "",
        "INTEGER",
        "x87.x87",
        "cx87.sse",
        "x87up",
        "empty.none",
        "memory.integer",
        "integer.",
        ".sse",
        "integer.sse.integer",
        "integer sse",
        "sse.sseup.sseup",
    ] {
        assert!(text.parse::<SysvClasses>().is_err(), "{text}");
    }
}
