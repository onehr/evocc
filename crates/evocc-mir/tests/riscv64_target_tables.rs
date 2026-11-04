//! The RISC-V64 target tables bind their generated modules, and those modules
//! state the register, ABI, expansion and encoding facts of the RISC-V design
//! (`docs/design/riscv64-linux.md`, Sections 3.3, 4.3 and 4.8).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use evocc_mir::generic::abi::ArgumentCursor;
use evocc_mir::isa::aarch64::insts::{INST_FAMILIES, TERM_FAMILIES};
use evocc_mir::isa::riscv64::expansions::{
    self, inst_expansion, term_expansion, Admission, Exit, FlagsEffect,
};
use evocc_mir::isa::riscv64::{abi, encodings, regfile};
use evocc_mir::{
    inst_uses, writes_flags, BinOp, CarryOp, Cond, FlagOp, MInst, MTerm, RegClass, VReg, Width,
};
use evocc_proof::sha256_hex;

const REGFILE: &str = include_str!("../../../targets/riscv64/regfile");
const ABI: &str = include_str!("../../../targets/riscv64/abi-linux");
const EXPANSIONS: &str = include_str!("../../../targets/riscv64/expansions");
const ENCODINGS: &str = include_str!("../../../targets/riscv64/encodings");

/// The forms M1 expands: the b cells of design Section 4.8, the integer
/// `Load` and `Store` that the M1 scope adds, and the `vec.extract` of M6b.
const B_INSTRUCTIONS: [&str; 29] = [
    "Mov",
    "MovImm",
    "Load",
    "Store",
    "Binary",
    "BinaryImm",
    "FlagBinary",
    "WideMultiply",
    "Msub",
    "Madd",
    "CarryBinary",
    "AddCarryFlags",
    "SubCarryFlags",
    "TstImm",
    "Unary",
    "Extend",
    "Bfx",
    "Cmp",
    "CmpImm",
    "Cset",
    "Csel",
    "Bl",
    "Blr",
    "SpillStore",
    "SpillReload",
    "IncomingArg",
    "OutgoingArg",
    "FrameSlot",
    "Vector",
];
const B_TERMINATORS: [&str; 6] = ["B", "BCond", "Cb", "Tb", "Ret", "Brk"];

/// The forms M2 adds: the c cells of design Section 4.8 for integer code.
/// `Asm` is admitted for barriers only; the others are expanded whole.
const C_INSTRUCTIONS: [&str; 12] = [
    "Atomic",
    "AtomicRmw",
    "Adrp",
    "AddPageOff",
    "Adr",
    "Ldp",
    "Stp",
    "MemCopy",
    "StackAlloc",
    "StackRelease",
    "FrameAddress",
    "Asm",
];
const C_TERMINATORS: [&str; 2] = ["Indirect", "AsmGoto"];

/// The forms M3 adds: the d cells that are new forms. The d cells of the
/// moves, accesses, spills, calls and returns widen forms that M1 admitted.
const D_INSTRUCTIONS: [&str; 3] = ["Floating", "FpEnvCheck", "VaSaveArea"];
const D_TERMINATORS: [&str; 0] = [];

/// The forms that may carry a scalar floating-point register.
const FLOATING_INSTRUCTIONS: [&str; 10] = [
    "Floating",
    "Asm",
    "Mov",
    "MovImm",
    "Load",
    "Store",
    "Bl",
    "Blr",
    "SpillStore",
    "SpillReload",
];
const FLOATING_TERMINATORS: [&str; 7] = ["Indirect", "B", "BCond", "Cb", "Tb", "Ret", "AsmGoto"];

fn stated_digest(description: &str, version: &str) -> String {
    assert!(description.starts_with(&format!("version {version}\ntarget riscv64\nsha256 ")));
    assert!(description.ends_with('\n') && !description.contains('\r'));
    let digests: Vec<_> = description
        .lines()
        .filter_map(|line| line.strip_prefix("sha256 "))
        .collect();
    assert_eq!(digests.len(), 1);
    let payload: String = description
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("sha256 "))
        .collect();
    assert_eq!(digests[0], sha256_hex(payload.as_bytes()));
    digests[0].to_owned()
}

fn names(numbers: &[u8]) -> Vec<String> {
    numbers
        .iter()
        .map(|&number| {
            if regfile::GPR_BANK.contains(number) {
                regfile::GPR64_VIEW.spell(number)
            } else {
                regfile::SIMD64_VIEW.spell(number)
            }
        })
        .collect()
}

fn spelled(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn the_tables_bind_their_generated_modules() {
    assert_eq!(
        stated_digest(REGFILE, "regfile.v1"),
        regfile::DESCRIPTION_DIGEST
    );
    assert_eq!(stated_digest(ABI, "abi.v1"), abi::LINUX_DIGEST);
    assert_eq!(
        stated_digest(EXPANSIONS, "expansions.v1"),
        expansions::DIGEST
    );
    assert_eq!(stated_digest(ENCODINGS, "encodings.v1"), encodings::DIGEST);
    assert!(ABI
        .lines()
        .any(|line| line == format!("regfile {}", regfile::DESCRIPTION_DIGEST)));
}

#[test]
fn the_register_file_reserves_the_registers_of_design_section_4_3() {
    assert_eq!(
        names(&regfile::GPR_ALLOCATABLE),
        spelled(&[
            "a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "t4", "t5", "t6", "s1", "s2", "s3",
            "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11"
        ])
    );
    assert_eq!(
        names(&regfile::CALLEE_SAVED),
        spelled(&["s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11"])
    );
    assert_eq!(
        names(&regfile::RESERVED),
        spelled(&["zero", "ra", "sp", "gp", "tp", "t0", "t1", "t2", "s0", "t3", "ft10", "ft11"])
    );
    for (role, name) in [
        (regfile::SCRATCH, "t3"),
        (regfile::SCRATCH_UNIT, "t0"),
        (regfile::SCRATCH_WORK, "t1"),
        (regfile::FLAGS_REGISTER, "t2"),
        (regfile::TRAP_REASON, "t0"),
        (regfile::FRAME_POINTER, "s0"),
        (regfile::LINK_REGISTER, "ra"),
        (regfile::STACK_POINTER, "sp"),
        (regfile::GLOBAL_POINTER, "gp"),
        (regfile::THREAD_POINTER, "tp"),
        (regfile::ZERO, "zero"),
        (regfile::SIMD_SCRATCH, "ft11"),
        (regfile::SIMD_SCRATCH_UNIT, "ft10"),
    ] {
        assert!(regfile::RESERVED.contains(&role), "{name} is allocatable");
        assert_eq!(names(&[role]), [name]);
    }
    // One register file spells both widths; FLEN=64 admits no 128-bit view.
    assert_eq!(regfile::GPR32_VIEW.spell(10), "a0");
    assert_eq!(regfile::GPR64_VIEW.spell(31), "t6");
    assert_eq!(regfile::SIMD32_VIEW.spell(74), "fa0");
    assert_eq!(regfile::SIMD64_VIEW.spell(95), "ft11");
    assert_eq!(
        names(&regfile::SIMD_CALLEE_SAVED),
        spelled(&[
            "fs0", "fs1", "fs2", "fs3", "fs4", "fs5", "fs6", "fs7", "fs8", "fs9", "fs10", "fs11"
        ])
    );
    // M3 keeps a floating-point value across a call in a callee-saved register.
    assert_eq!(regfile::SIMD_ACROSS_CALL, regfile::SIMD_CALLEE_SAVED);
    assert!(regfile::SIMD_LOW64_PRESERVED.is_empty());
    // An `asm` operand can be bound to the registers that allocation assigns
    // and to `ra`, which every prologue saves (EvoIR 3.11, M6a).
    assert_eq!(
        names(&regfile::FIXED_ASM_GPR),
        spelled(&[
            "a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "t4", "t5", "t6", "s1", "s2", "s3",
            "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11", "ra"
        ])
    );
    // A floating-point operand (the letter `f`) can be bound to every register
    // that allocation assigns: all but `ft10` and `ft11`, the scratch.
    assert_eq!(
        names(&regfile::FIXED_ASM_SIMD),
        spelled(&[
            "fa0", "fa1", "fa2", "fa3", "fa4", "fa5", "fa6", "fa7", "ft0", "ft1", "ft2", "ft3",
            "ft4", "ft5", "ft6", "ft7", "ft8", "ft9", "fs0", "fs1", "fs2", "fs3", "fs4", "fs5",
            "fs6", "fs7", "fs8", "fs9", "fs10", "fs11"
        ])
    );
    assert_eq!(
        regfile::FIXED_ASM.len(),
        regfile::FIXED_ASM_GPR.len() + regfile::FIXED_ASM_SIMD.len()
    );
}

/// The register names of EvoIR (hand-written, like those of x86-64) spell the
/// register file: an ABI name stands for its number, a numeric spelling
/// stands for the ABI name of its register, and a binding exists for the
/// fixed registers of the table and for no other.
#[test]
fn the_names_of_evoir_spell_the_register_file_of_riscv64() {
    use evocc_evoir::{
        assembly_clobber, assembly_register_binding, assembly_riscv64_name,
        assembly_riscv64_register,
    };
    for number in 0..32_u8 {
        let general = regfile::GPR64_VIEW.names[usize::from(number)];
        let floating = regfile::SIMD64_VIEW.names[usize::from(number)];
        assert_eq!(assembly_riscv64_name(general), Some(general));
        assert_eq!(assembly_riscv64_name(&format!("x{number}")), Some(general));
        assert_eq!(assembly_riscv64_name(floating), Some(floating));
        assert_eq!(assembly_riscv64_name(&format!("f{number}")), Some(floating));
        // `sp` is the one register that no clobber names.
        assert_eq!(
            assembly_riscv64_register(general),
            (number != regfile::STACK_POINTER).then_some(number),
            "{general}"
        );
        assert_eq!(
            assembly_riscv64_register(floating),
            Some(64 + number),
            "{floating}"
        );
        let constraint = format!("r@{general}");
        let binding = assembly_register_binding(&constraint);
        assert_eq!(
            binding.is_ok(),
            regfile::FIXED_ASM.contains(&number),
            "{general}"
        );
        if let Ok(bound) = binding {
            assert_eq!(bound, ("r", Some(number)));
        }
        // A floating-point register is bound by the letter `f` (EvoIR `w`), and
        // by no general letter.
        let float_constraint = format!("w@{floating}");
        let float_binding = assembly_register_binding(&float_constraint);
        assert_eq!(
            float_binding.is_ok(),
            regfile::FIXED_ASM_SIMD.contains(&(64 + number)),
            "{floating}"
        );
        if let Ok(bound) = float_binding {
            assert_eq!(bound, ("w", Some(64 + number)));
        }
        assert!(
            assembly_register_binding(&format!("r@{floating}")).is_err(),
            "{floating}"
        );
        assert_eq!(
            assembly_clobber(general),
            number != regfile::STACK_POINTER,
            "{general}"
        );
        assert!(assembly_clobber(floating), "{floating}");
    }
    for name in [
        "fp", "x32", "f32", "x00", "x+1", "w10", "d0", "q0", "xzr", "s12", "a8",
    ] {
        assert_eq!(assembly_riscv64_name(name), None, "{name}");
    }
}

#[test]
fn the_lp64d_abi_places_integer_pieces_as_design_section_3_3_measures() {
    let facts = abi::LINUX;
    assert_eq!(facts.name, "linux");
    assert_eq!(
        names(facts.argument_banks[0].0),
        spelled(&["a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7"])
    );
    assert_eq!(
        names(facts.argument_banks[1].0),
        spelled(&["fa0", "fa1", "fa2", "fa3", "fa4", "fa5", "fa6", "fa7"])
    );
    // C results need a0/a1 or fa0/fa1. A compiler-internal function with
    // more values returns them in a2 to a7, where no C signature reaches.
    assert_eq!(
        names(facts.result_banks[0].0),
        spelled(&["a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7"])
    );
    assert_eq!(names(facts.result_banks[1].0), spelled(&["fa0", "fa1"]));
    // The hidden result pointer consumes a0, so no register is dedicated to
    // it.
    assert_eq!(facts.indirect_result, None);
    assert_eq!(facts.result_overflow, None);
    assert!(facts.stack_arguments);
    assert_eq!(
        (facts.stack_slot_bytes, facts.stack_alignment_bytes),
        (8, 16)
    );
    let callee_saved: Vec<u8> = regfile::CALLEE_SAVED
        .iter()
        .chain(&regfile::SIMD_CALLEE_SAVED)
        .copied()
        .collect();
    assert_eq!(facts.callee_saved, callee_saved);
    assert_eq!(facts.call_clobbers, regfile::CALL_CLOBBERS);
    assert!(facts.partially_preserved.is_empty());
    // s0 is the canonical frame address: incoming slot i is at s0 + 8 * i.
    assert_eq!(facts.incoming_argument_offset(0), 0);
    assert_eq!(facts.incoming_argument_offset(3), 24);
    assert_eq!(facts.outgoing_area_bytes(1), 16);
    // The shared frame reserves no save area: a variadic callee saves its
    // integer registers directly below the incoming stack arguments.
    assert_eq!(facts.variadic_save_bytes, [0, 0]);
    // Seven integer arguments, then a two-word value: its first word goes in
    // a7, its second and the next argument in stack slots 0 and 1.
    let mut cursor = ArgumentCursor::new(facts.argument_banks);
    for register in 10..17 {
        assert_eq!(cursor.place(0, 1), Ok(register));
    }
    assert_eq!(cursor.place(0, 1), Ok(17));
    assert_eq!(cursor.place(0, 1), Err(0));
    assert_eq!(cursor.place(0, 1), Err(1));
}

fn gpr(id: u32) -> VReg {
    VReg::new(id, RegClass::Gpr64)
}

fn flags(id: u32) -> VReg {
    VReg::new(id, RegClass::Flags)
}

/// One instance of each flag producer and consumer, and of forms beside them.
fn samples() -> Vec<MInst> {
    vec![
        MInst::Mov {
            dst: gpr(1),
            src: gpr(2),
        },
        MInst::Binary {
            op: BinOp::SDiv,
            dst: gpr(1),
            lhs: gpr(2),
            rhs: gpr(3),
            width: Width::X,
        },
        MInst::FlagBinary {
            op: FlagOp::Subs,
            dst: gpr(1),
            flags: flags(4),
            lhs: gpr(2),
            rhs: gpr(3),
            width: Width::W,
        },
        MInst::CarryBinary {
            op: CarryOp::Sbc,
            dst: gpr(1),
            flags: flags(4),
            lhs: gpr(2),
            rhs: gpr(3),
            width: Width::X,
        },
        MInst::AddCarryFlags {
            dst: flags(5),
            flags_in: flags(4),
            lhs: gpr(2),
            rhs: gpr(3),
            width: Width::X,
        },
        MInst::SubCarryFlags {
            dst: flags(5),
            flags_in: flags(4),
            lhs: gpr(2),
            rhs: gpr(3),
            width: Width::W,
        },
        MInst::TstImm {
            dst: flags(4),
            lhs: gpr(2),
            imm: 64,
            width: Width::X,
        },
        MInst::Cmp {
            dst: flags(4),
            lhs: gpr(2),
            rhs: gpr(3),
            width: Width::X,
        },
        MInst::CmpImm {
            dst: flags(4),
            lhs: gpr(2),
            imm: 4095,
            width: Width::W,
        },
        MInst::Cset {
            dst: gpr(1),
            flags: flags(4),
            cond: Cond::Hi,
        },
        MInst::Csel {
            dst: gpr(1),
            flags: flags(4),
            lhs: gpr(2),
            rhs: gpr(3),
            cond: Cond::Le,
            width: Width::X,
        },
        MInst::Bl {
            symbol: "callee".into(),
            args: vec![gpr(2)],
            results: vec![gpr(1)],
            fp_mode: None,
            returns_twice: false,
        },
        MInst::SpillStore {
            src: gpr(2),
            slot: 3,
        },
        MInst::SpillReload {
            dst: gpr(1),
            slot: 3,
        },
        MInst::FrameSlot {
            dst: gpr(1),
            origin: 0,
            size: 8,
            align: 8,
        },
        MInst::IndirectResult,
    ]
}

#[test]
fn every_machine_form_has_one_expansion_row_in_shared_order() {
    let families =
        |rows: &[expansions::Expansion]| rows.iter().map(|row| row.family).collect::<Vec<_>>();
    assert_eq!(families(expansions::INST_EXPANSIONS), INST_FAMILIES);
    assert_eq!(families(expansions::TERM_EXPANSIONS), TERM_FAMILIES);
    for (inst, family) in samples().iter().zip([
        "Mov",
        "Binary",
        "FlagBinary",
        "CarryBinary",
        "AddCarryFlags",
        "SubCarryFlags",
        "TstImm",
        "Cmp",
        "CmpImm",
        "Cset",
        "Csel",
        "Bl",
        "SpillStore",
        "SpillReload",
        "FrameSlot",
        "IndirectResult",
    ]) {
        assert_eq!(inst_expansion(inst).family, family);
    }
    let edge = |target| (target, Vec::new());
    for (term, family) in [
        (
            MTerm::B {
                target: 1,
                args: Vec::new(),
            },
            "B",
        ),
        (
            MTerm::BCond {
                flags: flags(4),
                cond: Cond::Ge,
                taken: 1,
                taken_args: Vec::new(),
                untaken: 2,
                untaken_args: Vec::new(),
            },
            "BCond",
        ),
        (
            MTerm::Ret {
                values: vec![gpr(1)],
            },
            "Ret",
        ),
        (MTerm::Brk { imm: 3004 }, "Brk"),
        (
            MTerm::Indirect {
                target: gpr(1),
                edges: vec![edge(1)],
            },
            "Indirect",
        ),
    ] {
        assert_eq!(term_expansion(&term).family, family);
    }
}

#[test]
fn m3_admits_exactly_the_forms_of_its_scope() {
    for (rows, b_cells, c_cells, d_cells, floating) in [
        (
            expansions::INST_EXPANSIONS,
            &B_INSTRUCTIONS[..],
            &C_INSTRUCTIONS[..],
            &D_INSTRUCTIONS[..],
            &FLOATING_INSTRUCTIONS[..],
        ),
        (
            expansions::TERM_EXPANSIONS,
            &B_TERMINATORS[..],
            &C_TERMINATORS[..],
            &D_TERMINATORS[..],
            &FLOATING_TERMINATORS[..],
        ),
    ] {
        let forms = |cells: &[&'static str]| cells.iter().copied().collect::<BTreeSet<&str>>();
        let admitted: BTreeSet<&str> = rows
            .iter()
            .filter(|row| row.admission != Admission::Refused)
            .map(|row| row.family)
            .collect();
        let carrying: BTreeSet<&str> = rows
            .iter()
            .filter(|row| row.admission == Admission::Floating)
            .map(|row| row.family)
            .collect();
        assert_eq!(carrying, forms(floating));
        let planned = |exit: Exit| -> BTreeSet<&str> {
            rows.iter()
                .filter(|row| row.exits.contains(&exit))
                .map(|row| row.family)
                .collect()
        };
        assert_eq!(planned(Exit::M1), forms(b_cells));
        // Every b, c and d form is admitted, and nothing else.
        assert_eq!(
            admitted,
            &(&forms(b_cells) | &forms(c_cells)) | &forms(d_cells)
        );
        for (cells, exit) in [(c_cells, Exit::M2), (d_cells, Exit::M3)] {
            for family in forms(cells) {
                let row = rows.iter().find(|row| row.family == family).unwrap();
                assert!(row.exits.contains(&exit), "{family}");
            }
        }
    }
    let outside: BTreeSet<&str> = expansions::INST_EXPANSIONS
        .iter()
        .chain(expansions::TERM_EXPANSIONS)
        .filter(|row| row.exits == [Exit::Outside])
        .map(|row| {
            assert_eq!(row.admission, Admission::Refused);
            row.family
        })
        .collect();
    // The last three are the x86-64 forms that place a record on the stack.
    let with_x86_64 = |forms: &[&'static str]| -> BTreeSet<&'static str> {
        let stack = ["ArgPlacement", "IncomingAddress", "OutgoingCopy"];
        forms.iter().copied().chain(stack).collect()
    };
    assert_eq!(outside, with_x86_64(&["Aes"]));
    // What is not yet implemented stays refused by name.
    let refused: BTreeSet<&str> = expansions::INST_EXPANSIONS
        .iter()
        .filter(|row| row.admission == Admission::Refused)
        .map(|row| row.family)
        .collect();
    assert_eq!(refused, with_x86_64(&["Aes", "IndirectResult"]));
    assert_eq!((expansions::MARCH, expansions::MABI), ("rv64gc", "lp64d"));
    assert_eq!(expansions::EMITTED_EXTENSIONS, ["i", "m", "a", "f", "d"]);
}

#[test]
fn no_expansion_writes_the_cycle_scratch_the_flags_register_or_an_allocatable_register() {
    for row in expansions::INST_EXPANSIONS
        .iter()
        .chain(expansions::TERM_EXPANSIONS)
    {
        for register in row.scratch {
            assert!(regfile::RESERVED.contains(register), "{}", row.family);
            assert!(
                ![
                    regfile::SCRATCH,
                    regfile::SIMD_SCRATCH,
                    regfile::FLAGS_REGISTER
                ]
                .contains(register),
                "{} writes {}",
                row.family,
                names(&[*register])[0]
            );
        }
        if row.admission == Admission::Refused {
            assert!(row.scratch.is_empty(), "{}", row.family);
        }
    }
    // Spill and stack-argument accesses can sit between a flags producer and
    // its consumer, so they leave the software flags alone.
    for family in ["SpillStore", "SpillReload", "IncomingArg", "OutgoingArg"] {
        let row = expansions::INST_EXPANSIONS
            .iter()
            .find(|row| row.family == family)
            .unwrap();
        assert_eq!(row.flags, FlagsEffect::None);
    }
}

#[test]
fn flag_effects_agree_with_the_shared_instruction_facts() {
    for inst in samples() {
        let row = inst_expansion(&inst);
        assert_eq!(
            writes_flags(&inst),
            matches!(row.flags, FlagsEffect::Define | FlagsEffect::Update),
            "{}",
            row.family
        );
        assert_eq!(
            inst_uses(&inst)
                .iter()
                .any(|reg| reg.class == RegClass::Flags),
            matches!(row.flags, FlagsEffect::Use | FlagsEffect::Update),
            "{}",
            row.family
        );
    }
    let branch = MTerm::BCond {
        flags: flags(4),
        cond: Cond::Vs,
        taken: 1,
        taken_args: Vec::new(),
        untaken: 2,
        untaken_args: Vec::new(),
    };
    assert_eq!(term_expansion(&branch).flags, FlagsEffect::Use);
}

#[test]
fn encodings_have_the_rv64_immediate_and_displacement_ranges() {
    assert!(encodings::immediate(-2048) && encodings::immediate(2047));
    assert!(!encodings::immediate(-2049) && !encodings::immediate(2048));
    // Conditional branches reach -4096..=4094 bytes and JAL one MiB.
    for (offset, branch, jump) in [
        (-4096, true, true),
        (4094, true, true),
        (4096, false, true),
        (3, false, false),
        (-(1 << 20), false, true),
        ((1 << 20) - 2, false, true),
        (1 << 20, false, false),
    ] {
        assert_eq!(encodings::branch_offset(offset), branch, "{offset}");
        assert_eq!(encodings::jump_offset(offset), jump, "{offset}");
    }
    assert!(encodings::shift_amount(31, Width::W) && !encodings::shift_amount(32, Width::W));
    assert!(encodings::shift_amount(63, Width::X) && !encodings::shift_amount(64, Width::X));
    assert_eq!(encodings::INSTRUCTION_SIZE, 4);
    // An auipc/lui upper part with a 12-bit signed low part reaches
    // -2^31-2048..=2^31-2049.
    for value in [
        0_i64,
        2047,
        2048,
        -2048,
        -2049,
        0x7fff_f7ff,
        -0x8000_0800,
        0x1234_5678,
    ] {
        let (upper, low) = encodings::split_upper(value).expect("in reach");
        assert!(upper <= encodings::UPPER_MAX && encodings::immediate(low));
        let high = i64::from(((upper << encodings::UPPER_SHIFT) as u32) as i32);
        assert_eq!(high + low, value);
    }
    assert_eq!(encodings::split_upper(0x7fff_f800), None);
    assert_eq!(encodings::split_upper(-0x8000_0801), None);
}

fn sources(directory: &Path) -> Vec<(PathBuf, String)> {
    let mut pending = vec![directory.to_path_buf()];
    let mut found = Vec::new();
    while let Some(path) = pending.pop() {
        if path.is_dir() {
            pending.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push((path.clone(), std::fs::read_to_string(&path).unwrap()));
        }
    }
    found
}

fn constants(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let rest = line
                .strip_prefix("pub const ")
                .or_else(|| line.strip_prefix("const "))?;
            let (name, _) = rest.split_once(':')?;
            let name = name.trim();
            (name != "DIGEST" && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
                .then(|| name.to_owned())
        })
        .collect()
}

fn generated_for_another_target(text: &str) -> bool {
    const GENERATED: &str = "// Generated by tools/generate-target.py from targets/";
    text.starts_with(GENERATED) && !text.starts_with(&format!("{GENERATED}riscv64/"))
}

#[test]
fn the_riscv64_encoding_and_expansion_tables_have_one_owner() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let all = sources(&root);
    for file in ["encodings.rs", "expansions.rs"] {
        let owner = root.join("isa/riscv64").join(file);
        let text = std::fs::read_to_string(&owner).unwrap();
        assert!(text.starts_with("// Generated by tools/generate-target.py from targets/riscv64/"));
        let names = constants(&text);
        assert!(!names.is_empty());
        for (path, contents) in &all {
            // A table that another target generated owns its own constants,
            // and two targets can give a field the same name.
            if path != &owner && !generated_for_another_target(contents) {
                let declared = constants(contents);
                let copies: Vec<_> = names.intersection(&declared).collect();
                assert!(copies.is_empty(), "{} copies {copies:?}", path.display());
            }
        }
    }
}
