use evocc_memory::{AtomicOrder, AtomicRmwOp, CopyVolatility};
use evocc_mir::generic::allocation::{allocate, AllocationTarget};
use evocc_mir::generic::allocverify::verify_allocation;
use evocc_mir::isa::x86_64::{
    abi::LINUX, allocation::X86_64Allocation, encodings, expansions, regfile,
};
use evocc_mir::{
    BinOp, LoadKind, MBlock, MFunction, MInst, MTerm, RegClass, UnaryOp, VReg, WideMul, Width,
};

fn r(id: u32) -> VReg {
    VReg::new(id, RegClass::Gpr64)
}

#[test]
fn named_views_alias_the_same_hardware_register() {
    for (number, byte, word, dword, qword) in [
        (0, "al", "ax", "eax", "rax"),
        (4, "spl", "sp", "esp", "rsp"),
        (7, "dil", "di", "edi", "rdi"),
        (15, "r15b", "r15w", "r15d", "r15"),
    ] {
        assert_eq!(regfile::GPR8_VIEW.spell(number), byte);
        assert_eq!(regfile::GPR16_VIEW.spell(number), word);
        assert_eq!(regfile::GPR32_VIEW.spell(number), dword);
        assert_eq!(regfile::GPR64_VIEW.spell(number), qword);
    }
    assert_eq!(regfile::SIMD128_VIEW.spell(79), "xmm15");
    assert_eq!(LINUX.facts.argument_banks[0].0, [7, 6, 2, 1, 8, 9]);
    assert_eq!(LINUX.facts.result_banks[0].0, [0, 2]);
    assert_eq!(LINUX.facts.variadic_save_area_bytes(0), 48);
    assert_eq!(LINUX.facts.variadic_save_area_bytes(1), 128);
    assert_eq!(LINUX.trap_status, 132);
    assert_eq!(LINUX.va_list_bytes, 24);
    assert_eq!(LINUX.variadic_vector_count, 0);
}

#[test]
fn immediate_and_address_fields_keep_their_signed_boundaries() {
    for value in [i64::from(i32::MIN), -1, 0, i64::from(i32::MAX)] {
        assert!(encodings::displacement(value));
        assert!(encodings::binary_immediate(value as u64, Width::X));
    }
    for value in [
        i64::from(i32::MIN) - 1,
        i64::from(i32::MAX) + 1,
        i64::MAX,
        i64::MIN,
    ] {
        assert!(!encodings::displacement(value));
        assert!(!encodings::binary_immediate(value as u64, Width::X));
    }
    assert!(encodings::binary_immediate(u64::from(u32::MAX), Width::W));
    assert!(!encodings::binary_immediate(u64::from(u32::MAX), Width::X));
    assert!(!encodings::binary_immediate(1_u64 << 32, Width::W));
    assert_eq!(encodings::NOP_BYTES, 1);
}

#[test]
fn clobbers_distinguish_register_counts_from_immediates() {
    for width in [Width::W, Width::X] {
        for (op, clobbers) in [
            (BinOp::Lsl, &[1][..]),
            (BinOp::Lsr, &[1]),
            (BinOp::Asr, &[1]),
            (BinOp::SDiv, &[0, 2]),
            (BinOp::UDiv, &[0, 2]),
            (BinOp::Mul, &[]),
        ] {
            let inst = MInst::Binary {
                op,
                width,
                dst: r(0),
                lhs: r(1),
                rhs: r(2),
            };
            assert_eq!(expansions::clobbers(&inst), clobbers);
        }
        let inst = MInst::BinaryImm {
            op: BinOp::Lsl,
            width,
            dst: r(0),
            lhs: r(1),
            imm: 3,
        };
        assert_eq!(expansions::clobbers(&inst), []);
        for op in [UnaryOp::Rbit, UnaryOp::Rev16] {
            let inst = MInst::Unary {
                op,
                width,
                dst: r(0),
                src: r(1),
            };
            assert_eq!(
                expansions::clobbers(&inst),
                if width == Width::X { &[0][..] } else { &[] }
            );
        }
    }
    for op in [WideMul::Smulh, WideMul::Umulh] {
        let inst = MInst::WideMultiply {
            op,
            dst: r(0),
            lhs: r(1),
            rhs: r(2),
        };
        assert_eq!(expansions::clobbers(&inst), [0, 2]);
    }
}

#[test]
fn copy_and_atomic_clobbers_follow_the_expansion() {
    for size in [0, 1, 64, 65, 128] {
        for volatile in [
            CopyVolatility::None,
            CopyVolatility::Read,
            CopyVolatility::Write,
            CopyVolatility::ReadWrite,
        ] {
            let inst = MInst::MemCopy {
                dst: r(0),
                src: r(1),
                size,
                align: 1,
                volatile,
            };
            let expected = if size > 64 && volatile == CopyVolatility::None {
                &[1, 6, 7][..]
            } else {
                &[]
            };
            assert_eq!(expansions::clobbers(&inst), expected);
        }
    }
    for operation in [
        AtomicRmwOp::Add,
        AtomicRmwOp::Sub,
        AtomicRmwOp::Exchange,
        AtomicRmwOp::And,
        AtomicRmwOp::Or,
        AtomicRmwOp::Xor,
        AtomicRmwOp::Nand,
        AtomicRmwOp::CompareExchange,
    ] {
        let inst = MInst::AtomicRmw {
            dst: r(0),
            base: r(1),
            value: r(2),
            expected: Some(r(3)),
            operation,
            kind: LoadKind::X,
            order: AtomicOrder::SeqCst,
            volatile: false,
        };
        let looped = !matches!(
            operation,
            AtomicRmwOp::Add | AtomicRmwOp::Sub | AtomicRmwOp::Exchange
        );
        assert_eq!(
            expansions::clobbers(&inst),
            if looped { &[0][..] } else { &[] }
        );
    }
}

#[test]
fn sysv_boundaries_and_division_clobbers_share_the_allocator() {
    let input = MFunction {
        name: "quotient".into(),
        blocks: vec![MBlock {
            id: 0,
            args: (0..7).map(r).collect(),
            insts: vec![MInst::Binary {
                op: BinOp::UDiv,
                width: Width::X,
                dst: r(7),
                lhs: r(0),
                rhs: r(6),
            }],
            term: MTerm::Ret { values: vec![r(7)] },
        }],
    };
    let allocated = allocate(&X86_64Allocation, &input).unwrap();
    verify_allocation(&X86_64Allocation, &allocated).unwrap();
    let block = &allocated.blocks[0];
    for (arg, number) in block.args.iter().zip([7, 6, 2, 1, 8, 9]) {
        assert_eq!(allocated.assignment[&arg.id], number);
    }
    assert!(block
        .insts
        .iter()
        .any(|inst| matches!(inst, MInst::IncomingArg { slot: 0, .. })));
    let MTerm::Ret { values } = &block.term else {
        panic!("return");
    };
    assert_eq!(allocated.assignment[&values[0].id], 0);
    for number in X86_64Allocation.candidates(RegClass::Gpr64, false) {
        assert!(!regfile::RESERVED.contains(number));
    }
}
