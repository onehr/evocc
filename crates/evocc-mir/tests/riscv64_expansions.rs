//! Each M1 expansion against the EvoMIR interpreter under QEMU
//! (`docs/design/riscv64-linux.md`, Section 5.4): widths 32 and 64, operand
//! aliases, immediates at the encoding limits, carry and signed-overflow
//! boundaries, zero divisors, MIN/-1, shift counts 0/N-1/N/2N, bit fields at
//! both ends, `clz(0)`, every condition of every flags producer, spills and
//! large frames around flags chains, and loads and stores of every width at
//! the bounds of their object.
//!
//! A probe is a few instructions on a register assignment that the test
//! chooses, which is how an alias is forced. The interpreter runs the same
//! instructions before allocation; the C driver compares the native results
//! with its values. GNU as and the LLVM assembler both build the unit.

#[path = "support/riscv64_lane.rs"]
mod lane;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use evocc_mir::isa::riscv64::emit::emit_module;
use evocc_mir::{
    interp::interpret_module_with_target, Allocated, BinOp, CarryOp, Cond, ExtOp, FlagOp, LoadKind,
    MBlock, MFunction, MInst, MModule, MTerm, MirLimits, MirValue, RegClass, StoreKind, UnaryOp,
    VReg, WideMul, Width,
};

const A0: u8 = 10;
const A3: u8 = 13;
const A4: u8 = 14;
const A5: u8 = 15;
const A6: u8 = 16;
const A7: u8 = 17;
const T4: u8 = 29;
const T5: u8 = 30;
const T6: u8 = 31;

/// The operand values every probe runs on: 0, 1 and 2, the shift counts
/// N-1, N and 2N of both widths, both signed and unsigned limits of both
/// widths, a value just past 32 bits and one whose upper half is noise.
const VALUES: [u64; 16] = [
    0,
    1,
    2,
    31,
    32,
    63,
    64,
    0x7fff_ffff,
    0x8000_0000,
    0xffff_ffff,
    0x1_0000_0000,
    0x7fff_ffff_ffff_ffff,
    0x8000_0000_0000_0000,
    u64::MAX,
    0xdead_beef_8000_0001,
    0x0123_4567_89ab_cdef,
];

/// The inputs a probe takes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    None,
    One,
    Two,
    /// Two values and a carry, 0 or 1.
    Carry,
}

impl Shape {
    fn inputs(self) -> Vec<[u64; 3]> {
        match self {
            Self::None => vec![[0, 0, 0]],
            Self::One => VALUES.iter().map(|a| [*a, 0, 0]).collect(),
            Self::Two => VALUES
                .iter()
                .flat_map(|a| VALUES.iter().map(|b| [*a, *b, 0]))
                .collect(),
            Self::Carry => VALUES
                .iter()
                .flat_map(|a| VALUES.iter().flat_map(|b| [[*a, *b, 0], [*a, *b, 1]]))
                .collect(),
        }
    }

    const fn code(self) -> u8 {
        match self {
            Self::None => 0,
            Self::One => 1,
            Self::Two => 2,
            Self::Carry => 3,
        }
    }
}

struct Probe {
    name: String,
    shape: Shape,
    /// The function the interpreter runs; its arguments are `%v0` to `%v2`.
    source: MFunction,
    /// The function emission runs, after allocation.
    allocated: Allocated,
}

/// One single-block probe being built.
struct Builder {
    next: u32,
    insts: Vec<MInst>,
    emitted: Vec<MInst>,
    assignment: BTreeMap<u32, u8>,
    frame_slots: u32,
}

fn param(index: u32) -> VReg {
    VReg::new(index, RegClass::Gpr64)
}

fn class(width: Width) -> RegClass {
    width.class()
}

impl Builder {
    fn new() -> Self {
        Self {
            next: 3,
            insts: Vec::new(),
            emitted: Vec::new(),
            assignment: BTreeMap::from([(0, A0), (1, A0 + 1), (2, A0 + 2)]),
            frame_slots: 0,
        }
    }

    fn reg(&mut self, class: RegClass, number: u8) -> VReg {
        let reg = VReg::new(self.next, class);
        self.next += 1;
        if class != RegClass::Flags {
            self.assignment.insert(reg.id, number);
        }
        reg
    }

    fn flags(&mut self) -> VReg {
        self.reg(RegClass::Flags, 0)
    }

    fn push(&mut self, inst: MInst) {
        self.insts.push(inst.clone());
        self.emitted.push(inst);
    }

    /// An instruction that only allocation adds, such as a spill.
    fn allocation_only(&mut self, inst: MInst) {
        self.emitted.push(inst);
    }

    /// Argument `index` moved into a register of `class`.
    fn operand(&mut self, index: u32, class: RegClass, number: u8) -> VReg {
        let reg = self.reg(class, number);
        self.push(MInst::Mov {
            dst: reg,
            src: param(index),
        });
        reg
    }

    fn finish(mut self, name: String, shape: Shape, value: VReg) -> Probe {
        let result = self.reg(RegClass::Gpr64, A0);
        self.push(MInst::Mov {
            dst: result,
            src: value,
        });
        let term = MTerm::Ret {
            values: vec![result],
        };
        let source = MBlock {
            id: 0,
            args: vec![param(0), param(1), param(2)],
            insts: self.insts,
            term: term.clone(),
        };
        let allocated = MBlock {
            id: 0,
            args: Vec::new(),
            insts: self.emitted,
            term,
        };
        probe(
            name,
            shape,
            vec![source],
            vec![allocated],
            self.assignment,
            self.frame_slots,
        )
    }
}

fn probe(
    name: String,
    shape: Shape,
    source: Vec<MBlock>,
    allocated: Vec<MBlock>,
    assignment: BTreeMap<u32, u8>,
    frame_slots: u32,
) -> Probe {
    let source = MFunction {
        name: name.clone(),
        blocks: source,
    };
    let allocated = Allocated {
        input: source.clone(),
        name: name.clone(),
        blocks: allocated,
        assignment,
        spilled: 0,
        frame_slots,
        used_callee_saved: Vec::new(),
        parameters: 3,
        outgoing: 0,
        indirect_result: false,
        internal: false,
    };
    Probe {
        name,
        shape,
        source,
        allocated,
    }
}

/// The registers of a three-operand form: destination, left, right.
const ALIASES: [(&str, [u8; 3]); 5] = [
    ("distinct", [T4, T5, T6]),
    ("d=a", [T5, T5, T6]),
    ("d=b", [T6, T5, T6]),
    ("a=b", [T4, T5, T5]),
    ("d=a=b", [T5, T5, T5]),
];

/// The operands of a two-input form under one alias pattern.
fn operands(builder: &mut Builder, class: RegClass, [_, a, b]: [u8; 3]) -> (VReg, VReg) {
    let left = builder.operand(0, class, a);
    let right = if a == b {
        left
    } else {
        builder.operand(1, class, b)
    };
    (left, right)
}

fn shape_of([_, a, b]: [u8; 3]) -> Shape {
    if a == b {
        Shape::One
    } else {
        Shape::Two
    }
}

const BINARY: [BinOp; 11] = [
    BinOp::Add,
    BinOp::Sub,
    BinOp::Mul,
    BinOp::SDiv,
    BinOp::UDiv,
    BinOp::And,
    BinOp::Orr,
    BinOp::Eor,
    BinOp::Lsl,
    BinOp::Lsr,
    BinOp::Asr,
];

fn binary_probes(probes: &mut Vec<Probe>) {
    for op in BINARY {
        for width in [Width::W, Width::X] {
            for (alias, registers) in ALIASES {
                let mut builder = Builder::new();
                let (lhs, rhs) = operands(&mut builder, class(width), registers);
                let dst = builder.reg(class(width), registers[0]);
                builder.push(MInst::Binary {
                    op,
                    dst,
                    lhs,
                    rhs,
                    width,
                });
                let name = format!("{}.{} {alias}", op.mnemonic(), width.mnemonic());
                probes.push(builder.finish(name, shape_of(registers), dst));
            }
        }
    }
}

/// Immediates at the limits of the 12-bit field, of 32 and of 64 bits, and
/// shift counts 0, N-1, N and 2N.
const IMMEDIATES: [u64; 15] = [
    0,
    1,
    31,
    32,
    63,
    64,
    2047,
    2048,
    0xffff_ffff_ffff_f800,
    0xffff_ffff_ffff_f7ff,
    0x7fff_ffff,
    0x8000_0000,
    0xffff_ffff,
    0xffff_f800,
    0x8000_0000_0000_0000,
];

fn binary_immediate_probes(probes: &mut Vec<Probe>) {
    for op in BINARY {
        for width in [Width::W, Width::X] {
            for imm in IMMEDIATES {
                for (alias, registers) in [("distinct", [T4, T5]), ("d=a", [T5, T5])] {
                    let mut builder = Builder::new();
                    let lhs = builder.operand(0, class(width), registers[1]);
                    let dst = builder.reg(class(width), registers[0]);
                    builder.push(MInst::BinaryImm {
                        op,
                        dst,
                        lhs,
                        imm,
                        width,
                    });
                    let name = format!("{}.{} #{imm:#x} {alias}", op.mnemonic(), width.mnemonic());
                    probes.push(builder.finish(name, Shape::One, dst));
                }
            }
        }
    }
}

const CONDITIONS: [Cond; 14] = [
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

/// One flags producer, built on a fresh builder: its flags register and the
/// shape of its inputs.
type Producer = fn(&mut Builder, Width) -> (VReg, Shape);
type BuildProducer = Box<dyn Fn(&mut Builder, Width) -> (VReg, Shape)>;

fn compare(builder: &mut Builder, width: Width) -> (VReg, Shape) {
    let (lhs, rhs) = operands(builder, class(width), [0, T5, T6]);
    let dst = builder.flags();
    builder.push(MInst::Cmp {
        dst,
        lhs,
        rhs,
        width,
    });
    (dst, Shape::Two)
}

fn flag_binary(op: FlagOp) -> impl Fn(&mut Builder, Width) -> (VReg, Shape) {
    move |builder, width| {
        let (lhs, rhs) = operands(builder, class(width), [0, T5, T6]);
        let flags = builder.flags();
        let dst = builder.reg(class(width), T4);
        builder.push(MInst::FlagBinary {
            op,
            dst,
            flags,
            lhs,
            rhs,
            width,
        });
        (flags, Shape::Two)
    }
}

/// The carry of `%v2 != 0`, then the carry chain on the other two values.
fn carry_chain(subtract: bool) -> impl Fn(&mut Builder, Width) -> (VReg, Shape) {
    move |builder, width| {
        let carry = builder.operand(2, RegClass::Gpr64, A4);
        let (lhs, rhs) = operands(builder, class(width), [0, T5, T6]);
        let flags_in = builder.flags();
        builder.push(MInst::CmpImm {
            dst: flags_in,
            lhs: carry,
            imm: 1,
            width: Width::X,
        });
        let dst = builder.flags();
        builder.push(if subtract {
            MInst::SubCarryFlags {
                dst,
                flags_in,
                lhs,
                rhs,
                width,
            }
        } else {
            MInst::AddCarryFlags {
                dst,
                flags_in,
                lhs,
                rhs,
                width,
            }
        });
        (dst, Shape::Carry)
    }
}

fn compare_immediate(imm: u64) -> impl Fn(&mut Builder, Width) -> (VReg, Shape) {
    move |builder, width| {
        let lhs = builder.operand(0, class(width), T5);
        let dst = builder.flags();
        builder.push(MInst::CmpImm {
            dst,
            lhs,
            imm,
            width,
        });
        (dst, Shape::One)
    }
}

fn test_immediate(imm: u64) -> impl Fn(&mut Builder, Width) -> (VReg, Shape) {
    move |builder, width| {
        let lhs = builder.operand(0, class(width), T5);
        let dst = builder.flags();
        builder.push(MInst::TstImm {
            dst,
            lhs,
            imm,
            width,
        });
        (dst, Shape::One)
    }
}

/// Every flags producer, by name.
fn producers() -> Vec<(String, BuildProducer)> {
    let mut list: Vec<(String, BuildProducer)> = vec![
        ("cmp".into(), Box::new(compare as Producer)),
        ("adds".into(), Box::new(flag_binary(FlagOp::Adds))),
        ("subs".into(), Box::new(flag_binary(FlagOp::Subs))),
        ("adcs".into(), Box::new(carry_chain(false))),
        ("sbcs".into(), Box::new(carry_chain(true))),
    ];
    for imm in [0, 1, u64::MAX, 2047, 0x8000_0000, 0x7fff_ffff, 1 << 63] {
        list.push((format!("cmp #{imm:#x}"), Box::new(compare_immediate(imm))));
    }
    for imm in [1, 0xff, 0x8000_0000, 1 << 63] {
        list.push((format!("tst #{imm:#x}"), Box::new(test_immediate(imm))));
    }
    list
}

/// Every condition of every producer, read by `cset`; a far spill reload
/// between the producer and `cset` must leave the flags intact.
fn condition_probes(probes: &mut Vec<Probe>) {
    for (name, producer) in producers() {
        for width in [Width::W, Width::X] {
            for cond in CONDITIONS {
                for spill in [false, true] {
                    let mut builder = Builder::new();
                    if spill {
                        builder.frame_slots = 1200;
                    }
                    let (flags, shape) = producer(&mut builder, width);
                    if spill {
                        let kept = builder.reg(RegClass::Gpr64, A3);
                        builder.allocation_only(MInst::SpillReload {
                            dst: kept,
                            slot: 600,
                        });
                    }
                    let dst = builder.reg(RegClass::Gpr32, T4);
                    builder.push(MInst::Cset { dst, flags, cond });
                    let name = format!(
                        "{name}.{} cset {}{}",
                        width.mnemonic(),
                        cond.mnemonic(),
                        if spill { " far spill" } else { "" }
                    );
                    probes.push(builder.finish(name, shape, dst));
                }
            }
        }
    }
}

/// The value of `adds`, `subs`, `adc` and `sbc` under every alias.
fn arithmetic_value_probes(probes: &mut Vec<Probe>) {
    for op in [FlagOp::Adds, FlagOp::Subs] {
        for width in [Width::W, Width::X] {
            for (alias, registers) in ALIASES {
                let mut builder = Builder::new();
                let (lhs, rhs) = operands(&mut builder, class(width), registers);
                let flags = builder.flags();
                let dst = builder.reg(class(width), registers[0]);
                builder.push(MInst::FlagBinary {
                    op,
                    dst,
                    flags,
                    lhs,
                    rhs,
                    width,
                });
                let name = format!("{}.{} value {alias}", op.mnemonic(), width.mnemonic());
                probes.push(builder.finish(name, shape_of(registers), dst));
            }
        }
    }
    for op in [CarryOp::Adc, CarryOp::Sbc] {
        for width in [Width::W, Width::X] {
            for (alias, registers) in &ALIASES[..3] {
                let mut builder = Builder::new();
                let carry = builder.operand(2, RegClass::Gpr64, A4);
                let (lhs, rhs) = operands(&mut builder, class(width), *registers);
                let flags = builder.flags();
                builder.push(MInst::CmpImm {
                    dst: flags,
                    lhs: carry,
                    imm: 1,
                    width: Width::X,
                });
                let dst = builder.reg(class(width), registers[0]);
                builder.push(MInst::CarryBinary {
                    op,
                    dst,
                    flags,
                    lhs,
                    rhs,
                    width,
                });
                let name = format!("{}.{} {alias}", op.mnemonic(), width.mnemonic());
                probes.push(builder.finish(name, Shape::Carry, dst));
            }
        }
    }
}

/// `csel` under every condition: it selects `%v1` or `%v0`.
fn select_probes(probes: &mut Vec<Probe>) {
    for width in [Width::W, Width::X] {
        for cond in CONDITIONS {
            for (alias, destination) in [("d=lhs", A3), ("d=rhs", A4), ("distinct", T4)] {
                let mut builder = Builder::new();
                let (left, right) = operands(&mut builder, class(width), [0, T5, T6]);
                let lhs = builder.operand(1, class(width), A3);
                let rhs = builder.operand(0, class(width), A4);
                let flags = builder.flags();
                builder.push(MInst::Cmp {
                    dst: flags,
                    lhs: left,
                    rhs: right,
                    width,
                });
                let dst = builder.reg(class(width), destination);
                builder.push(MInst::Csel {
                    dst,
                    flags,
                    lhs,
                    rhs,
                    cond,
                    width,
                });
                let name = format!("csel.{} {} {alias}", width.mnemonic(), cond.mnemonic());
                probes.push(builder.finish(name, Shape::Two, dst));
            }
        }
    }
}

fn multiply_probes(probes: &mut Vec<Probe>) {
    for op in [WideMul::Smull, WideMul::Smulh, WideMul::Umulh] {
        let operand_class = if op == WideMul::Smull {
            RegClass::Gpr32
        } else {
            RegClass::Gpr64
        };
        for (alias, registers) in &ALIASES[..3] {
            let mut builder = Builder::new();
            let (lhs, rhs) = operands(&mut builder, operand_class, *registers);
            let dst = builder.reg(RegClass::Gpr64, registers[0]);
            builder.push(MInst::WideMultiply { op, dst, lhs, rhs });
            probes.push(builder.finish(format!("{} {alias}", op.mnemonic()), Shape::Two, dst));
        }
    }
    for subtract in [false, true] {
        for width in [Width::W, Width::X] {
            for (alias, destination) in [("distinct", T4), ("d=n", T5), ("d=m", T6), ("d=a", A3)] {
                // The addend is `%v0 ^ %v1`, so that it takes every pattern.
                let mut builder = Builder::new();
                let n = builder.operand(0, class(width), T5);
                let m = builder.operand(1, class(width), T6);
                let a = builder.reg(class(width), A3);
                builder.push(MInst::Binary {
                    op: BinOp::Eor,
                    dst: a,
                    lhs: n,
                    rhs: m,
                    width,
                });
                let dst = builder.reg(class(width), destination);
                builder.push(if subtract {
                    MInst::Msub {
                        dst,
                        n,
                        m,
                        a,
                        width,
                    }
                } else {
                    MInst::Madd {
                        dst,
                        n,
                        m,
                        a,
                        width,
                    }
                });
                let name = format!(
                    "{}.{} {alias}",
                    if subtract { "msub" } else { "madd" },
                    width.mnemonic()
                );
                probes.push(builder.finish(name, Shape::Two, dst));
            }
        }
    }
}

fn unary_probes(probes: &mut Vec<Probe>) {
    for op in [UnaryOp::Clz, UnaryOp::Rbit, UnaryOp::Rev16, UnaryOp::Rev] {
        for width in [Width::W, Width::X] {
            for (alias, destination) in [("distinct", T4), ("d=s", T5)] {
                let mut builder = Builder::new();
                let src = builder.operand(0, class(width), T5);
                let dst = builder.reg(class(width), destination);
                builder.push(MInst::Unary {
                    op,
                    dst,
                    src,
                    width,
                });
                let name = format!("{}.{} {alias}", op.mnemonic(), width.mnemonic());
                probes.push(builder.finish(name, Shape::One, dst));
            }
        }
    }
    for op in [
        ExtOp::Sxtb,
        ExtOp::Sxth,
        ExtOp::Sxtw,
        ExtOp::Uxtb,
        ExtOp::Uxth,
    ] {
        for to in [RegClass::Gpr32, RegClass::Gpr64] {
            for from in [RegClass::Gpr32, RegClass::Gpr64] {
                for (alias, destination) in [("distinct", T4), ("d=s", T5)] {
                    let mut builder = Builder::new();
                    let src = builder.operand(0, from, T5);
                    let dst = builder.reg(to, destination);
                    builder.push(MInst::Extend { op, dst, src });
                    let name = format!(
                        "{} {}<-{} {alias}",
                        op.mnemonic(),
                        to.mnemonic(),
                        from.mnemonic()
                    );
                    probes.push(builder.finish(name, Shape::One, dst));
                }
            }
        }
    }
}

/// Fields at both ends of both widths, one past the top, and empty.
const FIELDS: [(u16, u16); 16] = [
    (0, 1),
    (0, 8),
    (3, 5),
    (7, 1),
    (0, 31),
    (1, 31),
    (0, 32),
    (16, 16),
    (31, 1),
    (28, 8),
    (0, 63),
    (1, 63),
    (63, 1),
    (0, 64),
    (32, 32),
    (40, 30),
];

fn bit_field_probes(probes: &mut Vec<Probe>) {
    for signed in [false, true] {
        for width in [Width::W, Width::X] {
            for (lsb, bits) in FIELDS {
                if lsb >= width.bits() {
                    continue;
                }
                for (alias, destination) in [("distinct", T4), ("d=s", T5)] {
                    let mut builder = Builder::new();
                    let src = builder.operand(0, class(width), T5);
                    let dst = builder.reg(class(width), destination);
                    builder.push(MInst::Bfx {
                        signed,
                        dst,
                        src,
                        lsb,
                        bits,
                        width,
                    });
                    let name = format!(
                        "{}.{} #{lsb}, #{bits} {alias}",
                        if signed { "sbfx" } else { "ubfx" },
                        width.mnemonic()
                    );
                    probes.push(builder.finish(name, Shape::One, dst));
                }
            }
        }
    }
}

/// Constants at every 12- and 32-bit sign boundary, bit 63 and patterns.
fn constant_probes(probes: &mut Vec<Probe>) {
    let mut constants = vec![
        0_u64,
        u64::MAX,
        0x5555_5555_5555_5555,
        0xaaaa_aaaa_aaaa_aaaa,
        0x0123_4567_89ab_cdef,
    ];
    for base in [
        0x7ff_u64,
        0x800,
        0xfff,
        0x1000,
        0x7fff_f7ff,
        0x7fff_f800,
        0x7fff_ffff,
    ] {
        constants.extend([base, base + 1, base.wrapping_neg(), base << 32]);
    }
    constants.extend((0..64).map(|bit| 1_u64 << bit));
    for to in [RegClass::Gpr32, RegClass::Gpr64] {
        for imm in &constants {
            let mut builder = Builder::new();
            let dst = builder.reg(to, T5);
            builder.push(MInst::MovImm { dst, imm: *imm });
            let name = format!("mov.{} #{imm:#x}", to.mnemonic());
            probes.push(builder.finish(name, Shape::None, dst));
        }
    }
    for to in [RegClass::Gpr32, RegClass::Gpr64] {
        for from in [RegClass::Gpr32, RegClass::Gpr64] {
            for (alias, destination) in [("distinct", T4), ("d=s", T5)] {
                let mut builder = Builder::new();
                let src = builder.operand(0, from, T5);
                let dst = builder.reg(to, destination);
                builder.push(MInst::Mov { dst, src });
                let name = format!("mov {}<-{} {alias}", to.mnemonic(), from.mnemonic());
                probes.push(builder.finish(name, Shape::One, dst));
            }
        }
    }
}

/// A store of one width and a load of another through a frame slot, at the
/// start and at the end of the object, near and beyond the 12-bit offsets.
fn memory_probes(probes: &mut Vec<Probe>) {
    let loads = [
        (LoadKind::B, 1),
        (LoadKind::H, 2),
        (LoadKind::W, 4),
        (LoadKind::X, 8),
        (LoadKind::Sb, 1),
        (LoadKind::Sh, 2),
        (LoadKind::Sw, 4),
    ];
    let stores = [
        (StoreKind::B, 1),
        (StoreKind::H, 2),
        (StoreKind::W, 4),
        (StoreKind::X, 8),
    ];
    for (store, stored) in stores {
        for (load, loaded) in loads {
            if loaded > stored {
                continue;
            }
            for to in [RegClass::Gpr32, RegClass::Gpr64] {
                if load == LoadKind::X && to == RegClass::Gpr32 {
                    continue;
                }
                for (place, size, offset) in [
                    ("start", 16_u64, 0_i64),
                    ("end", 16, 16 - 8),
                    ("far end", 6000, 6000 - 8),
                ] {
                    let mut builder = Builder::new();
                    let base = builder.reg(RegClass::Gpr64, T6);
                    builder.push(MInst::FrameSlot {
                        dst: base,
                        origin: 1,
                        size,
                        align: 16,
                    });
                    let value = builder.operand(0, RegClass::Gpr64, T5);
                    builder.push(MInst::Store {
                        align: 0,
                        src: value,
                        base,
                        offset,
                        kind: store,
                        volatile: false,
                        mask: None,
                        transport: false,
                    });
                    let dst = builder.reg(to, T4);
                    builder.push(MInst::Load {
                        align: 0,
                        dst,
                        base,
                        offset,
                        kind: load,
                        volatile: false,
                        mask: None,
                        transport: false,
                    });
                    let name = format!(
                        "{} {} {} {place}",
                        store.mnemonic(),
                        load.mnemonic(),
                        to.mnemonic()
                    );
                    probes.push(builder.finish(name, Shape::One, dst));
                }
            }
        }
    }
}

/// A frame slot of `size` bytes at `T6`, the operand in `T5`, and the two
/// aligned words around `offset` filled with the operand and its mix.
fn filled_object(builder: &mut Builder, size: u64, offset: i64) -> (VReg, VReg) {
    let base = builder.reg(RegClass::Gpr64, T6);
    builder.push(MInst::FrameSlot {
        dst: base,
        origin: 1,
        size,
        align: 16,
    });
    let value = builder.operand(0, RegClass::Gpr64, T5);
    let mixed = builder.reg(RegClass::Gpr64, T4);
    builder.push(MInst::BinaryImm {
        op: BinOp::Eor,
        dst: mixed,
        lhs: value,
        imm: 0x9e37_79b9_7f4a_7c15,
        width: Width::X,
    });
    let word = offset & !7;
    for (src, at) in [(value, word), (mixed, word + 8)] {
        builder.push(MInst::Store {
            align: 0,
            src,
            base,
            offset: at,
            kind: StoreKind::X,
            volatile: false,
            mask: None,
            transport: false,
        });
    }
    (base, value)
}

/// Accesses that are not aligned to their width, at every alignment below it
/// and at offsets near the start, across a word and far from the frame
/// registers (design Section 5.4): a load reads the bytes of two filled words,
/// and a store lands in two zeroed words that are then read whole.
fn unaligned_probes(probes: &mut Vec<Probe>) {
    // The interpreter traps on an offset that the claimed alignment does not
    // divide, so each place is a multiple of the alignment that is not one of
    // the width: 3 * align bytes in, and 5000 + 3 * align far out.
    let places = |align: u32| {
        let step = i64::from(align) * 3;
        [
            ("start", 24_u64, 0_i64),
            ("odd", 24, step),
            ("far", 6000, 5000 + step),
        ]
    };
    for (load, size) in [
        (LoadKind::H, 2_u64),
        (LoadKind::W, 4),
        (LoadKind::X, 8),
        (LoadKind::Sh, 2),
        (LoadKind::Sw, 4),
    ] {
        for align in [1_u32, 2, 4].into_iter().filter(|a| u64::from(*a) < size) {
            for (place, slot, offset) in places(align) {
                for to in [RegClass::Gpr32, RegClass::Gpr64] {
                    if load == LoadKind::X && to == RegClass::Gpr32 {
                        continue;
                    }
                    let mut builder = Builder::new();
                    let (base, _) = filled_object(&mut builder, slot, offset);
                    let dst = builder.reg(to, A3);
                    builder.push(MInst::Load {
                        align,
                        dst,
                        base,
                        offset,
                        kind: load,
                        volatile: false,
                        mask: None,
                        transport: false,
                    });
                    let name = format!(
                        "unaligned {} a{align} {} {place}",
                        load.mnemonic(),
                        to.mnemonic()
                    );
                    probes.push(builder.finish(name, Shape::One, dst));
                }
            }
        }
    }
    for (store, size) in [(StoreKind::H, 2_u64), (StoreKind::W, 4), (StoreKind::X, 8)] {
        for align in [1_u32, 2, 4].into_iter().filter(|a| u64::from(*a) < size) {
            for (place, slot, offset) in places(align) {
                let mut builder = Builder::new();
                let (base, value) = filled_object(&mut builder, slot, offset);
                // Zero the words, then store the operand at the odd address.
                let zero = builder.reg(RegClass::Gpr64, T4);
                builder.push(MInst::MovImm { dst: zero, imm: 0 });
                for at in [offset & !7, (offset & !7) + 8] {
                    builder.push(MInst::Store {
                        align: 0,
                        src: zero,
                        base,
                        offset: at,
                        kind: StoreKind::X,
                        volatile: false,
                        mask: None,
                        transport: false,
                    });
                }
                builder.push(MInst::Store {
                    align,
                    src: value,
                    base,
                    offset,
                    kind: store,
                    volatile: false,
                    mask: None,
                    transport: false,
                });
                let words: Vec<VReg> = [(offset & !7, A3), ((offset & !7) + 8, A4)]
                    .iter()
                    .map(|(at, register)| {
                        let word = builder.reg(RegClass::Gpr64, *register);
                        builder.push(MInst::Load {
                            align: 0,
                            dst: word,
                            base,
                            offset: *at,
                            kind: LoadKind::X,
                            volatile: false,
                            mask: None,
                            transport: false,
                        });
                        word
                    })
                    .collect();
                let name = format!("unaligned {} a{align} {place}", store.mnemonic());
                let folded = fold(&mut builder, &words);
                probes.push(builder.finish(name, Shape::One, folded));
            }
        }
    }
}

/// One step of a running hash: `acc * K + value`, in `A5` with `A6` between.
fn step(builder: &mut Builder, acc: VReg, value: VReg) -> VReg {
    let scaled = builder.reg(RegClass::Gpr64, A6);
    builder.push(MInst::BinaryImm {
        op: BinOp::Mul,
        dst: scaled,
        lhs: acc,
        imm: 0x100_0000_01b3,
        width: Width::X,
    });
    let next = builder.reg(RegClass::Gpr64, A5);
    builder.push(MInst::Binary {
        op: BinOp::Add,
        dst: next,
        lhs: scaled,
        rhs: value,
        width: Width::X,
    });
    next
}

/// The running hash of registers that already hold values.
fn fold(builder: &mut Builder, values: &[VReg]) -> VReg {
    let mut acc = builder.reg(RegClass::Gpr64, A5);
    builder.push(MInst::MovImm { dst: acc, imm: 0 });
    for value in values {
        acc = step(builder, acc, *value);
    }
    acc
}

/// Memory copies of every size class at every alignment: unrolled and looped,
/// with and without a tail, and with a tail beyond a 12-bit offset. The
/// destination is read back by whole words and then by bytes.
fn copy_probes(probes: &mut Vec<Probe>) {
    let sizes = [
        1_u64, 2, 3, 5, 7, 8, 9, 15, 16, 17, 31, 33, 100, 128, 129, 136, 250, 2100,
    ];
    for size in sizes {
        for align in [1_u32, 2, 4, 8] {
            let mut builder = Builder::new();
            let rounded = size.div_ceil(8) * 8;
            let src = builder.reg(RegClass::Gpr64, T6);
            builder.push(MInst::FrameSlot {
                dst: src,
                origin: 1,
                size: rounded,
                align: 16,
            });
            let dst = builder.reg(RegClass::Gpr64, A7);
            builder.push(MInst::FrameSlot {
                dst,
                origin: 2,
                size: rounded,
                align: 16,
            });
            let value = builder.operand(0, RegClass::Gpr64, T5);
            for word in 0..rounded / 8 {
                let mixed = builder.reg(RegClass::Gpr64, T4);
                builder.push(MInst::BinaryImm {
                    op: BinOp::Add,
                    dst: mixed,
                    lhs: value,
                    imm: word.wrapping_mul(0x0101_0101_0101_0101),
                    width: Width::X,
                });
                builder.push(MInst::Store {
                    align: 0,
                    src: mixed,
                    base: src,
                    offset: word as i64 * 8,
                    kind: StoreKind::X,
                    volatile: false,
                    mask: None,
                    transport: false,
                });
            }
            builder.push(MInst::MemCopy {
                dst,
                src,
                size,
                align,
                volatile: evocc_memory::CopyVolatility::None,
            });
            // Read back the words and then the bytes of the destination. A
            // large copy samples three words: its first, middle and last.
            let words: Vec<u64> = if size > 400 {
                vec![0, size / 16 * 8, size / 8 * 8 - 8]
            } else {
                (0..size / 8).map(|word| word * 8).collect()
            };
            let mut acc = builder.reg(RegClass::Gpr64, A5);
            builder.push(MInst::MovImm { dst: acc, imm: 0 });
            let reads = words
                .into_iter()
                .map(|at| (LoadKind::X, at))
                .chain((size / 8 * 8..size).map(|at| (LoadKind::B, at)));
            for (kind, at) in reads {
                let word = builder.reg(RegClass::Gpr64, A4);
                builder.push(MInst::Load {
                    align: 0,
                    dst: word,
                    base: dst,
                    offset: at as i64,
                    kind,
                    volatile: false,
                    mask: None,
                    transport: false,
                });
                acc = step(&mut builder, acc, word);
            }
            probes.push(builder.finish(format!("copy {size} a{align}"), Shape::One, acc));
        }
    }
}

/// Pairs: two accesses, with a load that overwrites its own base register in
/// the first or second half, near and far.
fn pair_probes(probes: &mut Vec<Probe>) {
    for (place, slot, offset) in [("near", 32_u64, 8_i64), ("far", 6000, 5984)] {
        for overlap in ["none", "first", "second"] {
            let mut builder = Builder::new();
            let base = builder.reg(RegClass::Gpr64, T6);
            builder.push(MInst::FrameSlot {
                dst: base,
                origin: 1,
                size: slot,
                align: 16,
            });
            let value = builder.operand(0, RegClass::Gpr64, T5);
            let other = builder.reg(RegClass::Gpr64, T4);
            builder.push(MInst::BinaryImm {
                op: BinOp::Eor,
                dst: other,
                lhs: value,
                imm: 0x5555_aaaa_5555_aaaa,
                width: Width::X,
            });
            builder.push(MInst::Stp {
                rt1: value,
                rt2: other,
                base,
                offset,
                writeback: false,
                volatile: false,
            });
            // The registers of the loaded halves; one may be the base's.
            let (first, second) = match overlap {
                "first" => (T6, A4),
                "second" => (A4, T6),
                _ => (A3, A4),
            };
            let low = builder.reg(RegClass::Gpr64, first);
            let high = builder.reg(RegClass::Gpr64, second);
            builder.push(MInst::Ldp {
                rt1: low,
                rt2: high,
                base,
                offset,
                writeback: false,
                volatile: false,
            });
            let folded = fold(&mut builder, &[low, high]);
            probes.push(builder.finish(format!("pair {place} {overlap}"), Shape::One, folded));
        }
    }
}

/// A value kept in a spill slot near and far from both frame registers,
/// across a flags chain.
fn spill_probes(probes: &mut Vec<Probe>) {
    for (place, slots, slot) in [
        ("near sp", 4, 1),
        ("near s0", 1200, 1199),
        ("far", 1200, 600),
    ] {
        let mut builder = Builder::new();
        builder.frame_slots = slots;
        let value = builder.operand(0, RegClass::Gpr64, T5);
        builder.allocation_only(MInst::SpillStore { src: value, slot });
        let (lhs, rhs) = operands(&mut builder, RegClass::Gpr64, [0, T4, T6]);
        let flags = builder.flags();
        builder.push(MInst::Cmp {
            dst: flags,
            lhs,
            rhs,
            width: Width::X,
        });
        let reloaded = builder.reg(RegClass::Gpr64, A3);
        builder.allocation_only(MInst::SpillReload {
            dst: reloaded,
            slot,
        });
        let rhs = builder.operand(0, RegClass::Gpr64, A4);
        let dst = builder.reg(RegClass::Gpr64, T6);
        // The interpreter reads the value; native code reads the reload.
        builder.insts.push(MInst::Csel {
            dst,
            flags,
            lhs: value,
            rhs,
            cond: Cond::Lo,
            width: Width::X,
        });
        builder.emitted.push(MInst::Csel {
            dst,
            flags,
            lhs: reloaded,
            rhs,
            cond: Cond::Lo,
            width: Width::X,
        });
        probes.push(builder.finish(format!("spill {place}"), Shape::Two, dst));
    }
}

/// A conditional terminator, with `%v0` and `%v1` as its operands; the
/// taken block returns 1 and the other 0. `padding` instructions stand
/// between the branch and the taken block.
fn branch_probe(name: String, test: impl Fn(&mut Builder) -> MTerm, padding: usize) -> Probe {
    let mut builder = Builder::new();
    let term = test(&mut builder);
    let mut blocks = vec![(term, builder.insts.clone(), builder.emitted.clone())];
    let mut assignment = builder.assignment.clone();
    let mut next = builder.next;
    let mut returning = |value: u64, extra: usize| {
        let filler = VReg::new(next, RegClass::Gpr64);
        let result = VReg::new(next + 1, RegClass::Gpr64);
        next += 2;
        assignment.insert(filler.id, T6);
        assignment.insert(result.id, A0);
        let mut insts: Vec<MInst> = (0..extra)
            .map(|count| MInst::MovImm {
                dst: filler,
                imm: count as u64 % 2000,
            })
            .collect();
        insts.push(MInst::MovImm {
            dst: result,
            imm: value,
        });
        let term = MTerm::Ret {
            values: vec![result],
        };
        (term, insts.clone(), insts)
    };
    blocks.push(returning(0, padding));
    blocks.push(returning(1, 0));
    let source = blocks
        .iter()
        .enumerate()
        .map(|(id, (term, insts, _))| MBlock {
            id: id as u32,
            args: if id == 0 {
                vec![param(0), param(1), param(2)]
            } else {
                Vec::new()
            },
            // Padding repeats one definition, which only allocated code may.
            insts: if id == 1 {
                insts.iter().rev().take(1).cloned().collect()
            } else {
                insts.clone()
            },
            term: term.clone(),
        })
        .collect();
    let allocated = blocks
        .iter()
        .enumerate()
        .map(|(id, (term, _, emitted))| MBlock {
            id: id as u32,
            args: Vec::new(),
            insts: emitted.clone(),
            term: term.clone(),
        })
        .collect();
    probe(name, Shape::Two, source, allocated, assignment, 0)
}

fn branch_probes(probes: &mut Vec<Probe>, padding: usize, label: &str) {
    for cond in CONDITIONS {
        probes.push(branch_probe(
            format!("b.{} {label}", cond.mnemonic()),
            |builder| {
                let (flags, _) = compare(builder, Width::X);
                MTerm::BCond {
                    flags,
                    cond,
                    taken: 2,
                    taken_args: Vec::new(),
                    untaken: 1,
                    untaken_args: Vec::new(),
                }
            },
            padding,
        ));
    }
    for (nonzero, width) in [
        (false, Width::W),
        (true, Width::W),
        (false, Width::X),
        (true, Width::X),
    ] {
        probes.push(branch_probe(
            format!(
                "cb{}.{} {label}",
                if nonzero { "nz" } else { "z" },
                width.mnemonic()
            ),
            |builder| MTerm::Cb {
                nonzero,
                src: builder.operand(0, class(width), T5),
                taken: 2,
                taken_args: Vec::new(),
                untaken: 1,
                untaken_args: Vec::new(),
            },
            padding,
        ));
    }
    for bit in [0_u16, 5, 10, 11, 31, 32, 62, 63] {
        for nonzero in [false, true] {
            probes.push(branch_probe(
                format!("tb{}z #{bit} {label}", if nonzero { "n" } else { "" }),
                |builder| MTerm::Tb {
                    nonzero,
                    src: builder.operand(0, RegClass::Gpr64, T5),
                    bit,
                    taken: 2,
                    taken_args: Vec::new(),
                    untaken: 1,
                    untaken_args: Vec::new(),
                },
                padding,
            ));
        }
    }
}

/// Every interpreter value of `probe`, in the driver's order.
fn expected(probe: &Probe) -> Vec<u64> {
    let module = MModule {
        globals: Vec::new(),
        functions: vec![probe.source.clone()],
    };
    probe
        .shape
        .inputs()
        .into_iter()
        .map(|inputs| {
            let args: Vec<MirValue> = inputs.iter().map(|value| MirValue::Int(*value)).collect();
            let outcome = interpret_module_with_target(
                &module,
                &probe.name,
                &args,
                &evocc_types::TargetDataLayout::riscv64_unknown_linux_gnu(),
                MirLimits::new(10_000),
            )
            .unwrap_or_else(|error| panic!("{}: {error:?}", probe.name));
            match outcome.results[..] {
                [MirValue::Int(value)] => value,
                ref other => panic!("{}: {other:?}", probe.name),
            }
        })
        .collect()
}

/// The C driver: it runs every probe on its inputs and names each probe whose
/// native value differs from the interpreter's.
fn driver(probes: &[Probe], symbols: &[String]) -> (String, usize) {
    let mut text = String::from("#include <stdint.h>\n#include <stdio.h>\n\n");
    text.push_str("typedef uint64_t (*probe_t)(uint64_t, uint64_t, uint64_t);\n");
    for symbol in symbols {
        let _ = writeln!(text, "uint64_t {symbol}(uint64_t, uint64_t, uint64_t);");
    }
    text.push_str("\nstatic const uint64_t values[] = {");
    for value in VALUES {
        let _ = write!(text, "{value:#x}ull, ");
    }
    text.push_str(
        "};\n\nstatic const struct { probe_t f; const char *name; unsigned shape; } probes[] = {\n",
    );
    for (probe, symbol) in probes.iter().zip(symbols) {
        let _ = writeln!(
            text,
            "    {{{symbol}, \"{}\", {}}},",
            probe.name,
            probe.shape.code()
        );
    }
    text.push_str("};\n\nstatic const uint64_t expected[] = {\n");
    let mut runs = 0;
    for probe in probes {
        for value in expected(probe) {
            let _ = writeln!(text, "    {value:#x}ull,");
            runs += 1;
        }
    }
    text.push_str(DRIVER_MAIN);
    (text, runs)
}

const DRIVER_MAIN: &str = r#"};

static unsigned long runs, failures;

static void check(unsigned i, uint64_t a, uint64_t b, uint64_t c)
{
    uint64_t got = probes[i].f(a, b, c);
    uint64_t want = expected[runs++];
    if (got != want && ++failures <= 40)
        printf("FAIL %s (%#llx, %#llx, %#llx): %#llx, interpreter %#llx\n", probes[i].name,
               (unsigned long long)a, (unsigned long long)b, (unsigned long long)c,
               (unsigned long long)got, (unsigned long long)want);
}

int main(void)
{
    const unsigned count = sizeof values / sizeof *values;
    for (unsigned i = 0; i < sizeof probes / sizeof *probes; i++) {
        switch (probes[i].shape) {
        case 0:
            check(i, 0, 0, 0);
            break;
        case 1:
            for (unsigned a = 0; a < count; a++)
                check(i, values[a], 0, 0);
            break;
        default:
            for (unsigned a = 0; a < count; a++)
                for (unsigned b = 0; b < count; b++)
                    for (unsigned c = 0; c < (probes[i].shape == 3 ? 2u : 1u); c++)
                        check(i, values[a], values[b], c);
        }
    }
    printf("%lu runs, %lu failures\n", runs, failures);
    return failures != 0;
}
"#;

/// The unit of `probes`, named `p0`, `p1` and so on, and its driver.
fn unit(probes: &mut [Probe]) -> (String, String, usize) {
    let symbols: Vec<String> = (0..probes.len()).map(|index| format!("p{index}")).collect();
    let allocated: Vec<Allocated> = probes
        .iter()
        .zip(&symbols)
        .map(|(probe, symbol)| Allocated {
            name: symbol.clone(),
            ..probe.allocated.clone()
        })
        .collect();
    let assembly = emit_module(&allocated, &evocc_evoir::Module::default());
    let (driver, runs) = driver(probes, &symbols);
    (assembly, driver, runs)
}

fn run_unit(name: &str, mut probes: Vec<Probe>, audit: bool) -> String {
    let lane = lane::Lane::new(name);
    let (assembly, driver, runs) = unit(&mut probes);
    let assembly_path = lane.write("probes.s", &assembly);
    let driver_path = lane.write("driver.c", &driver);
    let cases: Vec<String> = ["gnu", "llvm"]
        .iter()
        .map(|assembler| {
            lane::case(
                &format!("{name}-{assembler}"),
                &[
                    lane::unit(&assembly_path, assembler, audit),
                    lane::json(&driver_path),
                ],
                &[],
                &format!(
                    "{{\"stdout\": {}}}",
                    lane::json(&format!("{runs} runs, 0 failures\n"))
                ),
                120,
            )
        })
        .collect();
    if let Err(output) = lane.run(&cases) {
        panic!("{name}: {}", lane::excerpt(&output, 20_000));
    }
    assembly
}

#[test]
fn every_m1_expansion_agrees_with_the_interpreter() {
    if let Some(reason) = lane::unavailable() {
        println!("skipped={reason}");
        return;
    }
    let mut probes = Vec::new();
    binary_probes(&mut probes);
    binary_immediate_probes(&mut probes);
    condition_probes(&mut probes);
    arithmetic_value_probes(&mut probes);
    select_probes(&mut probes);
    multiply_probes(&mut probes);
    unary_probes(&mut probes);
    bit_field_probes(&mut probes);
    constant_probes(&mut probes);
    memory_probes(&mut probes);
    unaligned_probes(&mut probes);
    copy_probes(&mut probes);
    pair_probes(&mut probes);
    spill_probes(&mut probes);
    branch_probes(&mut probes, 0, "near");
    println!("probes={}", probes.len());
    run_unit("expansions", probes, true);
}

#[test]
fn branches_reach_beyond_4_kib_and_1_mib() {
    if let Some(reason) = lane::unavailable() {
        println!("skipped={reason}");
        return;
    }
    let mut probes = Vec::new();
    // About 6 KiB of padding needs the inverted branch over `j`; about
    // 1.1 MiB needs `auipc` and `jalr`.
    branch_probes(&mut probes, 1_500, "past 4 KiB");
    let assembly = run_unit("reach-long", probes, true);
    assert!(assembly.contains("    j .Lp0_b2\n"), "no long form");
    let mut probes = Vec::new();
    probes.push(branch_probe(
        "b.lo past 1 MiB".into(),
        |builder| {
            let (flags, _) = compare(builder, Width::X);
            MTerm::BCond {
                flags,
                cond: Cond::Lo,
                taken: 2,
                taken_args: Vec::new(),
                untaken: 1,
                untaken_args: Vec::new(),
            }
        },
        280_000,
    ));
    let assembly = run_unit("reach-far", probes, false);
    assert!(
        assembly.contains("auipc t0, %pcrel_hi(.Lp0_b2)"),
        "no far form"
    );
}
