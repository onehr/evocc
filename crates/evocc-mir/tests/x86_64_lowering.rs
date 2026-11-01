use evocc_mir::{allocate_for, lower_module_for, verify_allocation_against, MInst, Target};

fn identity(widths: &[u16], result: usize) -> evocc_evoir::Module {
    let params = widths
        .iter()
        .enumerate()
        .map(|(i, w)| format!("%arg{i}: bits<{w}>"))
        .collect::<Vec<_>>()
        .join(", ");
    let args = widths
        .iter()
        .enumerate()
        .map(|(i, w)| format!("%v{i}: bits<{w}>"))
        .collect::<Vec<_>>()
        .join(", ");
    let text = format!("func @f({params}) -> (bits<{}>) cc = target_default\n    effects {{ reads={{}}, writes={{}}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }}\n{{\n^entry({args}):\n    ret %v{result}\n}}\n", widths[result]);
    evocc_evoir::parse_section9_module(text.as_bytes()).unwrap()
}

#[test]
fn target_selects_sysv_registers_and_not_an_arm_classifier() {
    let target = Target::LinuxX86_64;
    assert_eq!(target.isa(), evocc_mir::Isa::X86_64);
    assert!(target.is_linux() && target.is_elf() && !target.is_darwin());
    assert_eq!(Target::parse("linux-x86_64"), Some(target));
    assert_eq!(target.mnemonic(), "linux-x86_64");
    assert!(target.aarch64_abi().is_none());
    assert_eq!(target.abi_facts().argument_banks[0].0, [7, 6, 2, 1, 8, 9]);
    assert_eq!(target.abi_facts().result_banks[0].0, [0, 2]);
}

#[test]
fn a_pair_does_not_skip_an_odd_register_position() {
    let source = identity(&[64, 128], 1);
    let lowered = lower_module_for(Target::LinuxX86_64, &source, &|_| false).unwrap();
    assert_eq!(lowered.functions[0].blocks[0].args.len(), 3);
    evocc_mir::validate_module(&lowered).unwrap();
    let function = evocc_mir::regalloc::checked_out_of_ssa(&lowered.functions[0], true).unwrap();
    let allocated = allocate_for(Target::LinuxX86_64, &function).unwrap();
    verify_allocation_against(Target::LinuxX86_64, &function, &allocated).unwrap();
}

#[test]
fn scalar_stack_arguments_start_after_six_registers() {
    let source = identity(&[64; 8], 7);
    let lowered = lower_module_for(Target::LinuxX86_64, &source, &|_| false).unwrap();
    let function = evocc_mir::regalloc::checked_out_of_ssa(&lowered.functions[0], true).unwrap();
    let allocated = allocate_for(Target::LinuxX86_64, &function).unwrap();
    verify_allocation_against(Target::LinuxX86_64, &function, &allocated).unwrap();
    let slots = allocated
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter_map(|i| match i {
            MInst::IncomingArg { slot, .. } => Some(*slot),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(slots, [0, 1]);
}

#[test]
fn integer_pairs_use_aligned_stack_slots_without_exhausting_registers() {
    for (prefix, expected) in [(5, vec![0, 1]), (7, vec![0, 2, 3, 4])] {
        let widths = vec![64; prefix]
            .into_iter()
            .chain([128, 64])
            .collect::<Vec<_>>();
        let source = identity(&widths, widths.len() - 1);
        let lowered = lower_module_for(Target::LinuxX86_64, &source, &|_| false).unwrap();
        let function =
            evocc_mir::regalloc::checked_out_of_ssa(&lowered.functions[0], true).unwrap();
        let allocated = allocate_for(Target::LinuxX86_64, &function).unwrap();
        verify_allocation_against(Target::LinuxX86_64, &function, &allocated).unwrap();
        let slots = allocated
            .blocks
            .iter()
            .flat_map(|b| &b.insts)
            .filter_map(|i| match i {
                MInst::IncomingArg { slot, .. } => Some(*slot),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(slots, expected);
    }
}

/// M3 admits `float` and `double`. Binary128, the half formats and the
/// vectors stay refused by name.
#[test]
fn floating_boundaries_beyond_sse2_remain_refused() {
    let with = |format: &str| {
        let text = evocc_evoir::render_module(&identity(&[64], 0)).replace("bits<64>", format);
        evocc_evoir::parse_section9_module(text.as_bytes()).unwrap()
    };
    for admitted in ["f32", "f64"] {
        let source = with(admitted);
        lower_module_for(Target::LinuxX86_64, &source, &|_| false).unwrap();
    }
    for refused in ["f128", "f16", "bf16"] {
        let source = with(refused);
        let errors = lower_module_for(Target::LinuxX86_64, &source, &|_| false).unwrap_err();
        assert!(errors.iter().all(|e| e.code == "E4009"), "{refused}");
    }
}

#[test]
fn native_entry_does_not_return_arm_assembly_for_x86_64() {
    let assembly =
        evocc_mir::native::compile_module_for(Target::LinuxX86_64, &identity(&[64], 0), &|_| true)
            .unwrap();
    assert!(assembly.contains("pushq %rbp"));
    assert!(assembly.contains("x86_64-unknown-linux-gnu"));
    assert!(!assembly.contains("stp x29"));
}
