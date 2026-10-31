use evocc_mir::generic::abi::{ArgumentCursor, ArgumentPlacement};
use evocc_mir::generic::register::RegisterList;

const BANKS: [RegisterList; 2] = [RegisterList(&[7, 6, 2]), RegisterList(&[64, 65])];

#[test]
fn forced_stack_placement_preserves_both_register_counters() {
    let mut cursor = ArgumentCursor::new(&BANKS);
    assert_eq!(cursor.place(0, 1), Ok(7));
    assert_eq!(cursor.stack(1, 1), Ok(0));
    assert_eq!(cursor.stack(2, 4), Ok(4));
    assert_eq!((cursor.used(0), cursor.used(1)), (1, 0));
    assert_eq!(cursor.place(0, 1), Ok(6));
    assert_eq!(cursor.place(1, 2), Ok(64));
    assert_eq!(cursor.stack_words(), 6);
}

#[test]
fn rejected_stack_extent_does_not_advance_the_cursor() {
    let mut cursor = ArgumentCursor::new(&BANKS);
    assert_eq!(cursor.stack(1, 1), Ok(0));
    for (words, alignment) in [(0, 1), (1, 0), (1, 3), (u32::MAX, 1)] {
        assert!(cursor.stack(words, alignment).is_err());
        assert_eq!(cursor.stack_words(), 1);
        assert_eq!(cursor.used(0), 0);
    }
    assert_eq!(cursor.stack(u32::MAX - 2, 1), Ok(1));
    assert!(cursor.stack(1, 4).is_err());
    assert_eq!(cursor.stack_words(), u32::MAX - 1);
}

#[test]
fn placement_text_preserves_sizes_alignments_and_positions() {
    for text in ["0=stack(16)", "3=memory(24,8)", "7=memory(1,1)"] {
        let placement: ArgumentPlacement = text.parse().unwrap();
        assert_eq!(placement.to_string(), text);
    }
    for text in [
        "0=stack(0)",
        "0=stack(3)",
        "0=memory(0,8)",
        "0=memory(3,0)",
        "0=memory(3,7)",
        "-1=stack(8)",
        "+1=stack(8)",
        "0=register(8)",
        "0=memory(24)",
        "0=memory(24,8,1)",
        "0=stack(8)junk",
        "0=stack(4294967296)",
        "0=memory(18446744073709551616,8)",
    ] {
        assert!(text.parse::<ArgumentPlacement>().is_err(), "{text}");
    }
}

#[test]
fn placements_require_ordered_distinct_existing_arguments() {
    let a: ArgumentPlacement = "0=stack(16)".parse().unwrap();
    let b: ArgumentPlacement = "2=memory(24,8)".parse().unwrap();
    assert!(ArgumentPlacement::validate_list(&[a, b], 3).is_ok());
    assert!(ArgumentPlacement::validate_list(&[], 0).is_ok());
    for (items, count) in [(vec![a, b], 2), (vec![b, a], 3), (vec![a, a], 1)] {
        assert!(ArgumentPlacement::validate_list(&items, count).is_err());
    }
}

#[test]
fn byte_placement_uses_the_abi_slot_size() {
    let memory: ArgumentPlacement = "0=memory(10,8)".parse().unwrap();
    let piece: ArgumentPlacement = "1=stack(16)".parse().unwrap();
    let mut cursor = ArgumentCursor::new(&BANKS);
    assert_eq!(memory.place(&mut cursor, 1, 4), Ok(0));
    assert_eq!(cursor.stack_words(), 3);
    assert_eq!(piece.place(&mut cursor, 2, 4), Ok(4));
    assert_eq!(cursor.stack_words(), 6);
    assert_eq!(cursor.place(0, 1), Ok(7));
    let huge: ArgumentPlacement = "0=memory(18446744073709551615,8)".parse().unwrap();
    assert!(huge.place(&mut cursor, 1, 8).is_err());
    assert!(memory.place(&mut cursor, 1, 0).is_err());
    assert!(memory.place(&mut cursor, 1, 3).is_err());
    assert_eq!(cursor.stack_words(), 6);
}
