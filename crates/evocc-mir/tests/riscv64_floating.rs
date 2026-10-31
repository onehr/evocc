//! Each M3 floating-point expansion against the EvoMIR interpreter under QEMU
//! (`docs/design/riscv64-linux.md`, Sections 3.10 and 5.4): the arithmetic,
//! conversions, comparisons, moves, loads and stores of binary32 and binary64
//! on the register patterns that force an alias, with values and `fflags`
//! compared in all four rounding modes for a strict operation and in
//! round-to-nearest for the others.
//!
//! A probe moves its three integer arguments into floating-point registers
//! that the test chooses, runs a few instructions and returns one integer. The
//! interpreter runs the same instructions before allocation under the same
//! rounding mode. The C driver sets `frm`, clears `fflags`, calls the probe and
//! compares the value and the flags with the interpreter's. GNU as and the LLVM
//! assembler both build the unit.

#[path = "support/riscv64_lane.rs"]
mod lane;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use evocc_evoir::FloatingOp;
use evocc_mir::isa::riscv64::emit::emit_module;
use evocc_mir::{
    interp::interpret_module_with_fp_environment, Allocated, BinOp, LoadKind, MBlock, MFunction,
    MInst, MModule, MTerm, MirLimits, MirValue, RegClass, StoreKind, VReg, Width,
};
use evocc_types::floating::{FpEnvironment, FpRounding, FpStatus};
use evocc_types::FloatKind;

const A0: u8 = 10;
const FT0: u8 = 64;
const FT1: u8 = 65;
const FT2: u8 = 66;
const FT3: u8 = 67;
const FT4: u8 = 68;

/// Binary64 operands: zeros, subnormals, the normal range's ends, values at
/// rounding and conversion boundaries, infinities and both kinds of NaN.
const DOUBLES: [u64; 26] = [
    0x0000000000000000,
    0x8000000000000000,
    0x0000000000000001,
    0x800fffffffffffff,
    0x0010000000000000,
    0x0010000000000001,
    0x3fe0000000000000,
    0x3feffffffffffffe,
    0x3ff0000000000000,
    0x3ff0000000000001,
    0x3ff8000000000000,
    0xbff8000000000000,
    0x4000000000000000,
    0x41dfffffffc00000,
    0x41e0000000000000,
    0x43e0000000000000,
    0xc3e0000000000000,
    0x43f0000000000000,
    0x7fefffffffffffff,
    0x7ff0000000000000,
    0xfff0000000000000,
    0x7ff8000000000123,
    0xfff8000000000042,
    0x7ff0000000000001,
    0x3ca0000000000000,
    0x4340000000000001,
];

/// Binary32 operands, in the low half of the argument.
const SINGLES: [u64; 26] = [
    0x00000000, 0x80000000, 0x00000001, 0x807fffff, 0x00800000, 0x00800001, 0x3f000000, 0x3f7ffffe,
    0x3f800000, 0x3f800001, 0x3fc00000, 0xbfc00000, 0x40000000, 0x4effffff, 0x4f000000, 0x5f000000,
    0xdf000000, 0x5f800000, 0x7f7fffff, 0x7f800000, 0xff800000, 0x7fc00123, 0xffc00042, 0x7f800001,
    0x33800000, 0x4b800001,
];

/// Integers for the conversions to floating point.
const INTEGERS: [u64; 14] = [
    0,
    1,
    2,
    0x7fffffff,
    0x80000000,
    0xffffffff,
    0x100000000,
    0x7fffffffffffffff,
    0x8000000000000000,
    0xffffffffffffffff,
    0x20000000000001,
    0x1fffffffffffff,
    0x8000000000000400,
    0xdeadbeefcafef00d,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Inputs {
    One,
    Two,
    Three,
    Integers,
}

struct Probe {
    name: String,
    /// The operation reads or writes the environment: all four modes, and the
    /// flags are compared.
    strict: bool,
    inputs: Inputs,
    kind: FloatKind,
    source: MFunction,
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

fn class(kind: FloatKind) -> RegClass {
    if kind == FloatKind::F32 {
        RegClass::Simd32
    } else {
        RegClass::Simd64
    }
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
        self.assignment.insert(reg.id, number);
        reg
    }

    fn push(&mut self, inst: MInst) {
        self.insts.push(inst.clone());
        self.emitted.push(inst);
    }

    fn floating(
        &mut self,
        op: FloatingOp,
        kind: FloatKind,
        strict: bool,
        (dst, number): (RegClass, u8),
        args: Vec<VReg>,
        integer_bits: u16,
    ) -> VReg {
        let dst = self.reg(dst, number);
        self.push(MInst::Floating {
            strict,
            integer_bits,
            dst,
            op,
            kind,
            args,
        });
        dst
    }

    /// Argument `index` as a floating-point value of `kind` in register
    /// `number`.
    fn float_in(&mut self, index: u32, kind: FloatKind, number: u8) -> VReg {
        let bits = if kind == FloatKind::F32 {
            let narrow = self.reg(RegClass::Gpr32, A0 + 5);
            self.push(MInst::Mov {
                dst: narrow,
                src: param(index),
            });
            narrow
        } else {
            param(index)
        };
        self.floating(
            FloatingOp::FromBits,
            kind,
            false,
            (class(kind), number),
            vec![bits],
            0,
        )
    }

    /// The bits of a floating-point value, in the result register.
    fn bits_out(&mut self, kind: FloatKind, value: VReg) -> VReg {
        let class = if kind == FloatKind::F32 {
            RegClass::Gpr32
        } else {
            RegClass::Gpr64
        };
        let bits = self.floating(
            FloatingOp::ToBits,
            kind,
            false,
            (class, A0 + 5),
            vec![value],
            0,
        );
        self.integer_out(bits)
    }

    fn integer_out(&mut self, value: VReg) -> VReg {
        let result = self.reg(RegClass::Gpr64, A0);
        self.push(MInst::Mov {
            dst: result,
            src: value,
        });
        result
    }

    fn finish(
        mut self,
        name: String,
        strict: bool,
        inputs: Inputs,
        kind: FloatKind,
        result: VReg,
    ) -> Probe {
        let _ = &mut self;
        let term = MTerm::Ret {
            values: vec![result],
        };
        let source = MFunction {
            name: name.clone(),
            blocks: vec![MBlock {
                id: 0,
                args: vec![param(0), param(1), param(2)],
                insts: self.insts,
                term: term.clone(),
            }],
        };
        let allocated = Allocated {
            input: source.clone(),
            name: name.clone(),
            blocks: vec![MBlock {
                id: 0,
                args: Vec::new(),
                insts: self.emitted,
                term,
            }],
            assignment: self.assignment,
            spilled: 0,
            frame_slots: self.frame_slots,
            used_callee_saved: Vec::new(),
            parameters: 3,
            outgoing: 0,
            indirect_result: false,
            internal: false,
        };
        Probe {
            name,
            strict,
            inputs,
            kind,
            source,
            allocated,
        }
    }
}

/// The registers of an operation with a destination and up to three
/// operands: all distinct, then the destination on each operand, then the
/// operands on one another.
const ALIASES: [(&str, [u8; 4]); 5] = [
    ("distinct", [FT0, FT1, FT2, FT3]),
    ("d=a", [FT1, FT1, FT2, FT3]),
    ("d=b", [FT2, FT1, FT2, FT3]),
    ("d=c", [FT3, FT1, FT2, FT3]),
    ("a=b=c", [FT0, FT4, FT4, FT4]),
];

fn kind_name(kind: FloatKind) -> &'static str {
    if kind == FloatKind::F32 {
        "f32"
    } else {
        "f64"
    }
}

/// Operands `count` of `kind` under `registers`: an operand that shares a
/// register with an earlier one is the same value.
fn operands(builder: &mut Builder, kind: FloatKind, registers: [u8; 4], count: usize) -> Vec<VReg> {
    let mut values: Vec<VReg> = Vec::new();
    for index in 0..count {
        let number = registers[1 + index];
        let earlier = (0..index).find(|other| registers[1 + other] == number);
        values.push(match earlier {
            Some(other) => values[other],
            None => builder.float_in(index as u32, kind, number),
        });
    }
    values
}

fn arithmetic_probes(probes: &mut Vec<Probe>) {
    for kind in [FloatKind::F32, FloatKind::F64] {
        for strict in [false, true] {
            for (op, count) in [
                (FloatingOp::Add, 2),
                (FloatingOp::Sub, 2),
                (FloatingOp::Mul, 2),
                (FloatingOp::Div, 2),
                (FloatingOp::Fma, 3),
                (FloatingOp::Neg, 1),
            ] {
                for (alias, registers) in ALIASES {
                    let name = format!(
                        "{}_{}_{}_{alias}",
                        op.mnemonic(),
                        kind_name(kind),
                        if strict { "strict" } else { "fixed" }
                    );
                    let mut builder = Builder::new();
                    let values = operands(&mut builder, kind, registers, count);
                    let result = builder.floating(
                        op,
                        kind,
                        strict && !matches!(op, FloatingOp::Neg),
                        (class(kind), registers[0]),
                        values,
                        0,
                    );
                    let result = builder.bits_out(kind, result);
                    let inputs = [Inputs::One, Inputs::One, Inputs::Two, Inputs::Three][count];
                    probes.push(builder.finish(name, strict, inputs, kind, result));
                }
            }
        }
    }
}

fn conversion_probes(probes: &mut Vec<Probe>) {
    for strict in [false, true] {
        let mode = if strict { "strict" } else { "fixed" };
        for (from, to) in [
            (FloatKind::F32, FloatKind::F64),
            (FloatKind::F64, FloatKind::F32),
        ] {
            for (alias, [d, a, ..]) in ALIASES.iter().take(2) {
                let mut builder = Builder::new();
                let value = builder.float_in(0, from, *a);
                let result = builder.floating(
                    FloatingOp::Convert,
                    from,
                    strict,
                    (class(to), *d),
                    vec![value],
                    0,
                );
                let result = builder.bits_out(to, result);
                probes.push(builder.finish(
                    format!(
                        "convert_{}_{}_{mode}_{alias}",
                        kind_name(from),
                        kind_name(to)
                    ),
                    strict,
                    Inputs::One,
                    from,
                    result,
                ));
            }
        }
        // Integers to floating point, from a word and from a doubleword.
        for kind in [FloatKind::F32, FloatKind::F64] {
            for (op, name) in [
                (FloatingOp::FromSigned, "from_signed"),
                (FloatingOp::FromUnsigned, "from_unsigned"),
            ] {
                for word in [true, false] {
                    let mut builder = Builder::new();
                    let source = if word {
                        let narrow = builder.reg(RegClass::Gpr32, A0 + 5);
                        builder.push(MInst::Mov {
                            dst: narrow,
                            src: param(0),
                        });
                        narrow
                    } else {
                        param(0)
                    };
                    let value =
                        builder.floating(op, kind, strict, (class(kind), FT0), vec![source], 0);
                    let result = builder.bits_out(kind, value);
                    probes.push(builder.finish(
                        format!(
                            "{name}_{}_{}_{mode}",
                            if word { "w" } else { "x" },
                            kind_name(kind)
                        ),
                        strict,
                        Inputs::Integers,
                        kind,
                        result,
                    ));
                }
            }
        }
        // Floating point to integers, to a word and to a doubleword, with the
        // width the lowering gives a strict conversion and its extension.
        for kind in [FloatKind::F32, FloatKind::F64] {
            for (op, name) in [
                (FloatingOp::ToSigned, "to_signed"),
                (FloatingOp::ToUnsigned, "to_unsigned"),
            ] {
                let widths: &[u16] = if strict { &[8, 16, 32, 64] } else { &[32, 64] };
                for &width in widths {
                    let class_of_result = if width <= 32 {
                        RegClass::Gpr32
                    } else {
                        RegClass::Gpr64
                    };
                    let mut builder = Builder::new();
                    let value = builder.float_in(0, kind, FT1);
                    let integer_bits = if strict { width } else { 0 };
                    let mut converted = builder.floating(
                        op,
                        kind,
                        strict,
                        (class_of_result, A0 + 5),
                        vec![value],
                        integer_bits,
                    );
                    if width < 32 {
                        let narrow = builder.reg(RegClass::Gpr32, A0 + 6);
                        builder.push(MInst::BinaryImm {
                            op: BinOp::And,
                            dst: narrow,
                            lhs: converted,
                            imm: (1_u64 << width) - 1,
                            width: Width::W,
                        });
                        converted = narrow;
                    }
                    let result = builder.integer_out(converted);
                    probes.push(builder.finish(
                        format!("{name}_{width}_{}_{mode}", kind_name(kind)),
                        strict,
                        Inputs::One,
                        kind,
                        result,
                    ));
                }
            }
        }
    }
}

fn comparison_probes(probes: &mut Vec<Probe>) {
    use FloatingOp::*;
    for kind in [FloatKind::F32, FloatKind::F64] {
        for strict in [false, true] {
            for op in [
                Oeq, Une, Olt, Ole, Ogt, Oge, QuietOlt, QuietOle, QuietOgt, QuietOge,
            ] {
                for (alias, [_, a, b, _]) in ALIASES.iter().filter(|(alias, _)| *alias != "d=c") {
                    let mut builder = Builder::new();
                    let left = builder.float_in(0, kind, *a);
                    let right = if a == b {
                        left
                    } else {
                        builder.float_in(1, kind, *b)
                    };
                    let value = builder.floating(
                        op,
                        kind,
                        strict,
                        (RegClass::Gpr32, A0 + 5),
                        vec![left, right],
                        0,
                    );
                    let result = builder.integer_out(value);
                    probes.push(builder.finish(
                        format!(
                            "{}_{}_{}_{alias}",
                            op.mnemonic(),
                            kind_name(kind),
                            if strict { "strict" } else { "fixed" }
                        ),
                        strict,
                        Inputs::Two,
                        kind,
                        result,
                    ));
                }
            }
        }
    }
}

/// The definedness test of a conversion, over the widths the lowering uses.
fn defined_probes(probes: &mut Vec<Probe>) {
    for kind in [FloatKind::F32, FloatKind::F64] {
        for signed in [true, false] {
            for width in [1, 7, 8, 16, 24, 31, 32, 33, 53, 63, 64] {
                let mut builder = Builder::new();
                let value = builder.float_in(0, kind, FT1);
                let defined = builder.floating(
                    FloatingOp::ToIntDefined { width, signed },
                    kind,
                    false,
                    (RegClass::Gpr32, A0 + 5),
                    vec![value],
                    0,
                );
                let result = builder.integer_out(defined);
                probes.push(builder.finish(
                    format!(
                        "defined_{}{width}_{}",
                        if signed { "s" } else { "u" },
                        kind_name(kind)
                    ),
                    false,
                    Inputs::One,
                    kind,
                    result,
                ));
            }
        }
    }
}

/// A bit move through a floating-point register, a floating-point spill and
/// a floating-point store and load at every alignment.
fn transport_probes(probes: &mut Vec<Probe>) {
    for kind in [FloatKind::F32, FloatKind::F64] {
        // The bits cross FromBits and ToBits unchanged, NaN payloads included.
        let mut builder = Builder::new();
        let value = builder.float_in(0, kind, FT2);
        let moved = builder.reg(class(kind), FT3);
        builder.push(MInst::Mov {
            dst: moved,
            src: value,
        });
        let result = builder.bits_out(kind, moved);
        probes.push(builder.finish(
            format!("bits_{}", kind_name(kind)),
            false,
            Inputs::One,
            kind,
            result,
        ));
        // A spill and a reload in the allocated function only.
        let mut builder = Builder::new();
        let value = builder.float_in(0, kind, FT2);
        builder.frame_slots = 1;
        builder.emitted.push(MInst::SpillStore {
            src: value,
            slot: 0,
        });
        let clobber = builder.reg(class(kind), FT2);
        builder.emitted.push(MInst::SpillReload {
            dst: clobber,
            slot: 0,
        });
        builder.insts.push(MInst::Mov {
            dst: clobber,
            src: value,
        });
        let result = builder.bits_out(kind, clobber);
        probes.push(builder.finish(
            format!("spill_{}", kind_name(kind)),
            false,
            Inputs::One,
            kind,
            result,
        ));
    }
}

/// A store to a frame object and a load back at every alignment the kind
/// admits, through `align`-wide pieces when it is not natural.
fn memory_probes(probes: &mut Vec<Probe>) {
    for kind in [FloatKind::F32, FloatKind::F64] {
        let size: u64 = if kind == FloatKind::F32 { 4 } else { 8 };
        let (load, store) = if kind == FloatKind::F32 {
            (LoadKind::S, StoreKind::S)
        } else {
            (LoadKind::D, StoreKind::D)
        };
        for align in [0_u32, 1, 2, 4] {
            for offset in [0_i64, 1, 3] {
                if align != 0 && u64::from(align) > size {
                    continue;
                }
                // An access at `offset` claims `align`; an offset the claim
                // does not divide would be a false claim.
                if align > 1 && offset % i64::from(align) != 0 {
                    continue;
                }
                if align == 0 && offset % size as i64 != 0 {
                    continue;
                }
                let mut builder = Builder::new();
                let value = builder.float_in(0, kind, FT2);
                let slot = builder.reg(RegClass::Gpr64, A0 + 3);
                builder.push(MInst::FrameSlot {
                    dst: slot,
                    origin: 1_u64 << 40,
                    size: 16,
                    align: 8,
                });
                builder.push(MInst::Store {
                    src: value,
                    base: slot,
                    offset,
                    kind: store,
                    volatile: false,
                    align,
                    mask: None,
                    transport: false,
                });
                let back = builder.reg(class(kind), FT3);
                builder.push(MInst::Load {
                    dst: back,
                    base: slot,
                    offset,
                    kind: load,
                    volatile: false,
                    align,
                    mask: None,
                    transport: false,
                });
                let result = builder.bits_out(kind, back);
                probes.push(builder.finish(
                    format!("memory_{}_a{align}_o{offset}", kind_name(kind)),
                    false,
                    Inputs::One,
                    kind,
                    result,
                ));
            }
        }
    }
}

/// The `fflags` bits of a status.
fn flags(status: FpStatus) -> u64 {
    [
        (FpStatus::INEXACT, 1),
        (FpStatus::UNDERFLOW, 2),
        (FpStatus::OVERFLOW, 4),
        (FpStatus::DIV_BY_ZERO, 8),
        (FpStatus::INVALID, 16),
    ]
    .into_iter()
    .filter(|(flag, _)| status.contains(*flag))
    .fold(0, |bits, (_, bit)| bits | bit)
}

fn rounding(mode: usize) -> FpRounding {
    [
        FpRounding::NearestEven,
        FpRounding::TowardZero,
        FpRounding::Downward,
        FpRounding::Upward,
    ][mode]
}

fn input_sets(probe: &Probe) -> Vec<[u64; 3]> {
    let values: &[u64] = if probe.kind == FloatKind::F32 {
        &SINGLES
    } else {
        &DOUBLES
    };
    let third = &values[..10];
    match probe.inputs {
        Inputs::One => values.iter().map(|a| [*a, 0, 0]).collect(),
        Inputs::Two => values
            .iter()
            .flat_map(|a| values.iter().map(move |b| [*a, *b, 0]))
            .collect(),
        Inputs::Three => values
            .iter()
            .flat_map(|a| {
                values
                    .iter()
                    .flat_map(move |b| third.iter().map(move |c| [*a, *b, *c]))
            })
            .collect(),
        Inputs::Integers => INTEGERS.iter().map(|a| [*a, 0, 0]).collect(),
    }
}

/// What the interpreter gives for every mode and input of `probe`: the
/// result, and the flags of a strict operation.
fn expected(probe: &Probe) -> Vec<(u64, u64)> {
    let module = MModule {
        globals: Vec::new(),
        functions: vec![probe.source.clone()],
    };
    let modes = if probe.strict { 4 } else { 1 };
    let mut rows = Vec::new();
    for mode in 0..modes {
        for inputs in input_sets(probe) {
            let args: Vec<MirValue> = inputs.iter().map(|value| MirValue::Int(*value)).collect();
            let environment = FpEnvironment {
                rounding: rounding(mode),
                ..FpEnvironment::default()
            };
            let outcome = interpret_module_with_fp_environment(
                &module,
                &probe.name,
                &args,
                MirLimits::new(10_000),
                environment,
                &evocc_types::TargetDataLayout::riscv64_unknown_linux_gnu(),
            )
            .unwrap_or_else(|error| panic!("{} {inputs:x?}: {error:?}", probe.name));
            let [MirValue::Int(value)] = outcome.results[..] else {
                panic!("{}: {:?}", probe.name, outcome.results)
            };
            let status = if probe.strict {
                flags(outcome.world.fp_environment().flags)
            } else {
                0
            };
            rows.push((value, status));
        }
    }
    rows
}

fn driver(probes: &[Probe], symbols: &[String]) -> (String, usize) {
    let mut text = String::from("#include <stdint.h>\n#include <stdio.h>\n\n");
    for symbol in symbols {
        let _ = writeln!(text, "uint64_t {symbol}(uint64_t, uint64_t, uint64_t);");
    }
    text.push_str("\nstatic const struct { uint64_t (*f)(uint64_t, uint64_t, uint64_t); const char *name; unsigned strict; unsigned count; } probes[] = {\n");
    for (probe, symbol) in probes.iter().zip(symbols) {
        let _ = writeln!(
            text,
            "    {{{symbol}, \"{}\", {}, {}}},",
            probe.name,
            u8::from(probe.strict),
            input_sets(probe).len()
        );
    }
    text.push_str("};\n\nstatic const uint64_t inputs[][3] = {\n");
    for probe in probes {
        for [a, b, c] in input_sets(probe) {
            let _ = writeln!(text, "    {{{a:#x}ull, {b:#x}ull, {c:#x}ull}},");
        }
    }
    text.push_str("};\n\nstatic const uint64_t expected[][2] = {\n");
    let mut runs = 0;
    for probe in probes {
        for (value, status) in expected(probe) {
            let _ = writeln!(text, "    {{{value:#x}ull, {status:#x}ull}},");
            runs += 1;
        }
    }
    text.push_str(DRIVER_MAIN);
    (text, runs)
}

const DRIVER_MAIN: &str = r#"};

static unsigned long runs, failures;

static void check(unsigned i, unsigned mode, const uint64_t *in, const uint64_t *want)
{
    uint64_t got;
    unsigned fl;
    __asm__ volatile("fsrm %0" ::"r"(mode));
    __asm__ volatile("fsflags zero");
    got = probes[i].f(in[0], in[1], in[2]);
    __asm__ volatile("frflags %0" : "=r"(fl));
    __asm__ volatile("fsrm %0" ::"r"(0));
    runs++;
    if ((got != want[0] || (probes[i].strict && fl != want[1])) && ++failures <= 60)
        printf("FAIL %s mode %u (%#llx, %#llx, %#llx): %#llx flags %#x, interpreter %#llx flags %#llx\n",
               probes[i].name, mode, (unsigned long long)in[0], (unsigned long long)in[1],
               (unsigned long long)in[2], (unsigned long long)got, fl,
               (unsigned long long)want[0], (unsigned long long)want[1]);
}

int main(void)
{
    unsigned long input = 0, row = 0;
    for (unsigned i = 0; i < sizeof probes / sizeof *probes; i++) {
        unsigned modes = probes[i].strict ? 4 : 1;
        for (unsigned mode = 0; mode < modes; mode++)
            for (unsigned k = 0; k < probes[i].count; k++)
                check(i, mode, inputs[input + k], expected[row++]);
        input += probes[i].count;
    }
    printf("%lu runs, %lu failures\n", runs, failures);
    return failures != 0;
}
"#;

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

fn run_unit(name: &str, mut probes: Vec<Probe>) -> String {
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
                    lane::unit(&assembly_path, assembler, true),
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
    match lane.run(&cases) {
        Ok(_) => String::new(),
        Err(output) => format!("{}\n", lane::excerpt(&output, 8_000)),
    }
}

#[test]
fn every_scalar_floating_expansion_agrees_with_the_interpreter() {
    if let Some(reason) = lane::unavailable() {
        eprintln!("skipped: {reason}");
        return;
    }
    let mut failures = String::new();
    for (name, build) in [
        ("arithmetic", arithmetic_probes as fn(&mut Vec<Probe>)),
        ("conversions", conversion_probes),
        ("comparisons", comparison_probes),
        ("definedness", defined_probes),
        ("transport", transport_probes),
        ("memory", memory_probes),
    ] {
        let mut probes = Vec::new();
        build(&mut probes);
        assert!(!probes.is_empty(), "{name}");
        failures += &run_unit(&format!("floating-{name}"), probes);
    }
    assert!(failures.is_empty(), "{failures}");
}
