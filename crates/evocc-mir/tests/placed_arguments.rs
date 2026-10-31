use evocc_mir::generic::abi::ArgumentPlacement;
use evocc_mir::validate::validate_function;
use evocc_mir::{
    allocate_for, parse_module, render_module, verify_allocation_against, MBlock, MFunction, MInst,
    MModule, MTerm, RegClass, Target, VReg,
};

fn reg(id: u32) -> VReg {
    VReg::new(id, RegClass::Gpr64)
}

fn marker(items: &[&str]) -> MInst {
    MInst::ArgPlacement {
        arguments: items.iter().map(|item| item.parse().unwrap()).collect(),
    }
}

fn entry() -> MFunction {
    MFunction {
        name: "stack_pair".into(),
        blocks: vec![MBlock {
            id: 0,
            args: (0..8).map(reg).collect(),
            insts: vec![marker(&["5=stack(16)", "6=stack(8)"])],
            term: MTerm::Ret {
                values: vec![reg(7)],
            },
        }],
    }
}

fn caller(size: u64) -> MFunction {
    MFunction {
        name: "record_call".into(),
        blocks: vec![MBlock {
            id: 0,
            args: (0..8).map(reg).collect(),
            insts: vec![
                marker(&[]),
                marker(&[&format!("0=memory({size},32)")]),
                MInst::Bl {
                    symbol: "callee".into(),
                    args: (0..8).map(reg).collect(),
                    results: vec![reg(8)],
                    fp_mode: None,
                    returns_twice: false,
                },
            ],
            term: MTerm::Ret {
                values: vec![reg(8)],
            },
        }],
    }
}

#[test]
fn placed_argument_forms_round_trip_without_losing_metadata() {
    let mut function = entry();
    function.blocks[0].insts.extend([
        MInst::IncomingAddress {
            dst: reg(8),
            slot: 3,
        },
        MInst::OutgoingCopy {
            src: reg(8),
            slot: 5,
            size: 24,
        },
    ]);
    let module = MModule {
        functions: vec![function],
        ..MModule::default()
    };
    let text = render_module(&module);
    assert!(text.contains("arg.placement [5=stack(16), 6=stack(8)]"));
    assert!(text.contains("%v8:gpr64 = arg.incoming.address [slot #3]"));
    assert!(text.contains("arg.outgoing.copy [slot #5], [%v8], #24"));
    assert_eq!(parse_module(&text).unwrap(), module);
}

#[test]
fn a_forced_pair_does_not_take_the_last_argument_register() {
    let function = entry();
    validate_function(&function).unwrap();
    let allocated = allocate_for(Target::LinuxX86_64, &function).unwrap();
    verify_allocation_against(Target::LinuxX86_64, &function, &allocated).unwrap();
    let slots: Vec<_> = allocated.blocks[0]
        .insts
        .iter()
        .filter_map(|inst| match inst {
            MInst::IncomingArg { dst, slot } => Some((dst.id, *slot)),
            _ => None,
        })
        .collect();
    assert_eq!(slots, [(5, 0), (6, 1)]);
    let incoming = allocated.blocks[0]
        .insts
        .iter()
        .find_map(|inst| match inst {
            MInst::Mov { dst, src } if dst.id == 7 => Some(allocated.assignment[&src.id]),
            _ => None,
        });
    assert_eq!(incoming, Some(9));
}

#[test]
fn memory_arguments_use_an_address_at_entry_and_a_copy_at_the_call() {
    let mut callee = entry();
    callee.blocks[0].insts[0] = marker(&["0=memory(24,8)"]);
    let allocated = allocate_for(Target::LinuxX86_64, &callee).unwrap();
    verify_allocation_against(Target::LinuxX86_64, &callee, &allocated).unwrap();
    assert!(allocated.blocks[0].insts.iter().any(|inst| matches!(inst,
        MInst::IncomingAddress { dst, slot: 0 } if *dst == reg(0))));
    for size in [24, 80] {
        let function = caller(size);
        validate_function(&function).unwrap();
        let allocated = allocate_for(Target::LinuxX86_64, &function).unwrap();
        verify_allocation_against(Target::LinuxX86_64, &function, &allocated).unwrap();
        let instructions = &allocated.blocks[0].insts;
        let copy = instructions
            .iter()
            .position(|inst| {
                matches!(inst,
            MInst::OutgoingCopy { slot: 0, size: actual, .. } if *actual == size)
            })
            .unwrap();
        let call = instructions
            .iter()
            .position(|inst| matches!(inst, MInst::Bl { .. }))
            .unwrap();
        assert!(copy < call);
        assert_eq!(allocated.outgoing, (size + 8).next_multiple_of(16));
        assert_eq!(
            evocc_mir::emit::frame_of_for(Target::LinuxX86_64, &allocated).alignment,
            32
        );
    }
}

#[test]
fn placement_adjacency_and_argument_indices_are_checked() {
    let mut function = entry();
    for arguments in [
        vec![ArgumentPlacement::Stack {
            argument: 8,
            align: 8,
        }],
        vec!["1=stack(8)".parse().unwrap(), "1=stack(8)".parse().unwrap()],
        vec![ArgumentPlacement::Memory {
            argument: 0,
            size: 0,
            align: 8,
        }],
    ] {
        function.blocks[0].insts = vec![MInst::ArgPlacement { arguments }];
        assert!(validate_function(&function).is_err());
        assert!(allocate_for(Target::LinuxX86_64, &function).is_err());
    }
    function.blocks[0].insts = vec![marker(&[]), marker(&["0=stack(8)"])];
    assert!(validate_function(&function).is_err());
    assert!(allocate_for(Target::LinuxX86_64, &function).is_err());
}

#[test]
fn allocation_replay_rejects_a_changed_or_hoisted_record_copy() {
    let function = caller(80);
    let allocated = allocate_for(Target::LinuxX86_64, &function).unwrap();
    let copy = allocated.blocks[0]
        .insts
        .iter()
        .position(|inst| matches!(inst, MInst::OutgoingCopy { .. }))
        .unwrap();
    for field in 0..4 {
        let mut forged = allocated.clone();
        let MInst::OutgoingCopy { src, slot, size } = &mut forged.blocks[0].insts[copy] else {
            unreachable!()
        };
        match field {
            0 => *slot += 1,
            1 => *size -= 8,
            2 => *src = reg(1),
            _ => {
                forged.blocks[0].insts.remove(copy);
            }
        }
        assert!(
            verify_allocation_against(Target::LinuxX86_64, &function, &forged).is_err(),
            "field {field}"
        );
    }
    let mut forged = allocated.clone();
    let inst = forged.blocks[0].insts.remove(copy);
    forged.blocks[0].insts.insert(0, inst);
    assert!(verify_allocation_against(Target::LinuxX86_64, &function, &forged).is_err());
}

#[test]
fn a_scalar_store_cannot_replace_or_overwrite_a_record_copy() {
    let function = caller(80);
    let allocated = allocate_for(Target::LinuxX86_64, &function).unwrap();
    let copy = allocated.blocks[0]
        .insts
        .iter()
        .position(|i| matches!(i, MInst::OutgoingCopy { .. }))
        .unwrap();
    let MInst::OutgoingCopy { src, .. } = allocated.blocks[0].insts[copy] else {
        unreachable!()
    };
    for slot in [0, 1, 9] {
        let mut forged = allocated.clone();
        forged.blocks[0]
            .insts
            .insert(copy + 1, MInst::OutgoingArg { src, slot });
        assert!(
            verify_allocation_against(Target::LinuxX86_64, &function, &forged).is_err(),
            "slot {slot}"
        );
    }
    let mut forged = allocated.clone();
    forged.blocks[0].insts[copy] = MInst::OutgoingArg { src, slot: 0 };
    assert!(verify_allocation_against(Target::LinuxX86_64, &function, &forged).is_err());
}

#[test]
fn incoming_record_addresses_are_bound_to_the_declared_slot() {
    let mut function = entry();
    function.blocks[0].insts = vec![marker(&["0=memory(24,8)", "1=memory(24,8)"])];
    function.blocks[0].term = MTerm::Ret {
        values: vec![reg(0)],
    };
    let allocated = allocate_for(Target::LinuxX86_64, &function).unwrap();
    verify_allocation_against(Target::LinuxX86_64, &function, &allocated).unwrap();
    for slot in [1, 3] {
        let mut forged = allocated.clone();
        let inst = forged.blocks[0]
            .insts
            .iter_mut()
            .find(|i| matches!(i, MInst::IncomingAddress { dst, .. } if *dst == reg(0)))
            .unwrap();
        *inst = MInst::IncomingAddress { dst: reg(0), slot };
        assert!(verify_allocation_against(Target::LinuxX86_64, &function, &forged).is_err());
    }
}

#[test]
fn invalid_pointer_classes_and_stack_overflow_fail_before_allocation() {
    let mut function = entry();
    function.blocks[0].insts = vec![marker(&["0=memory(24,8)"])];
    function.blocks[0].args[0].class = RegClass::Gpr32;
    assert!(validate_function(&function).is_err());
    assert!(allocate_for(Target::LinuxX86_64, &function).is_err());
    function.blocks[0].args[0] = reg(0);
    function.blocks[0].insts = vec![marker(&["0=memory(34359738360,8)"])];
    assert!(allocate_for(Target::LinuxX86_64, &function)
        .unwrap_err()
        .contains("overflow"));
    for inst in [
        MInst::IncomingAddress {
            dst: reg(8),
            slot: 0,
        },
        MInst::OutgoingCopy {
            src: reg(0),
            slot: 0,
            size: 24,
        },
    ] {
        function.blocks[0].insts = vec![inst];
        assert!(validate_function(&function).is_err());
        assert!(allocate_for(Target::LinuxX86_64, &function).is_err());
    }
}
