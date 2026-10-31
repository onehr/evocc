use evocc_mir::isa::x86_64::{conditions::Family, emit::emit_function};
use evocc_mir::*;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::process::Command;

fn r(id: u32, width: Width) -> VReg {
    VReg::new(id, width.class())
}

#[test]
fn conditions_preserve_the_producers_carry_convention() {
    let conditions = [
        Cond::Eq,
        Cond::Ne,
        Cond::Lt,
        Cond::Le,
        Cond::Gt,
        Cond::Ge,
        Cond::Lo,
        Cond::Ls,
        Cond::Hi,
        Cond::Hs,
        Cond::Vs,
        Cond::Vc,
        Cond::Cs,
        Cond::Cc,
    ];
    for (family, names) in [
        (
            Family::Subtract,
            [
                "e", "ne", "l", "le", "g", "ge", "b", "be", "a", "ae", "o", "no", "ae", "b",
            ],
        ),
        (
            Family::Add,
            [
                "e", "ne", "l", "le", "g", "ge", "ae", "", "", "b", "o", "no", "b", "ae",
            ],
        ),
        (
            Family::Logical,
            [
                "e", "ne", "l", "le", "g", "ge", "ae", "", "", "b", "o", "no", "b", "ae",
            ],
        ),
    ] {
        for (cond, expected) in conditions.into_iter().zip(names) {
            if expected.is_empty() {
                assert!(family.condition(cond).is_err());
            } else {
                assert_eq!(family.condition(cond).unwrap(), expected);
            }
        }
        assert_eq!(
            family.invert_carry(CarryOp::Adc),
            family == Family::Subtract
        );
        assert_eq!(
            family.invert_carry(CarryOp::Sbc),
            family != Family::Subtract
        );
    }
}

fn assigned(name: &str, width: Width, values: &[u64], insts: Vec<MInst>, alias: u8) -> Allocated {
    let input_classes: BTreeMap<_, _> = insts
        .iter()
        .flat_map(inst_uses)
        .map(|r| (r.id, r.class))
        .collect();
    let mut body: Vec<_> = values
        .iter()
        .enumerate()
        .map(|(id, &imm)| MInst::MovImm {
            dst: VReg::new(
                id as u32,
                input_classes
                    .get(&(id as u32))
                    .copied()
                    .unwrap_or(width.class()),
            ),
            imm: if input_classes.get(&(id as u32)) == Some(&RegClass::Gpr32) {
                imm & u64::from(u32::MAX)
            } else {
                imm & width.mask()
            },
        })
        .collect();
    body.extend(insts);
    body.push(MInst::Mov {
        dst: r(40, width),
        src: r(3, width),
    });
    let function = MFunction {
        name: name.into(),
        blocks: vec![MBlock {
            id: 0,
            args: vec![],
            insts: body,
            term: MTerm::Ret {
                values: vec![r(40, width)],
            },
        }],
    };
    let text = render_module(&MModule {
        globals: vec![],
        functions: vec![function],
    });
    let function = parse_module(&text).unwrap().functions.remove(0);
    validate_module(&MModule {
        globals: vec![],
        functions: vec![function.clone()],
    })
    .unwrap();
    let allocated = Allocated {
        name: name.into(),
        blocks: function.blocks.clone(),
        input: function,
        assignment: BTreeMap::from([
            (0, 6),
            (1, 7),
            (2, 8),
            (3, alias),
            (5, 9),
            (10, 0),
            (11, 0),
            (40, 0),
        ]),
        spilled: 0,
        frame_slots: 0,
        used_callee_saved: vec![],
        parameters: 0,
        outgoing: 0,
        indirect_result: false,
        internal: false,
    };
    verify_allocation_for(Target::LinuxX86_64, &allocated).unwrap();
    allocated
}

#[derive(Default)]
struct Cases {
    assembly: String,
    declarations: String,
    checks: String,
    count: usize,
}

impl Cases {
    fn add(&mut self, width: Width, values: &[u64], insts: Vec<MInst>, alias: u8) {
        let name = format!("probe_{}", self.count);
        let allocated = assigned(&name, width, values, insts, alias);
        let module = MModule {
            globals: vec![],
            functions: vec![allocated.input.clone()],
        };
        let outcome = interpret_module(&module, &name, &[], MirLimits::new(100)).unwrap();
        let [MirValue::Int(expected)] = outcome.results.as_slice() else {
            panic!("{outcome:?}")
        };
        self.assembly.push_str(&emit_function(&allocated).unwrap());
        writeln!(self.declarations, "extern unsigned long {name}(void);").unwrap();
        writeln!(
            self.checks,
            "if ({name}() != 0x{expected:016x}UL) {{ printf(\"FAIL {name}\\n\"); return 1; }}"
        )
        .unwrap();
        self.count += 1;
    }

    fn run(self) {
        let root =
            std::env::temp_dir().join(format!("evocc-x86-expansions-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("subject.s"),
            self.assembly + "\n.section .note.GNU-stack,\"\",@progbits\n",
        )
        .unwrap();
        std::fs::write(root.join("driver.c"), format!("#include <stdio.h>\n{}\nint main(void) {{ {} printf(\"checks={}\\n\"); return 0; }}\n", self.declarations, self.checks, self.count)).unwrap();
        let llvm = Command::new("clang")
            .args(["-target", "x86_64-unknown-linux-gnu", "-c"])
            .arg(root.join("subject.s"))
            .arg("-o")
            .arg(root.join("llvm.o"))
            .output()
            .unwrap();
        assert!(
            llvm.status.success(),
            "{}; retained {}",
            String::from_utf8_lossy(&llvm.stderr),
            root.display()
        );
        let output = Command::new("/usr/local/bin/container").args(["run", "--rm", "--platform", "linux/amd64", "--network", "none", "--cpus", "2", "--memory", "2G", "-v"])
            .arg(format!("{}:/work", root.display())).args(["-w", "/work", "evo-nexlab-amd64:sealed", "sh", "-ec",
                "gcc-14 -c subject.s -o gnu.o; objdump -d --no-show-raw-insn gnu.o > disassembly; gcc-14 driver.c gnu.o -o gnu-run; ./gnu-run; gcc-14 driver.c llvm.o -o llvm-run; ./llvm-run"])
            .output().unwrap();
        assert!(
            output.status.success(),
            "{}\n{}\nretained {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
            root.display()
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout)
                .matches(&format!("checks={}", self.count))
                .count(),
            2
        );
        let disassembly = std::fs::read_to_string(root.join("disassembly")).unwrap();
        for mnemonic in ["idiv", "div", "bsr", "bswap", "set", "adc", "sbb", "cmov"] {
            assert!(disassembly.contains(mnemonic), "missing {mnemonic}");
        }
        println!("expansions={} GNU=PASS LLVM=PASS", self.count);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn integer_expansions_match_the_interpreter_under_both_assemblers() {
    let mut cases = Cases::default();
    for width in [Width::W, Width::X] {
        let (dst, lhs, rhs) = (r(3, width), r(0, width), r(1, width));
        let flags = VReg::new(10, RegClass::Flags);
        let mut pairs = vec![
            (0, 0),
            (1, 1),
            (u64::MAX, 1),
            (1, u64::MAX),
            (1 << (width.bits() - 1), u64::MAX),
            (0x123456789abcdef, 0xfedcba9876543210),
            (width.mask() >> 1, 1),
        ];
        let mut seed = 0x48b2d390fcc3576a_u64;
        for _ in 0..8 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let a = seed;
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            pairs.push((a, seed));
        }
        for (a, b) in pairs {
            for alias in [9, 6, 7] {
                for op in [
                    BinOp::Add,
                    BinOp::Sub,
                    BinOp::Mul,
                    BinOp::And,
                    BinOp::Orr,
                    BinOp::Eor,
                    BinOp::SDiv,
                    BinOp::UDiv,
                    BinOp::Lsl,
                    BinOp::Lsr,
                    BinOp::Asr,
                ] {
                    for rhs in [rhs, lhs] {
                        cases.add(
                            width,
                            &[a, b],
                            vec![MInst::Binary {
                                op,
                                dst,
                                lhs,
                                rhs,
                                width,
                            }],
                            alias,
                        );
                    }
                }
                for op in [UnaryOp::Clz, UnaryOp::Rbit, UnaryOp::Rev, UnaryOp::Rev16] {
                    cases.add(
                        width,
                        &[a],
                        vec![MInst::Unary {
                            op,
                            dst,
                            src: lhs,
                            width,
                        }],
                        alias,
                    );
                }
                for cond in [
                    Cond::Eq,
                    Cond::Ne,
                    Cond::Lo,
                    Cond::Hs,
                    Cond::Hi,
                    Cond::Ls,
                    Cond::Lt,
                    Cond::Ge,
                    Cond::Gt,
                    Cond::Le,
                    Cond::Vs,
                    Cond::Vc,
                ] {
                    cases.add(
                        width,
                        &[a, b],
                        vec![
                            MInst::Cmp {
                                dst: flags,
                                lhs,
                                rhs,
                                width,
                            },
                            MInst::Cset { dst, flags, cond },
                        ],
                        alias,
                    );
                    cases.add(
                        width,
                        &[a, b],
                        vec![
                            MInst::Cmp {
                                dst: flags,
                                lhs,
                                rhs,
                                width,
                            },
                            MInst::Csel {
                                dst,
                                flags,
                                lhs,
                                rhs,
                                cond,
                                width,
                            },
                        ],
                        alias,
                    );
                }
                for op in [CarryOp::Adc, CarryOp::Sbc] {
                    for producer in [
                        MInst::Cmp {
                            dst: flags,
                            lhs,
                            rhs,
                            width,
                        },
                        MInst::FlagBinary {
                            op: FlagOp::Adds,
                            dst: r(2, width),
                            flags,
                            lhs,
                            rhs,
                            width,
                        },
                        MInst::TstImm {
                            dst: flags,
                            lhs,
                            imm: 0xff,
                            width,
                        },
                    ] {
                        cases.add(
                            width,
                            &[a, b],
                            vec![
                                producer,
                                MInst::CarryBinary {
                                    op,
                                    dst,
                                    flags,
                                    lhs,
                                    rhs,
                                    width,
                                },
                            ],
                            alias,
                        );
                    }
                }
            }
        }
        for count in 0..=2 * width.bits() {
            for op in [BinOp::Lsl, BinOp::Lsr, BinOp::Asr] {
                cases.add(
                    width,
                    &[0xf0000000f0000001, u64::from(count)],
                    vec![MInst::Binary {
                        op,
                        dst,
                        lhs,
                        rhs,
                        width,
                    }],
                    7,
                );
            }
        }
    }
    immediate_and_bitfield_cases(&mut cases);
    multiply_and_flag_cases(&mut cases);
    memory_cases(&mut cases);
    call_and_branch_cases(&mut cases);
    cases.run();
}

impl Cases {
    fn module_entry(&mut self, module: MModule, name: &str, require_spill: bool) {
        validate_module(&module).unwrap();
        let outcome = interpret_module(&module, name, &[], MirLimits::new(10000)).unwrap();
        let [MirValue::Int(expected)] = outcome.results.as_slice() else {
            panic!("{outcome:?}")
        };
        let mut spilled = 0;
        for function in &module.functions {
            let input = regalloc::checked_out_of_ssa(function, true).unwrap();
            let allocated = allocate_for(Target::LinuxX86_64, &input).unwrap();
            verify_allocation_against(Target::LinuxX86_64, &input, &allocated).unwrap();
            spilled += allocated.spilled;
            self.assembly.push_str(&emit_function(&allocated).unwrap());
        }
        assert!(!require_spill || spilled > 0);
        writeln!(self.declarations, "extern unsigned long {name}(void);").unwrap();
        writeln!(
            self.checks,
            "if ({name}() != 0x{expected:016x}UL) {{ printf(\"FAIL {name}\\n\"); return 1; }}"
        )
        .unwrap();
        self.count += 1;
    }
}

fn call_and_branch_cases(cases: &mut Cases) {
    for width in [Width::W, Width::X] {
        for count in [0, 1, 6, 7, 8, 30] {
            let name = format!("probe_{}", cases.count);
            let callee_name = format!("{name}_callee");
            let args = (0..count).map(|id| r(id, width)).collect::<Vec<_>>();
            let mut callee = vec![MInst::MovImm {
                dst: r(100, width),
                imm: 3,
            }];
            for id in 0..count {
                callee.push(MInst::Binary {
                    op: BinOp::Add,
                    dst: r(101 + id, width),
                    lhs: r(100 + id, width),
                    rhs: r(id, width),
                    width,
                });
            }
            let mut caller: Vec<_> = (0..count)
                .map(|id| MInst::MovImm {
                    dst: r(id, width),
                    imm: u64::from(id + 13),
                })
                .collect();
            caller.push(MInst::Bl {
                symbol: callee_name.clone(),
                args: args.clone(),
                results: vec![r(100, width)],
                fp_mode: None,
                returns_twice: false,
            });
            for id in 0..count {
                caller.push(MInst::Binary {
                    op: BinOp::Add,
                    dst: r(101 + id, width),
                    lhs: r(100 + id, width),
                    rhs: r(id, width),
                    width,
                });
            }
            cases.module_entry(
                MModule {
                    globals: vec![],
                    functions: vec![
                        MFunction {
                            name: callee_name,
                            blocks: vec![MBlock {
                                id: 0,
                                args,
                                insts: callee,
                                term: MTerm::Ret {
                                    values: vec![r(100 + count, width)],
                                },
                            }],
                        },
                        MFunction {
                            name: name.clone(),
                            blocks: vec![MBlock {
                                id: 0,
                                args: vec![],
                                insts: caller,
                                term: MTerm::Ret {
                                    values: vec![r(100 + count, width)],
                                },
                            }],
                        },
                    ],
                },
                &name,
                count == 30,
            );
        }
        for value in [0, 1, u64::MAX, 1 << (width.bits() - 1)] {
            let flags = VReg::new(10, RegClass::Flags);
            for term in [
                MTerm::Cb {
                    src: r(0, width),
                    nonzero: false,
                    taken: 1,
                    untaken: 2,
                    taken_args: vec![],
                    untaken_args: vec![],
                },
                MTerm::Tb {
                    src: r(0, width),
                    bit: width.bits() - 1,
                    nonzero: true,
                    taken: 1,
                    untaken: 2,
                    taken_args: vec![],
                    untaken_args: vec![],
                },
                MTerm::BCond {
                    flags,
                    cond: Cond::Lt,
                    taken: 1,
                    untaken: 2,
                    taken_args: vec![],
                    untaken_args: vec![],
                },
            ] {
                let name = format!("probe_{}", cases.count);
                let mut insts = vec![MInst::MovImm {
                    dst: r(0, width),
                    imm: value & width.mask(),
                }];
                if matches!(term, MTerm::BCond { .. }) {
                    insts.push(MInst::CmpImm {
                        dst: flags,
                        lhs: r(0, width),
                        imm: 1,
                        width,
                    });
                }
                cases.module_entry(
                    MModule {
                        globals: vec![],
                        functions: vec![MFunction {
                            name: name.clone(),
                            blocks: vec![
                                MBlock {
                                    id: 0,
                                    args: vec![],
                                    insts,
                                    term,
                                },
                                MBlock {
                                    id: 1,
                                    args: vec![],
                                    insts: vec![MInst::MovImm {
                                        dst: r(1, width),
                                        imm: 17,
                                    }],
                                    term: MTerm::B {
                                        target: 3,
                                        args: vec![r(1, width)],
                                    },
                                },
                                MBlock {
                                    id: 2,
                                    args: vec![],
                                    insts: vec![MInst::MovImm {
                                        dst: r(2, width),
                                        imm: 91,
                                    }],
                                    term: MTerm::B {
                                        target: 3,
                                        args: vec![r(2, width)],
                                    },
                                },
                                MBlock {
                                    id: 3,
                                    args: vec![r(3, width)],
                                    insts: vec![],
                                    term: MTerm::Ret {
                                        values: vec![r(3, width)],
                                    },
                                },
                            ],
                        }],
                    },
                    &name,
                    false,
                );
            }
        }
    }
}

#[test]
fn unsupported_flag_pairs_and_clobbered_operands_are_refused() {
    let width = Width::X;
    let (dst, lhs, rhs) = (r(3, width), r(0, width), r(1, width));
    let flags = VReg::new(10, RegClass::Flags);
    for cond in [Cond::Hi, Cond::Ls] {
        for producer in [
            MInst::FlagBinary {
                op: FlagOp::Adds,
                dst: r(2, width),
                flags,
                lhs,
                rhs,
                width,
            },
            MInst::TstImm {
                dst: flags,
                lhs,
                imm: 1,
                width,
            },
        ] {
            let allocated = assigned(
                "unsupported_flags",
                width,
                &[1, 2],
                vec![producer, MInst::Cset { dst, flags, cond }],
                9,
            );
            assert!(emit_function(&allocated).unwrap_err().contains("condition"));
        }
    }
    for (op, number, input) in [(BinOp::SDiv, 0, 0), (BinOp::SDiv, 2, 3), (BinOp::Lsl, 1, 1)] {
        let mut allocated = assigned(
            "clobbered_operand",
            width,
            &[7, 2],
            vec![MInst::Binary {
                op,
                dst,
                lhs,
                rhs,
                width,
            }],
            9,
        );
        allocated.assignment.insert(input, number);
        assert!(emit_function(&allocated).unwrap_err().contains("E4020"));
    }
}

fn immediate_and_bitfield_cases(cases: &mut Cases) {
    for width in [Width::W, Width::X] {
        let (dst, lhs) = (r(3, width), r(0, width));
        for alias in [9, 6] {
            for value in [0, 1, u64::MAX, 0x8000000000000000, 0xaef96c73bc13e1f3] {
                for op in [
                    ExtOp::Sxtb,
                    ExtOp::Sxth,
                    ExtOp::Sxtw,
                    ExtOp::Uxtb,
                    ExtOp::Uxth,
                ] {
                    cases.add(
                        width,
                        &[value],
                        vec![MInst::Extend { op, dst, src: lhs }],
                        alias,
                    );
                }
                for lsb in [0, 1, width.bits() / 2, width.bits() - 1] {
                    for bits in [1, width.bits() - lsb] {
                        for signed in [false, true] {
                            cases.add(
                                width,
                                &[value],
                                vec![MInst::Bfx {
                                    signed,
                                    dst,
                                    src: lhs,
                                    lsb,
                                    bits,
                                    width,
                                }],
                                alias,
                            );
                        }
                    }
                }
                for (op, immediates) in [
                    (BinOp::Add, &[0, 1, 4095][..]),
                    (BinOp::Sub, &[1, 4095]),
                    (
                        BinOp::And,
                        &[
                            0x5555555555555555 & width.mask(),
                            0xff00ff00ff00ff00 & width.mask(),
                        ],
                    ),
                    (BinOp::Orr, &[0xffff, 0xff00ff00ff00ff00 & width.mask()]),
                    (BinOp::Eor, &[0xff00ff00ff00ff00 & width.mask()]),
                    (BinOp::Lsl, &[0, 1, u64::from(width.bits() - 1)]),
                    (BinOp::Lsr, &[0, 1, u64::from(width.bits() - 1)]),
                    (BinOp::Asr, &[0, 1, u64::from(width.bits() - 1)]),
                ] {
                    for &imm in immediates {
                        cases.add(
                            width,
                            &[value],
                            vec![MInst::BinaryImm {
                                op,
                                dst,
                                lhs,
                                imm,
                                width,
                            }],
                            alias,
                        );
                    }
                }
            }
        }
    }
}

fn multiply_and_flag_cases(cases: &mut Cases) {
    for width in [Width::W, Width::X] {
        let (dst, lhs, rhs, acc) = (r(3, width), r(0, width), r(1, width), r(2, width));
        let (flags, next) = (
            VReg::new(10, RegClass::Flags),
            VReg::new(11, RegClass::Flags),
        );
        for (a, b) in [
            (0, 1),
            (u64::MAX, 1),
            (u64::MAX, u64::MAX),
            (width.mask() >> 1, 1),
            (1 << (width.bits() - 1), 1),
            (0x12345678abcdef99, 0x876543214fedcba9),
        ] {
            for alias in [9, 6, 7, 8] {
                for inst in [
                    MInst::Madd {
                        dst,
                        n: lhs,
                        m: rhs,
                        a: acc,
                        width,
                    },
                    MInst::Msub {
                        dst,
                        n: lhs,
                        m: rhs,
                        a: acc,
                        width,
                    },
                ] {
                    cases.add(width, &[a, b, 0x8234718ef903e1ab], vec![inst], alias);
                }
                if alias == 8 {
                    continue;
                }
                for op in [FlagOp::Adds, FlagOp::Subs] {
                    let family = if op == FlagOp::Adds {
                        Family::Add
                    } else {
                        Family::Subtract
                    };
                    for cond in [
                        Cond::Eq,
                        Cond::Ne,
                        Cond::Lt,
                        Cond::Le,
                        Cond::Gt,
                        Cond::Ge,
                        Cond::Lo,
                        Cond::Hs,
                        Cond::Hi,
                        Cond::Ls,
                        Cond::Cs,
                        Cond::Cc,
                        Cond::Vs,
                        Cond::Vc,
                    ] {
                        if family.condition(cond).is_err() {
                            continue;
                        }
                        cases.add(
                            width,
                            &[a, b],
                            vec![
                                MInst::FlagBinary {
                                    op,
                                    dst: acc,
                                    flags,
                                    lhs,
                                    rhs,
                                    width,
                                },
                                MInst::Cset { dst, flags, cond },
                            ],
                            alias,
                        );
                        for carry in [
                            MInst::AddCarryFlags {
                                dst: next,
                                flags_in: flags,
                                lhs,
                                rhs,
                                width,
                            },
                            MInst::SubCarryFlags {
                                dst: next,
                                flags_in: flags,
                                lhs,
                                rhs,
                                width,
                            },
                        ] {
                            if Family::producer(&carry).unwrap().1.condition(cond).is_ok() {
                                cases.add(
                                    width,
                                    &[a, b],
                                    vec![
                                        MInst::FlagBinary {
                                            op,
                                            dst: acc,
                                            flags,
                                            lhs,
                                            rhs,
                                            width,
                                        },
                                        carry,
                                        MInst::Cset {
                                            dst,
                                            flags: next,
                                            cond,
                                        },
                                    ],
                                    alias,
                                );
                            }
                        }
                    }
                }
                if width == Width::X {
                    for op in [WideMul::Smull, WideMul::Smulh, WideMul::Umulh] {
                        let source_width = if op == WideMul::Smull {
                            Width::W
                        } else {
                            Width::X
                        };
                        cases.add(
                            width,
                            &[a, b],
                            vec![MInst::WideMultiply {
                                op,
                                dst,
                                lhs: r(0, source_width),
                                rhs: r(1, source_width),
                            }],
                            alias,
                        );
                    }
                }
            }
        }
    }
}

fn memory_cases(cases: &mut Cases) {
    let ptr = r(5, Width::X);
    for width in [Width::W, Width::X] {
        for (store, load) in [
            (StoreKind::B, LoadKind::B),
            (StoreKind::B, LoadKind::Sb),
            (StoreKind::H, LoadKind::H),
            (StoreKind::H, LoadKind::Sh),
            (StoreKind::W, LoadKind::W),
            (StoreKind::W, LoadKind::Sw),
            (StoreKind::X, LoadKind::X),
        ] {
            if width == Width::W && store == StoreKind::X {
                continue;
            }
            for value in [0, 1, u64::MAX, 0x123456789abcdef0] {
                for offset in [0, 1, 13] {
                    cases.add(
                        width,
                        &[value],
                        vec![
                            MInst::FrameSlot {
                                dst: ptr,
                                origin: 1,
                                size: 32,
                                align: 16,
                            },
                            MInst::Store {
                                align: 1,
                                src: r(0, width),
                                base: ptr,
                                offset,
                                kind: store,
                                volatile: true,
                                mask: None,
                                transport: false,
                            },
                            MInst::Load {
                                align: 1,
                                dst: r(3, width),
                                base: ptr,
                                offset,
                                kind: load,
                                volatile: true,
                                mask: None,
                                transport: false,
                            },
                        ],
                        9,
                    );
                }
            }
        }
    }
}

#[test]
fn atomic_loops_refuse_operands_in_the_accumulator() {
    use evocc_memory::{AtomicOrder, AtomicRmwOp};
    // The compare-exchange and bitwise loops write %rax.
    let (base, value, expected, old) = (
        r(0, Width::X),
        r(1, Width::W),
        r(2, Width::W),
        r(3, Width::W),
    );
    for operation in [AtomicRmwOp::CompareExchange, AtomicRmwOp::Or] {
        for input in [0, 1, 2] {
            let mut allocated = assigned(
                "atomic_operand",
                Width::W,
                &[0x2000, 1, 2],
                vec![MInst::AtomicRmw {
                    dst: old,
                    base,
                    value,
                    expected: (operation == AtomicRmwOp::CompareExchange).then_some(expected),
                    operation,
                    kind: LoadKind::W,
                    order: AtomicOrder::SeqCst,
                    volatile: false,
                }],
                9,
            );
            allocated.assignment.insert(input, 0);
            let refused = emit_function(&allocated);
            // The expected value exists only for the compare-exchange.
            if operation == AtomicRmwOp::Or && input == 2 {
                assert!(refused.is_ok(), "{refused:?}");
            } else {
                assert!(
                    refused.unwrap_err().contains("E4020"),
                    "{operation:?} {input}"
                );
            }
        }
    }
}
