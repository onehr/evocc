//! Design Section 5.4 for the floating-point forms of M3. Each form is an
//! EvoMIR function with a chosen register assignment: its operands come from a
//! buffer, so the rows of a form share one function, and its result goes back
//! to the buffer. The assembly passes GNU as and the LLVM assembler. A static
//! program links it in the amd64 image and runs under `qemu-x86_64 -cpu qemu64`
//! in the arm64 image, never under Rosetta, which returns another NaN sign.
//! The program sets MXCSR, calls a function and compares the result bits and
//! the exception flags with the numbers that the model of EvoIR computes.
//!
//! QEMU 10.0.11 applies the x87 rule to SSE and picks the NaN of the larger
//! significand where the Intel SDM (Table 4-7) picks the first source operand,
//! so a pair of NaN operands with different bits is no row.

use evocc_evoir::FloatingOp;
use evocc_mir::isa::x86_64::emit::emit_function;
use evocc_mir::*;
use evocc_types::floating::{FiniteOp, FloatBits, FpModel, FpRounding, FpStatus};
use evocc_types::FloatKind;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::process::Command;

const X86: FpModel = FpModel::X86_64;
/// MXCSR rounding fields, and the `FpRounding` of each.
const ROUNDINGS: [FpRounding; 4] = [
    FpRounding::NearestEven,
    FpRounding::Downward,
    FpRounding::Upward,
    FpRounding::TowardZero,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Alias {
    Distinct,
    DestIsLeft,
    DestIsRight,
    SameOperand,
}

/// The shape of a form: the class of each operand and of the result.
#[derive(Clone, Copy)]
enum Value {
    Float(FloatKind),
    Integer { wide: bool },
}

impl Value {
    fn class(self) -> RegClass {
        match self {
            Self::Float(FloatKind::F32) => RegClass::Simd32,
            Self::Float(_) => RegClass::Simd64,
            Self::Integer { wide: false } => RegClass::Gpr32,
            Self::Integer { wide: true } => RegClass::Gpr64,
        }
    }

    fn bits(self) -> u32 {
        match self {
            Self::Float(FloatKind::F32) | Self::Integer { wide: false } => 32,
            _ => 64,
        }
    }
}

#[derive(Clone, Copy)]
struct Form {
    op: FloatingOp,
    kind: FloatKind,
    strict: bool,
    /// The width of a strict conversion to an integer.
    integer_bits: u16,
    inputs: [Option<Value>; 2],
    output: Value,
}

fn float(kind: FloatKind) -> Option<Value> {
    Some(Value::Float(kind))
}

impl Form {
    fn name(&self, alias: Alias) -> String {
        format!(
            "{}_{:?}_{}{}{}_{alias:?}",
            self.op.mnemonic().replace('.', "_"),
            self.kind,
            self.inputs[0].map_or(0, |v| v.bits()),
            self.output.bits(),
            if self.strict { "_strict" } else { "" },
        )
    }
}

/// The register of an operand (position 0 and 1) or of the result (position
/// 2). An integer operand stays out of `rax`, which an unsigned conversion
/// clobbers, and out of the base.
fn register(value: Value, alias: Alias, position: usize) -> u8 {
    match (value, position) {
        (Value::Float(_), 0) => 64,
        (Value::Float(_), 1) => 65,
        (Value::Float(_), _) => match alias {
            Alias::DestIsLeft => 64,
            Alias::DestIsRight => 65,
            _ => 66,
        },
        (Value::Integer { .. }, 2) => 2,
        (Value::Integer { .. }, _) => 1,
    }
}

/// The function of a form: `ev_data[0]` and `ev_data[1]` in, `ev_data[2]` out.
fn build(name: &str, form: &Form, alias: Alias) -> Allocated {
    let page = VReg::new(0, RegClass::Gpr64);
    let base = VReg::new(11, RegClass::Gpr64);
    let mut insts = vec![
        MInst::Adrp {
            dst: page,
            symbol: "ev_data".into(),
            kind: SymbolKind::Global,
        },
        MInst::AddPageOff {
            dst: base,
            src: page,
            symbol: "ev_data".into(),
            kind: SymbolKind::Global,
        },
    ];
    let mut assignment = BTreeMap::from([(0, 6), (11, 6)]);
    let mut operands = Vec::new();
    for (position, input) in form.inputs.iter().enumerate() {
        let Some(input) = input else { continue };
        // The same operand twice is one register.
        if alias == Alias::SameOperand && position == 1 {
            operands.push(operands[0]);
            continue;
        }
        let reg = VReg::new(1 + position as u32, input.class());
        assignment.insert(reg.id, register(*input, alias, position));
        insts.push(MInst::Load {
            align: 0,
            dst: reg,
            base,
            offset: 8 * position as i64,
            kind: match input.class() {
                RegClass::Simd32 => LoadKind::S,
                RegClass::Simd64 => LoadKind::D,
                RegClass::Gpr32 => LoadKind::W,
                _ => LoadKind::X,
            },
            volatile: false,
            mask: None,
            transport: false,
        });
        operands.push(reg);
    }
    let dst = VReg::new(10, form.output.class());
    assignment.insert(dst.id, register(form.output, alias, 2));
    insts.push(MInst::Floating {
        strict: form.strict,
        integer_bits: form.integer_bits,
        dst,
        op: form.op,
        kind: form.kind,
        args: operands,
    });
    insts.push(MInst::Store {
        align: 0,
        src: dst,
        base,
        offset: 16,
        kind: match dst.class {
            RegClass::Simd32 => StoreKind::S,
            RegClass::Simd64 => StoreKind::D,
            RegClass::Gpr32 => StoreKind::W,
            _ => StoreKind::X,
        },
        volatile: false,
        mask: None,
        transport: false,
    });
    let function = MFunction {
        name: name.into(),
        blocks: vec![MBlock {
            id: 0,
            args: vec![],
            insts,
            term: MTerm::Ret { values: vec![] },
        }],
    };
    let module = MModule {
        globals: vec![],
        functions: vec![function],
    };
    let function = parse_module(&render_module(&module))
        .unwrap()
        .functions
        .remove(0);
    validate_module(&MModule {
        globals: vec![],
        functions: vec![function.clone()],
    })
    .unwrap();
    let allocated = Allocated {
        name: name.into(),
        blocks: function.blocks.clone(),
        input: function,
        assignment,
        spilled: 0,
        frame_slots: 0,
        used_callee_saved: vec![],
        parameters: 0,
        outgoing: 0,
        indirect_result: false,
        internal: false,
    };
    verify_allocation_for(Target::LinuxX86_64, &allocated)
        .unwrap_or_else(|error| panic!("{name}: {error:?}"));
    allocated
}

/// The operand bits that probe each boundary of `kind`.
///
/// The first fourteen make the cross product of two operands: the zeros, the
/// units, the halves, the subnormals, the largest and the smallest normal
/// numbers, the infinities and the NaNs. The other six are the boundaries of
/// a conversion to an integer and of a rounding.
fn operands(kind: FloatKind) -> Vec<u64> {
    if kind == FloatKind::F32 {
        vec![
            0x0000_0000,
            0x8000_0000,
            0x3f80_0000,
            0xbf80_0000,
            0x3f00_0000,
            0x4020_0000,
            0x0000_0001,
            0x007f_ffff,
            0x0080_0000,
            0x7f7f_ffff,
            0x7f80_0000,
            0xff80_0000,
            0x7fc0_0000,
            0x7f80_0001,
            0xffc0_0042,
            0x0080_0001,
            0x4f00_0000,
            0x4b80_0001,
            0x3f7f_fffe,
            0x4eff_ffff,
        ]
    } else {
        vec![
            0x0000_0000_0000_0000,
            0x8000_0000_0000_0000,
            0x3ff0_0000_0000_0000,
            0xbff0_0000_0000_0000,
            0x3fe0_0000_0000_0000,
            0x4004_0000_0000_0000,
            0x0000_0000_0000_0001,
            0x000f_ffff_ffff_ffff,
            0x0010_0000_0000_0000,
            0x7fef_ffff_ffff_ffff,
            0x7ff0_0000_0000_0000,
            0xfff0_0000_0000_0000,
            0x7ff8_0000_0000_0000,
            0x7ff0_0000_0000_0001,
            0xfff8_0000_0000_0042,
            0x0010_0000_0000_0001,
            0x43e0_0000_0000_0000,
            0x41ef_ffff_ffe0_0000,
            0x4330_0000_0000_0001,
            0x3fef_ffff_ffff_fffe,
        ]
    }
}

/// The integers that probe each boundary of a 32- or 64-bit conversion.
fn integers(wide: bool) -> Vec<u64> {
    let mut values = vec![0, 1, 0xffff_ffff, 0x8000_0000, 0x7fff_ffff, 0x0100_0001, 3];
    if wide {
        values.extend([
            u64::MAX,
            1 << 63,
            (1 << 63) - 1,
            (1 << 53) + 1,
            0x0123_4567_89ab_cdef,
            0xffff_ffff_ffff_f800,
        ]);
    } else {
        values.extend([0xff00_00ff, 0x8000_0001]);
    }
    values
}

fn is_nan(kind: FloatKind, bits: u64) -> bool {
    FloatBits::from_bits(kind, u128::from(bits))
        .unwrap()
        .is_nan()
}

/// What a form computes, under the model: the bits of the result and the
/// exception flags.
fn expected(form: &Form, rounding: FpRounding, (a, b): (u64, u64)) -> (u64, FpStatus) {
    use FloatingOp::*;
    let kind = form.kind;
    let integer_input = matches!(form.inputs[0], Some(Value::Integer { .. }));
    let x = FloatBits::from_bits(kind, u128::from(if integer_input { 0 } else { a })).unwrap();
    let y = FloatBits::from_bits(kind, u128::from(b));
    let result = |value: FloatBits, status| (value.bits() as u64, status);
    match form.op {
        Add | Sub | Mul | Div => {
            let op = match form.op {
                Add => FiniteOp::Add,
                Sub => FiniteOp::Sub,
                Mul => FiniteOp::Mul,
                _ => FiniteOp::Div,
            };
            let done = x
                .target_binary_round_in(X86, y.unwrap(), op, rounding)
                .unwrap();
            result(done.value, done.status)
        }
        Neg => result(x.negated(), FpStatus::NONE),
        Convert => {
            let target = if kind == FloatKind::F32 {
                FloatKind::F64
            } else {
                FloatKind::F32
            };
            let done = x.target_convert_round_in(X86, target, rounding).unwrap();
            result(done.value, done.status)
        }
        FromSigned | FromUnsigned => {
            let Some(Value::Integer { wide }) = form.inputs[0] else {
                unreachable!()
            };
            let done = if form.op == FromSigned {
                let value = if wide {
                    a as i64
                } else {
                    i64::from(a as u32 as i32)
                };
                FloatBits::from_signed_round(form.output_kind(), i128::from(value), rounding)
            } else {
                let value = if wide { a } else { u64::from(a as u32) };
                FloatBits::from_unsigned_round(form.output_kind(), u128::from(value), rounding)
            };
            result(done.value, done.status)
        }
        ToSigned | ToUnsigned => {
            let width = if form.integer_bits == 0 {
                form.output.bits() as u16
            } else {
                form.integer_bits
            };
            let done = x.to_integer_status(width, form.op == ToSigned).unwrap();
            (
                done.value.unwrap_or(0) as u64 & mask(u32::from(width)),
                done.status,
            )
        }
        ToIntDefined { width, signed } => {
            let done = x.to_integer_status(width, signed).unwrap();
            (u64::from(done.value.is_some()), FpStatus::NONE)
        }
        ToBits | FromBits => (a & mask(form.output.bits()), FpStatus::NONE),
        Oeq | Une | Olt | Ole | Ogt | Oge | QuietOlt | QuietOle | QuietOgt | QuietOge => {
            let signaling = matches!(form.op, Olt | Ole | Ogt | Oge);
            let done = x.target_compare(y.unwrap(), signaling).unwrap();
            let order = done.value;
            let holds = match form.op {
                Oeq => order == Some(std::cmp::Ordering::Equal),
                Une => order != Some(std::cmp::Ordering::Equal),
                Olt | QuietOlt => order == Some(std::cmp::Ordering::Less),
                Ole | QuietOle => order.is_some_and(|o| o.is_le()),
                Ogt | QuietOgt => order == Some(std::cmp::Ordering::Greater),
                _ => order.is_some_and(|o| o.is_ge()),
            };
            (u64::from(holds), done.status)
        }
        other => unreachable!("{other:?} is no instruction of x86-64"),
    }
}

fn mask(bits: u32) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else {
        (1 << bits) - 1
    }
}

impl Form {
    /// Whether the rounding mode changes the result of the form.
    fn rounds(&self) -> bool {
        use FloatingOp::*;
        matches!(
            self.op,
            Add | Sub | Mul | Div | Convert | FromSigned | FromUnsigned
        )
    }

    /// The format of a floating result.
    fn output_kind(&self) -> FloatKind {
        match self.output {
            Value::Float(kind) => kind,
            Value::Integer { .. } => self.kind,
        }
    }
}

/// The bit of MXCSR that an exception flag sets.
fn mxcsr_flags(status: FpStatus) -> u32 {
    [
        (FpStatus::INVALID, 0x01),
        (FpStatus::DIV_BY_ZERO, 0x04),
        (FpStatus::OVERFLOW, 0x08),
        (FpStatus::UNDERFLOW, 0x10),
        (FpStatus::INEXACT, 0x20),
    ]
    .into_iter()
    .filter(|(flag, _)| status.contains(*flag))
    .map(|(_, bit)| bit)
    .sum()
}

struct Lane {
    assembly: String,
    declarations: String,
    functions: Vec<String>,
    rows: String,
    count: usize,
}

impl Lane {
    fn new() -> Self {
        Self {
            assembly: String::new(),
            declarations: String::new(),
            functions: Vec::new(),
            rows: String::new(),
            count: 0,
        }
    }

    /// One form in one aliasing class, with its rows.
    fn add(&mut self, form: Form, alias: Alias, pairs: &[(u64, u64)]) {
        let name = format!("fp_{}_{}", self.functions.len(), form.name(alias));
        let allocated = build(&name, &form, alias);
        self.assembly.push_str(&emit_function(&allocated).unwrap());
        writeln!(self.declarations, "extern void {name}(void);").unwrap();
        let index = self.functions.len();
        self.functions.push(name);
        let roundings = if form.strict && form.rounds() { 4 } else { 1 };
        // One operand twice is the same value twice.
        let pairs: Vec<(u64, u64)> = if alias == Alias::SameOperand {
            let mut same: Vec<_> = pairs.iter().map(|(a, _)| (*a, *a)).collect();
            same.dedup();
            same
        } else {
            pairs.to_vec()
        };
        for (rounding, mode) in ROUNDINGS.into_iter().enumerate().take(roundings) {
            for &(a, b) in &pairs {
                let (bits, status) = expected(&form, mode, (a, b));
                // A fixed operation promises nothing about the flags.
                let flags = if form.strict {
                    mxcsr_flags(status)
                } else {
                    0x100
                };
                writeln!(
                    self.rows,
                    "{{{index},{rounding},{a}ULL,{b}ULL,{bits}ULL,{}ULL,{flags}}},",
                    mask_of(&form)
                )
                .unwrap();
                self.count += 1;
            }
        }
    }

    fn run(self, label: &str) {
        let root =
            std::env::temp_dir().join(format!("evocc-x86-fp-{label}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("subject.s"),
            self.assembly + "\n.section .note.GNU-stack,\"\",@progbits\n",
        )
        .unwrap();
        let table = self
            .functions
            .iter()
            .map(|name| format!("{name},"))
            .collect::<String>();
        std::fs::write(
            root.join("driver.c"),
            format!(
                "#include <stdio.h>\n#include <stdint.h>\nuint64_t ev_data[4];\n{}\n\
                 static void (*const functions[])(void) = {{ {table} }};\n\
                 struct row {{ unsigned f, rc; uint64_t a, b, want, mask; unsigned flags; }};\n\
                 static const struct row rows[] = {{\n{}}};\n\
                 int main(void) {{\n  unsigned bad = 0;\n  \
                 for (unsigned i = 0; i < sizeof rows / sizeof rows[0]; i++) {{\n    \
                 const struct row *r = &rows[i];\n    \
                 unsigned set = 0x1f80 | (r->rc << 13), after;\n    \
                 ev_data[0] = r->a; ev_data[1] = r->b; ev_data[2] = 0xdeadbeefdeadbeefULL;\n    \
                 __asm__ volatile (\"ldmxcsr %0\" :: \"m\"(set));\n    \
                 functions[r->f]();\n    \
                 __asm__ volatile (\"stmxcsr %0\" : \"=m\"(after));\n    \
                 set = 0x1f80;\n    __asm__ volatile (\"ldmxcsr %0\" :: \"m\"(set));\n    \
                 uint64_t got = ev_data[2] & r->mask;\n    \
                 unsigned flags = after & 0x3d;\n    \
                 if (got != r->want || (r->flags != 0x100 && flags != r->flags)) {{\n      \
                 printf(\"FAIL f=%u rc=%u a=%016llx b=%016llx got=%016llx want=%016llx flags=%02x want=%02x\\n\", r->f, r->rc, (unsigned long long)r->a, (unsigned long long)r->b, (unsigned long long)got, (unsigned long long)r->want, flags, r->flags);\n      \
                 bad++;\n    }}\n  }}\n  \
                 printf(\"rows={} failed=%u\\n\", bad);\n  return bad != 0;\n}}\n",
                self.declarations, self.rows, self.count
            ),
        )
        .unwrap();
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
        let container = "/usr/local/bin/container";
        let built = Command::new(container)
            .args(["run", "--rm", "--platform", "linux/amd64", "--network", "none", "--cpus", "2", "--memory", "2G", "-v"])
            .arg(format!("{}:/work", root.display()))
            .args([
                "-w",
                "/work",
                "evo-nexlab-amd64:sealed",
                "sh",
                "-ec",
                "gcc-14 -c subject.s -o gnu.o; gcc-14 -O0 -c driver.c -o driver.o; \
                 gcc-14 -static driver.o gnu.o -o prog-gnu; gcc-14 -static driver.o llvm.o -o prog-llvm; \
                 objdump -d --no-show-raw-insn gnu.o > disassembly",
            ])
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}\n{}\nretained {}",
            String::from_utf8_lossy(&built.stdout),
            String::from_utf8_lossy(&built.stderr),
            root.display()
        );
        for program in ["prog-gnu", "prog-llvm"] {
            let ran = Command::new(container)
                .args([
                    "run",
                    "--rm",
                    "--platform",
                    "linux/arm64",
                    "--network",
                    "none",
                    "--cpus",
                    "2",
                    "--memory",
                    "2G",
                    "-v",
                ])
                .arg(format!("{}:/work", root.display()))
                .args([
                    "-w",
                    "/work",
                    "evo-riscv64-probe:20261028",
                    "qemu-x86_64",
                    "-cpu",
                    "qemu64",
                    &format!("./{program}"),
                ])
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&ran.stdout).into_owned();
            let failures: Vec<_> = stdout
                .lines()
                .filter(|l| l.starts_with("FAIL"))
                .take(20)
                .collect();
            assert!(
                ran.status.success() && stdout.contains(&format!("rows={} failed=0", self.count)),
                "{program}: {}\n{}\n{}\nretained {}",
                failures.join("\n"),
                stdout.lines().last().unwrap_or(""),
                String::from_utf8_lossy(&ran.stderr),
                root.display()
            );
        }
        println!(
            "{label}: forms={} rows={} GNU=PASS LLVM=PASS",
            self.functions.len(),
            self.count
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// The mask of the bits that a form defines in its result.
fn mask_of(form: &Form) -> u64 {
    let width = match form.op {
        FloatingOp::ToSigned | FloatingOp::ToUnsigned => {
            if form.integer_bits == 0 {
                form.output.bits() as u16
            } else {
                form.integer_bits
            }
        }
        FloatingOp::ToIntDefined { .. }
        | FloatingOp::Oeq
        | FloatingOp::Une
        | FloatingOp::Olt
        | FloatingOp::Ole
        | FloatingOp::Ogt
        | FloatingOp::Oge
        | FloatingOp::QuietOlt
        | FloatingOp::QuietOle
        | FloatingOp::QuietOgt
        | FloatingOp::QuietOge => 32,
        _ => form.output.bits() as u16,
    };
    mask(u32::from(width))
}

/// One operand and no second one.
fn singles(values: &[u64]) -> Vec<(u64, u64)> {
    values.iter().map(|value| (*value, 0)).collect()
}

/// The pairs of a kind, without a pair of different NaNs.
fn pairs(kind: FloatKind, values: &[u64]) -> Vec<(u64, u64)> {
    values
        .iter()
        .flat_map(|a| values.iter().map(move |b| (*a, *b)))
        .filter(|(a, b)| !(is_nan(kind, *a) && is_nan(kind, *b) && a != b))
        .collect()
}

#[test]
fn every_scalar_form_matches_sse2_under_qemu_in_each_aliasing_class() {
    let mut lane = Lane::new();
    for kind in [FloatKind::F32, FloatKind::F64] {
        let all = operands(kind);
        let core = &all[..14];
        let few: Vec<u64> = [0, 2, 5, 6, 9, 10, 12, 13]
            .iter()
            .map(|i| all[*i])
            .collect();
        for strict in [false, true] {
            for op in [
                FloatingOp::Add,
                FloatingOp::Sub,
                FloatingOp::Mul,
                FloatingOp::Div,
            ] {
                let form = Form {
                    op,
                    kind,
                    strict,
                    integer_bits: 0,
                    inputs: [float(kind), float(kind)],
                    output: Value::Float(kind),
                };
                lane.add(form, Alias::Distinct, &pairs(kind, core));
                for alias in [Alias::DestIsLeft, Alias::DestIsRight, Alias::SameOperand] {
                    lane.add(form, alias, &pairs(kind, &few));
                }
            }
            for op in [
                FloatingOp::Oeq,
                FloatingOp::Une,
                FloatingOp::Olt,
                FloatingOp::Ole,
                FloatingOp::Ogt,
                FloatingOp::Oge,
                FloatingOp::QuietOlt,
                FloatingOp::QuietOle,
                FloatingOp::QuietOgt,
                FloatingOp::QuietOge,
            ] {
                let form = Form {
                    op,
                    kind,
                    strict,
                    integer_bits: 0,
                    inputs: [float(kind), float(kind)],
                    output: Value::Integer { wide: false },
                };
                lane.add(form, Alias::Distinct, &pairs(kind, core));
            }
            let other = if kind == FloatKind::F32 {
                FloatKind::F64
            } else {
                FloatKind::F32
            };
            lane.add(
                Form {
                    op: FloatingOp::Convert,
                    kind,
                    strict,
                    integer_bits: 0,
                    inputs: [float(kind), None],
                    output: Value::Float(other),
                },
                Alias::Distinct,
                &singles(&all),
            );
            for wide in [false, true] {
                let width = if wide { 64 } else { 32 };
                for op in [FloatingOp::ToSigned, FloatingOp::ToUnsigned] {
                    let output = Value::Integer { wide };
                    let widths: &[u16] = if strict { &[0, 8] } else { &[0] };
                    for integer_bits in widths {
                        lane.add(
                            Form {
                                op,
                                kind,
                                strict,
                                integer_bits: if *integer_bits == 0 {
                                    if strict {
                                        width
                                    } else {
                                        0
                                    }
                                } else {
                                    *integer_bits
                                },
                                inputs: [float(kind), None],
                                output,
                            },
                            Alias::Distinct,
                            &singles(&all),
                        );
                    }
                }
                for op in [FloatingOp::FromSigned, FloatingOp::FromUnsigned] {
                    let values: Vec<(u64, u64)> =
                        integers(wide).into_iter().map(|v| (v, 0)).collect();
                    lane.add(
                        Form {
                            op,
                            kind,
                            strict,
                            integer_bits: 0,
                            inputs: [Some(Value::Integer { wide }), None],
                            output: Value::Float(kind),
                        },
                        Alias::Distinct,
                        &values,
                    );
                }
            }
        }
        // Forms that carry no status.
        for alias in [Alias::Distinct, Alias::DestIsLeft] {
            lane.add(
                Form {
                    op: FloatingOp::Neg,
                    kind,
                    strict: false,
                    integer_bits: 0,
                    inputs: [float(kind), None],
                    output: Value::Float(kind),
                },
                alias,
                &singles(&all),
            );
        }
        let wide = kind == FloatKind::F64;
        lane.add(
            Form {
                op: FloatingOp::ToBits,
                kind,
                strict: false,
                integer_bits: 0,
                inputs: [float(kind), None],
                output: Value::Integer { wide },
            },
            Alias::Distinct,
            &singles(&all),
        );
        lane.add(
            Form {
                op: FloatingOp::FromBits,
                kind,
                strict: false,
                integer_bits: 0,
                inputs: [Some(Value::Integer { wide }), None],
                output: Value::Float(kind),
            },
            Alias::Distinct,
            &singles(&all),
        );
        for width in [8, 32, 64] {
            for signed in [false, true] {
                lane.add(
                    Form {
                        op: FloatingOp::ToIntDefined { width, signed },
                        kind,
                        strict: false,
                        integer_bits: 0,
                        inputs: [float(kind), None],
                        output: Value::Integer { wide: false },
                    },
                    Alias::Distinct,
                    &singles(&all),
                );
            }
        }
    }
    lane.run("forms");
}

/// The boundary of tininess: the product rounds at full precision to the
/// minimum normal number, so SSE2 reports the inexact result alone.
#[test]
fn tininess_is_detected_after_rounding_under_qemu() {
    let mut lane = Lane::new();
    for (kind, pair) in [
        (FloatKind::F32, (0x0080_0001, 0x3f7f_fffe)),
        (
            FloatKind::F64,
            (0x0010_0000_0000_0001, 0x3fef_ffff_ffff_fffe),
        ),
    ] {
        lane.add(
            Form {
                op: FloatingOp::Mul,
                kind,
                strict: true,
                integer_bits: 0,
                inputs: [float(kind), float(kind)],
                output: Value::Float(kind),
            },
            Alias::Distinct,
            &[pair],
        );
    }
    lane.run("tininess");
}
