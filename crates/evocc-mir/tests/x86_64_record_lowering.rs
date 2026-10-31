use evocc_mir::{allocate_for, lower_module_for, verify_allocation_against, MInst, MTerm, Target};

fn echo(size: u64, align: u32, classes: &str, prefix: usize) -> evocc_evoir::Module {
    let mut types = vec!["bits<64>".to_owned(); prefix];
    types.extend([
        "ptr<generic>".into(),
        "bits<64>".into(),
        "ptr<generic>".into(),
        "mem<all>".into(),
        "world".into(),
    ]);
    let params = types
        .iter()
        .enumerate()
        .map(|(i, ty)| {
            let mark = if i == prefix {
                format!(" byval({size}, {align}, sysv={classes})")
            } else if i == prefix + 2 {
                format!(" sret({size}, {align}, sysv={classes})")
            } else {
                String::new()
            };
            format!("%arg{i}: {ty}{mark}")
        })
        .collect::<Vec<_>>()
        .join(", ");
    let args = types
        .iter()
        .enumerate()
        .map(|(i, ty)| format!("%v{i}: {ty}"))
        .collect::<Vec<_>>()
        .join(", ");
    let n = types.len();
    let text = format!("func @echo({params}) -> (mem<all>, world) cc = target_default\n    effects {{ reads={{all}}, writes={{all}}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }}\n{{\n^entry({args}):\n    (%v{n}, %v{}) = copy %v{}, %v{}, %v{}, %v{prefix} [size={size}, align={align}]\n    ret %v{n}, %v{}\n}}\n", n+1, prefix+3, prefix+4, prefix+2, n+1);
    evocc_evoir::parse_section9_module(text.as_bytes()).unwrap()
}

fn lower_and_check(source: &evocc_evoir::Module) -> evocc_mir::MFunction {
    let module = lower_module_for(Target::LinuxX86_64, source, &|_| false).unwrap();
    evocc_mir::validate_module(&module).unwrap();
    for source in &module.functions {
        let function = evocc_mir::regalloc::checked_out_of_ssa(source, true).unwrap();
        let allocated = allocate_for(Target::LinuxX86_64, &function).unwrap();
        verify_allocation_against(Target::LinuxX86_64, &function, &allocated).unwrap();
    }
    module.functions.last().unwrap().clone()
}

#[test]
fn record_entry_and_result_keep_padding_empty_and_memory_shapes() {
    for (size, align, classes, result_count) in [
        (1, 1, "integer", 1),
        (12, 4, "integer.integer", 2),
        (16, 16, "integer.none", 1),
        (16, 8, "none.integer", 1),
        (0, 1, "empty", 0),
        (24, 8, "memory", 1),
        (9, 1, "memory", 1),
    ] {
        let function = lower_and_check(&echo(size, align, classes, 0));
        assert!(matches!(
            function.blocks[0].insts.first(),
            Some(MInst::ArgPlacement { .. })
        ));
        assert!(!function
            .blocks
            .iter()
            .flat_map(|b| &b.insts)
            .any(|i| matches!(i, MInst::IndirectResult)));
        let counts = function
            .blocks
            .iter()
            .filter_map(|b| match &b.term {
                MTerm::Ret { values } => Some(values.len()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(counts, [result_count], "{classes}");
    }
}

#[test]
fn an_exhausted_record_keeps_the_last_general_register_free() {
    let function = lower_and_check(&echo(16, 8, "integer.integer", 5));
    let MInst::ArgPlacement { arguments } = &function.blocks[0].insts[0] else {
        panic!()
    };
    assert_eq!(
        arguments
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["5=memory(16,8)"]
    );
    assert_eq!(function.blocks[0].args.len(), 7);
}

#[test]
fn memory_return_pointer_is_first_and_is_also_returned() {
    let function = lower_and_check(&echo(24, 8, "memory", 2));
    let MInst::ArgPlacement { arguments } = &function.blocks[0].insts[0] else {
        panic!()
    };
    assert_eq!(
        arguments
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["3=memory(24,8)"]
    );
    assert_eq!(function.blocks[0].args.len(), 5);
    assert!(function
        .blocks
        .iter()
        .any(|b| matches!(&b.term, MTerm::Ret { values } if values.len() == 1)));
}

fn caller(mut module: evocc_evoir::Module, indirect: bool) -> evocc_evoir::Module {
    use evocc_evoir::{Inst, Value};
    let mut function = module.functions[0].clone();
    function.name = "caller".into();
    let block = &mut function.blocks[0];
    let Inst::Copy {
        mem_in,
        world_in,
        mem_out,
        world_out,
        ..
    } = block.insts.remove(0)
    else {
        panic!()
    };
    let args = block.args[..block.args.len() - 2]
        .iter()
        .map(|a| a.value.clone())
        .collect();
    if indirect {
        let callee = Value {
            id: world_out.id + 1,
            ty: evocc_types::EvoIRType::FnPtr {
                params: function.params.iter().map(|p| p.ty.clone()).collect(),
                results: function.ret_tys.clone(),
                variadic: false,
                marks: function.param_marks.clone(),
            },
        };
        block.insts.push(Inst::FuncAddr {
            result: callee.clone(),
            symbol: "echo".into(),
        });
        block.insts.push(Inst::IndirectCall {
            results: vec![],
            callee,
            args,
            arg_marks: vec![],
            mem_in,
            world_in,
            mem_out,
            world_out,
        });
    } else {
        block.insts.push(Inst::Call {
            results: vec![],
            callee: "echo".into(),
            args,
            arg_marks: vec![],
            returns_twice: false,
            mem_in,
            world_in,
            mem_out,
            world_out,
        });
    }
    module.functions.push(function);
    module.recompute_effect_summaries();
    evocc_evoir::validate_module(&module).unwrap();
    module
}

#[test]
fn direct_and_indirect_calls_share_entry_placement_and_record_results() {
    for (size, align, classes) in [
        (0, 1, "empty"),
        (1, 1, "integer"),
        (12, 4, "integer.integer"),
        (16, 16, "integer.none"),
        (24, 8, "memory"),
        (9, 1, "memory"),
    ] {
        for prefix in [0, 5, 6, 7] {
            for indirect in [false, true] {
                let function =
                    lower_and_check(&caller(echo(size, align, classes, prefix), indirect));
                let placements = function
                    .blocks
                    .iter()
                    .flat_map(|b| &b.insts)
                    .filter_map(|i| match i {
                        MInst::ArgPlacement { arguments } => Some(arguments),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(placements.len(), 2);
                assert_eq!(placements[0], placements[1]);
                let instructions = &function.blocks[0].insts;
                let position = instructions
                    .iter()
                    .position(|i| matches!(i, MInst::Bl { .. } | MInst::Blr { .. }))
                    .unwrap();
                assert!(matches!(
                    instructions[position - 1],
                    MInst::ArgPlacement { .. }
                ));
            }
        }
    }
}
