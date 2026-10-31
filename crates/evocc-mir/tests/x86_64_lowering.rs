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
fn unsupported_boundaries_do_not_use_the_arm_plan() {
    for widths in [
        vec![64, 64, 64, 64, 64, 128],
        vec![64; 7].into_iter().chain([128]).collect(),
    ] {
        let source = identity(&widths, widths.len() - 1);
        let errors = lower_module_for(Target::LinuxX86_64, &source, &|_| false).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.detail.contains("stack placement of an integer pair")),
            "{errors:?}"
        );
    }
    let text = evocc_evoir::render_module(&identity(&[64], 0)).replace("bits<64>", "f64");
    let source = evocc_evoir::parse_section9_module(text.as_bytes()).unwrap();
    let errors = lower_module_for(Target::LinuxX86_64, &source, &|_| false).unwrap_err();
    assert!(errors.iter().all(|e| e.code == "E4009"));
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
