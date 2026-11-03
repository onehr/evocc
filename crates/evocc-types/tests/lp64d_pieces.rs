use evocc_types::{
    FloatAggregate, FloatKind, Lp64dPiece, Lp64dPieces, RecordShape, VectorAggregate,
};

fn float(offset: u32, bits: u8) -> Lp64dPiece {
    Lp64dPiece {
        offset,
        float: true,
        bits,
    }
}

fn integer(offset: u32, bits: u8) -> Lp64dPiece {
    Lp64dPiece {
        offset,
        float: false,
        bits,
    }
}

fn shape(size: u64, align: u32, pieces: &[Lp64dPiece]) -> RecordShape {
    RecordShape {
        lp64d: Lp64dPieces::new(pieces),
        ..RecordShape::new(size, align)
    }
}

#[test]
fn a_record_has_one_or_two_pieces() {
    assert!(Lp64dPieces::new(&[]).is_none());
    assert!(Lp64dPieces::new(&[float(0, 32)]).is_some());
    assert!(Lp64dPieces::new(&[float(0, 32), float(4, 32)]).is_some());
    assert!(Lp64dPieces::new(&[float(0, 32), float(4, 32), float(8, 32)]).is_none());
}

#[test]
fn pieces_spell_their_kind_width_and_offset() {
    let pieces = Lp64dPieces::new(&[float(0, 64), integer(8, 64)]).unwrap();
    assert_eq!(pieces.to_string(), "f64@0+i64@8");
    let pieces = Lp64dPieces::new(&[integer(0, 8), float(4, 32)]).unwrap();
    assert_eq!(pieces.to_string(), "i8@0+f32@4");
    assert_eq!(
        Lp64dPieces::new(&[float(4, 32)]).unwrap().to_string(),
        "f32@4"
    );
}

#[test]
fn the_shapes_of_measured_records_are_valid() {
    // { double; long }, { float; float }, { float; } and { char; double }
    // packed.
    assert!(shape(16, 8, &[float(0, 64), integer(8, 64)]).valid());
    assert!(shape(8, 4, &[float(0, 32), float(4, 32)]).valid());
    assert!(shape(4, 4, &[float(0, 32)]).valid());
    assert!(shape(9, 1, &[integer(0, 8), float(1, 64)]).valid());
    // A record that an `aligned` attribute made larger than its pieces.
    assert!(shape(32, 32, &[float(0, 32), integer(4, 32)]).valid());
}

#[test]
fn pieces_must_hold_a_float_and_lie_in_order_inside_the_record() {
    assert!(!shape(16, 8, &[integer(0, 64), integer(8, 64)]).valid());
    assert!(!shape(16, 8, &[float(8, 64), float(0, 64)]).valid());
    assert!(!shape(16, 8, &[float(0, 64), float(4, 32)]).valid());
    assert!(shape(12, 4, &[float(0, 64), integer(8, 32)]).valid());
    assert!(!shape(4, 4, &[float(1, 32)]).valid());
    assert!(!shape(11, 1, &[float(0, 64), float(8, 32)]).valid());
}

#[test]
fn an_integer_piece_may_run_past_the_end_of_a_packed_record() {
    // { double d; int m : 22; } packed: GCC 14 takes an `i32` at byte 8 of 11.
    assert!(shape(11, 1, &[float(0, 64), integer(8, 32)]).valid());
    assert!(!shape(8, 1, &[float(0, 64), integer(8, 32)]).valid());
    assert_eq!(Lp64dPieces::inside(integer(8, 32), 11), 3);
    assert_eq!(Lp64dPieces::inside(integer(8, 32), 12), 4);
    assert_eq!(Lp64dPieces::inside(float(0, 64), 16), 8);
}

#[test]
fn pieces_have_the_widths_of_the_registers_that_carry_them() {
    // A half is a float piece of two bytes (M6b); a float of eight bits has no register.
    assert!(shape(2, 2, &[float(0, 16)]).valid());
    assert!(!shape(1, 1, &[float(0, 8)]).valid());
    assert!(!shape(16, 16, &[float(0, 128)]).valid());
    assert!(!shape(16, 8, &[float(0, 64), integer(8, 128)]).valid());
    assert!(!shape(16, 8, &[float(0, 64), integer(8, 3)]).valid());
}

#[test]
fn pieces_exclude_the_aarch64_aggregates() {
    let pieces = Lp64dPieces::new(&[float(0, 32), float(4, 32)]);
    let homogeneous = FloatAggregate {
        kind: FloatKind::F32,
        count: 2,
        abi_align: 8,
    };
    let record = RecordShape {
        floating: Some(homogeneous),
        lp64d: pieces,
        ..RecordShape::new(8, 4)
    };
    assert!(!record.valid());
    let vector = VectorAggregate {
        lanes: 2,
        bits: 32,
        count: 1,
    };
    let record = RecordShape {
        vector: Some(vector),
        lp64d: pieces,
        ..RecordShape::new(8, 8)
    };
    assert!(!record.valid());
}
