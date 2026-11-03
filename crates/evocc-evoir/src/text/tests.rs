use evocc_types::{AddressSpace, EvoIRType, Region};

use crate::{
    AccessLayout, Block, CmpOp, Function, GlobalKind, GlobalObject, GlobalVisibility, Inst, Module,
    TrapReason, UbReason, Value,
};

use super::{render_module, render_type, FunctionRenderer, IndexSignedness, OffsetDirection};

fn value(id: u32, ty: EvoIRType) -> Value {
    Value { id, ty }
}

#[test]
fn first_block_is_entry_and_trap_uses_section_9_mnemonic() {
    let module = Module {
        tls: Vec::new(),
        lifecycle: Vec::new(),
        aliases: Vec::new(),
        assembly: Vec::new(),
        reserved_registers: Vec::new(),
        extern_objects: Vec::new(),
        declares: Vec::new(),
        globals: vec![],
        functions: vec![Function {
            section: None,
            patchable_entry: None,
            stack_protect: false,
            alignment: 4,
            linkage: crate::Linkage::Strong,
            visibility: crate::GlobalVisibility::External,
            variadic: false,
            name: "stopped".to_owned(),
            params: Vec::new(),
            ret_tys: vec![EvoIRType::Bits(32)],
            effects: crate::EffectSummary {
                may_trap: true,
                ..crate::EffectSummary::default()
            },
            blocks: vec![Block {
                id: 17,
                args: Vec::new(),
                insts: Vec::new(),
                terminator: Inst::Trap(TrapReason::ScalarFunctionFellOffEnd),
            }],
            param_marks: Vec::new(),
        }],
    };

    assert_eq!(
        render_module(&module),
        concat!(
            "func @stopped() -> (bits<32>) cc = target_default\n",
            "    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false }\n",
            "{\n",
            "^entry():\n",
            "    trap.scalar_function_fell_off_end\n",
            "}\n",
        )
    );
}

#[test]
fn module_global_has_exact_section_9_text() {
    let module = Module {
        reserved_registers: Vec::new(),
        tls: Vec::new(),
        lifecycle: Vec::new(),
        aliases: Vec::new(),
        assembly: Vec::new(),
        extern_objects: Vec::new(),
        declares: Vec::new(),
        globals: vec![GlobalObject {
            read_only: false,
            section: None,
            relocs: Vec::new(),
            symbol: "__evocc.string.7".to_owned(),
            origin: 7,
            kind: GlobalKind::StringLiteral,
            linkage: crate::Linkage::Strong,
            visibility: GlobalVisibility::Internal,
            layout: AccessLayout::new(3, 1),
            bytes: vec![0x45, 0x56, 0],
            initialized: vec![true, true, true],
        }],
        functions: vec![],
    };
    assert_eq!(
        render_module(&module),
        "global @__evocc.string.7 origin=7 kind=string_literal visibility=internal size=3 align=1 bytes=455600 initialized=111\n"
    );
}

#[test]
fn every_type_and_instruction_variant_has_exact_section_9_text() {
    let type_cases = [
        (EvoIRType::Bits(17), "bits<17>"),
        (EvoIRType::F16, "f16"),
        (EvoIRType::BF16, "bf16"),
        (EvoIRType::F32, "f32"),
        (EvoIRType::F64, "f64"),
        (EvoIRType::Ptr(AddressSpace::Generic), "ptr<generic>"),
        (EvoIRType::Ptr(AddressSpace::Global), "ptr<global>"),
        (EvoIRType::Ptr(AddressSpace::Stack), "ptr<stack>"),
        (
            EvoIRType::Ptr(AddressSpace::ThreadLocal),
            "ptr<threadlocal>",
        ),
        (
            EvoIRType::FnPtr {
                variadic: false,
                params: vec![
                    EvoIRType::Bits(32),
                    EvoIRType::Mem(Region::All),
                    EvoIRType::World,
                ],
                results: vec![
                    EvoIRType::Bits(32),
                    EvoIRType::Mem(Region::All),
                    EvoIRType::World,
                ],
                marks: Vec::new(),
            },
            "fnptr<(bits<32>, mem<all>, world)->(bits<32>, mem<all>, world)>",
        ),
        (
            EvoIRType::Vec(4, Box::new(EvoIRType::Bits(8))),
            "vec<4, bits<8>>",
        ),
        (EvoIRType::Mem(Region::All), "mem<all>"),
        (EvoIRType::Mem(Region::Unknown), "mem<unknown>"),
        (EvoIRType::Mem(Region::Global), "mem<global>"),
        (EvoIRType::Mem(Region::Stack), "mem<stack>"),
        (EvoIRType::Mem(Region::Heap), "mem<heap>"),
        (EvoIRType::Mem(Region::Escaped), "mem<escaped>"),
        (EvoIRType::World, "world"),
        (
            EvoIRType::Tuple(vec![EvoIRType::Bits(8), EvoIRType::World]),
            "tuple<bits<8>, world>",
        ),
        (EvoIRType::Void, "void"),
    ];
    for (ty, expected) in type_cases {
        assert_eq!(render_type(&ty), expected);
    }

    let bits = |id| value(id, EvoIRType::Bits(32));
    let pred = |id| value(id, EvoIRType::Bits(1));
    let pointer = |id| value(id, EvoIRType::Ptr(AddressSpace::Generic));
    let function_pointer = |id| {
        value(
            id,
            EvoIRType::FnPtr {
                variadic: false,
                params: vec![
                    EvoIRType::Bits(32),
                    EvoIRType::Mem(Region::All),
                    EvoIRType::World,
                ],
                results: vec![
                    EvoIRType::Bits(32),
                    EvoIRType::Mem(Region::All),
                    EvoIRType::World,
                ],
                marks: Vec::new(),
            },
        )
    };
    let memory = |id| value(id, EvoIRType::Mem(Region::All));
    let world = |id| value(id, EvoIRType::World);
    let renderer = FunctionRenderer { entry: 17 };
    let cases = vec![
        (Inst::Const(bits(0), 7), "%v0 = const.bits<32> 7"),
        (Inst::Uninitialized(bits(0)), "%v0 = uninitialized.bits<32>"),
        (
            Inst::Add(bits(0), bits(1), bits(2)),
            "%v0 = add.bits<32> %v1, %v2",
        ),
        (
            Inst::Sub(bits(0), bits(1), bits(2)),
            "%v0 = sub.bits<32> %v1, %v2",
        ),
        (
            Inst::Mul(bits(0), bits(1), bits(2)),
            "%v0 = mul.bits<32> %v1, %v2",
        ),
        (
            Inst::SRem(bits(0), bits(1), bits(2)),
            "%v0 = srem.bits<32> %v1, %v2",
        ),
        (
            Inst::URem(bits(0), bits(1), bits(2)),
            "%v0 = urem.bits<32> %v1, %v2",
        ),
        (
            Inst::Shl(bits(0), bits(1), bits(2)),
            "%v0 = shl.bits<32> %v1, %v2",
        ),
        (
            Inst::AShr(bits(0), bits(1), bits(2)),
            "%v0 = ashr.bits<32> %v1, %v2",
        ),
        (
            Inst::LShr(bits(0), bits(1), bits(2)),
            "%v0 = lshr.bits<32> %v1, %v2",
        ),
        (
            Inst::And(bits(0), bits(1), bits(2)),
            "%v0 = and.bits<32> %v1, %v2",
        ),
        (
            Inst::Or(bits(0), bits(1), bits(2)),
            "%v0 = or.bits<32> %v1, %v2",
        ),
        (
            Inst::Xor(bits(0), bits(1), bits(2)),
            "%v0 = xor.bits<32> %v1, %v2",
        ),
        (
            Inst::SignedAddDefined(pred(0), bits(1), bits(2)),
            "%v0 = signed_add_defined %v1, %v2",
        ),
        (
            Inst::SignedSubDefined(pred(0), bits(1), bits(2)),
            "%v0 = signed_sub_defined %v1, %v2",
        ),
        (
            Inst::SignedMulDefined(pred(0), bits(1), bits(2)),
            "%v0 = signed_mul_defined %v1, %v2",
        ),
        (
            Inst::DivisorNonZero(pred(0), bits(2)),
            "%v0 = divisor_nonzero %v2",
        ),
        (
            Inst::SignedDivRemNoOverflow(pred(0), bits(1), bits(2)),
            "%v0 = signed_div_rem_no_overflow %v1, %v2",
        ),
        (
            Inst::ShiftCountDefined {
                result: pred(0),
                shifted: bits(1),
                amount: bits(2),
                amount_signed: true,
            },
            "%v0 = shift_count_defined.signed %v1, %v2",
        ),
        (
            Inst::ShiftCountDefined {
                result: pred(0),
                shifted: bits(1),
                amount: bits(2),
                amount_signed: false,
            },
            "%v0 = shift_count_defined.unsigned %v1, %v2",
        ),
        (
            Inst::SignedShlDefined {
                result: pred(0),
                shifted: bits(1),
                amount: bits(2),
                amount_signed: false,
            },
            "%v0 = signed_shl_defined.unsigned %v1, %v2",
        ),
        (
            Inst::SignedShlDefined {
                result: pred(0),
                shifted: bits(1),
                amount: bits(2),
                amount_signed: true,
            },
            "%v0 = signed_shl_defined.signed %v1, %v2",
        ),
        (
            Inst::UbAssume(pred(0), UbReason::DivisionByZero),
            "ub.assume.division_by_zero %v0",
        ),
        (
            Inst::SDiv(bits(0), bits(1), bits(2)),
            "%v0 = sdiv.bits<32> %v1, %v2",
        ),
        (
            Inst::UDiv(bits(0), bits(1), bits(2)),
            "%v0 = udiv.bits<32> %v1, %v2",
        ),
        (
            Inst::ICmp(pred(0), CmpOp::Eq, bits(1), bits(2)),
            "%v0 = icmp.eq %v1, %v2",
        ),
        (
            Inst::ICmp(pred(0), CmpOp::Ne, bits(1), bits(2)),
            "%v0 = icmp.ne %v1, %v2",
        ),
        (
            Inst::ICmp(pred(0), CmpOp::SLt, bits(1), bits(2)),
            "%v0 = icmp.slt %v1, %v2",
        ),
        (
            Inst::ICmp(pred(0), CmpOp::SLe, bits(1), bits(2)),
            "%v0 = icmp.sle %v1, %v2",
        ),
        (
            Inst::ICmp(pred(0), CmpOp::ULt, bits(1), bits(2)),
            "%v0 = icmp.ult %v1, %v2",
        ),
        (
            Inst::ICmp(pred(0), CmpOp::ULe, bits(1), bits(2)),
            "%v0 = icmp.ule %v1, %v2",
        ),
        (Inst::Br(17, vec![]), "br ^entry()"),
        (
            Inst::CondBr(pred(0), 17, vec![bits(1)], 3, vec![bits(2)]),
            "cond_br %v0, ^entry(%v1), ^b3(%v2)",
        ),
        (Inst::Ret(vec![]), "ret"),
        (Inst::Ret(vec![bits(0)]), "ret %v0"),
        (
            Inst::Trap(TrapReason::ScalarFunctionFellOffEnd),
            "trap.scalar_function_fell_off_end",
        ),
        (Inst::PtrNull(pointer(0)), "%v0 = ptr.null : ptr<generic>"),
        (
            Inst::GlobalAddr {
                result: pointer(0),
                symbol: "counter".to_owned(),
            },
            "%v0 = global_addr @counter : ptr<generic>",
        ),
        (
            Inst::FuncAddr {
                result: function_pointer(0),
                symbol: "callee".to_owned(),
            },
            "%v0 = func_addr @callee : fnptr<(bits<32>, mem<all>, world)->(bits<32>, mem<all>, world)>",
        ),
        (
            Inst::Alloca {
                result: pointer(0),
                mem_in: memory(1),
                world_in: world(2),
                mem_out: memory(3),
                world_out: world(4),
                origin: 9,
                layout: AccessLayout::new(4, 4),
            },
            "(%v0, %v3, %v4) = alloca %v1, %v2 [origin=9, size=4, align=4]",
        ),
        (
            Inst::LifetimeEnd {
                mem_in: memory(1),
                world_in: world(2),
                pointer: pointer(0),
                mem_out: memory(3),
                world_out: world(4),
            },
            "(%v3, %v4) = lifetime.end %v1, %v2, %v0",
        ),
        (
            Inst::PointerValid {
                mem_in: memory(1),
                pointer: pointer(0),
                mem_out: memory(2),
            },
            "%v2 = pointer_valid %v1, %v0",
        ),
        (
            Inst::AccessInBounds {
                mem_in: memory(1),
                pointer: pointer(0),
                mem_out: memory(2),
                layout: AccessLayout::new(4, 4),
            },
            "%v2 = access_in_bounds %v1, %v0 [size=4, align=4]",
        ),
        (
            Inst::Load {
                result: bits(0),
                address: pointer(1),
                mem_in: memory(2),
                world_in: world(3),
                mem_out: memory(4),
                world_out: world(5),
                volatile: false,
                mask: None,
            },
            "(%v0, %v4, %v5) = load %v2, %v3, %v1 : bits<32>",
        ),
        (
            Inst::Store {
                address: pointer(1),
                value: bits(0),
                mem_in: memory(2),
                world_in: world(3),
                mem_out: memory(4),
                world_out: world(5),
                volatile: false,
                mask: None,
            },
            "(%v4, %v5) = store %v2, %v3, %v1, %v0",
        ),
        (
            Inst::Load {
                result: bits(0),
                address: pointer(1),
                mem_in: memory(2),
                world_in: world(3),
                mem_out: memory(4),
                world_out: world(5),
                volatile: true,
                mask: None,
            },
            "(%v0, %v4, %v5) = load volatile %v2, %v3, %v1 : bits<32>",
        ),
        (
            Inst::Store {
                address: pointer(1),
                value: bits(0),
                mem_in: memory(2),
                world_in: world(3),
                mem_out: memory(4),
                world_out: world(5),
                volatile: true,
                mask: None,
            },
            "(%v4, %v5) = store volatile %v2, %v3, %v1, %v0",
        ),
        (
            Inst::PtrOffset {
                result: pointer(0),
                base: pointer(1),
                index: bits(2),
                direction: OffsetDirection::Add,
                signedness: IndexSignedness::Unsigned,
                scale: 1,
            },
            "%v0 = ptr.offset.add.unsigned %v1, %v2 [scale=1]",
        ),
        (
            Inst::Call {
                returns_twice: false,
                arg_marks: Vec::new(),
                results: vec![bits(0)],
                callee: "callee".to_owned(),
                args: vec![bits(1)],
                mem_in: memory(2),
                world_in: world(3),
                mem_out: memory(4),
                world_out: world(5),
            },
            "(%v0, %v4, %v5) = call @callee(%v1, %v2, %v3)",
        ),
        (
            Inst::IndirectCall {
                arg_marks: Vec::new(),
                results: vec![bits(0)],
                callee: function_pointer(6),
                args: vec![bits(1)],
                mem_in: memory(2),
                world_in: world(3),
                mem_out: memory(4),
                world_out: world(5),
            },
            "(%v0, %v4, %v5) = call %v6(%v1, %v2, %v3)",
        ),
        (
            Inst::SExt(bits(0), bits(1), EvoIRType::Bits(32)),
            "%v0 = sext.bits<32> %v1",
        ),
        (
            Inst::ZExt(bits(0), bits(1), EvoIRType::Bits(32)),
            "%v0 = zext.bits<32> %v1",
        ),
        (
            Inst::Trunc(bits(0), bits(1), EvoIRType::Bits(32)),
            "%v0 = trunc.bits<32> %v1",
        ),
    ];
    for (inst, expected) in cases {
        assert_eq!(renderer.instruction(&inst), expected);
    }
}

/// The reservation table prints after the module assembly and reads back, and
/// a name that is no general register, or a repeat, makes the module invalid.
#[test]
fn the_reservation_table_prints_after_the_module_assembly_and_parses_back() {
    let module = Module {
        assembly: vec!["nop".to_owned()],
        reserved_registers: vec!["x28".to_owned(), "x19".to_owned()],
        ..Module::default()
    };
    let text = render_module(&module);
    assert_eq!(text, "asm \"nop\"\n\nreserve \"x28\"\nreserve \"x19\"\n");
    assert_eq!(
        crate::parse_section9_module(text.as_bytes()).unwrap(),
        module
    );
    for registers in [
        vec!["xmm1".to_owned()],
        vec!["nonsense".to_owned()],
        vec!["x28".to_owned(), "x28".to_owned()],
    ] {
        let invalid = Module {
            reserved_registers: registers.clone(),
            ..Module::default()
        };
        assert!(
            crate::validate_module(&invalid).is_err(),
            "{registers:?} is invalid"
        );
    }
    for registers in [vec!["x28"], vec!["r15"], vec!["s11"]] {
        let valid = Module {
            reserved_registers: registers.iter().map(|name| (*name).to_owned()).collect(),
            ..Module::default()
        };
        assert!(crate::validate_module(&valid).is_ok(), "{registers:?}");
    }
}
