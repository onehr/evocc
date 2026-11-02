//! Design Section 5.4 for the x87 forms of M5a (EvoIR 3.13.7). Each form is an
//! EvoMIR function with a chosen register assignment: its operands come from
//! a buffer, so the rows of a form share one function, and its result goes
//! back to the buffer. An `f80` is a 16-byte value in an XMM register; the
//! buffer holds it as ten bytes and six bytes of padding. The assembly passes
//! GNU as and the LLVM assembler. A static program links it in the amd64
//! image and runs under `qemu-x86_64 -cpu qemu64` in the arm64 image, never
//! under Rosetta, which differs in the denormal-operand flag. The program
//! sets the control word of the x87 and MXCSR, calls a function and compares
//! the result bits and the exception flags with the numbers that the model of
//! EvoIR computes.

use evocc_evoir::FloatingOp;
use evocc_mir::isa::x86_64::emit::emit_function;
use evocc_mir::*;
use evocc_types::floating::{FiniteOp, FloatBits, FpModel, FpRounding, FpStatus};
use evocc_types::FloatKind;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::process::Command;

const X86: FpModel = FpModel::X86_64;
/// The rounding modes: nearest, down, up, toward zero.
const ROUNDINGS: [FpRounding; 4] = [
    FpRounding::NearestEven,
    FpRounding::Downward,
    FpRounding::Upward,
    FpRounding::TowardZero,
];

/// The shape of an operand or a result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Value {
    /// An `f80`, in a `simd128` register.
    X87,
    F32,
    F64,
    /// A `bits<32>` or a `bits<64>` in a general register.
    Int(u32),
    /// A `bits<1>` result, as `gpr32`.
    Flag,
}

impl Value {
    fn class(self) -> RegClass {
        match self {
            Self::X87 => RegClass::Simd128,
            Self::F32 => RegClass::Simd32,
            Self::F64 => RegClass::Simd64,
            Self::Int(64) => RegClass::Gpr64,
            Self::Int(_) | Self::Flag => RegClass::Gpr32,
        }
    }

    fn load(self) -> LoadKind {
        match self {
            Self::X87 => LoadKind::T,
            Self::F32 => LoadKind::S,
            Self::F64 => LoadKind::D,
            Self::Int(64) => LoadKind::X,
            Self::Int(_) | Self::Flag => LoadKind::W,
        }
    }

    fn store(self) -> StoreKind {
        match self {
            Self::X87 => StoreKind::T,
            Self::F32 => StoreKind::S,
            Self::F64 => StoreKind::D,
            Self::Int(64) => StoreKind::X,
            Self::Int(_) | Self::Flag => StoreKind::W,
        }
    }

    /// The bytes of the result that a row compares.
    fn mask(self) -> (u64, u64) {
        match self {
            Self::X87 => (u64::MAX, 0xffff),
            Self::F32 | Self::Int(32) | Self::Flag => (0xffff_ffff, 0),
            _ => (u64::MAX, 0),
        }
    }

    fn kind(self) -> Option<FloatKind> {
        match self {
            Self::X87 => Some(FloatKind::X87),
            Self::F32 => Some(FloatKind::F32),
            Self::F64 => Some(FloatKind::F64),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Form {
    op: FloatingOp,
    /// The format of the operation (`kind` of the instruction).
    kind: FloatKind,
    strict: bool,
    /// The width of a strict conversion to an integer.
    integer_bits: u16,
    inputs: [Option<Value>; 2],
    output: Value,
}

impl Form {
    fn name(&self, alias: Alias) -> String {
        format!(
            "{}_{:?}_{}{}{}_{alias:?}",
            self.op.mnemonic().replace('.', "_"),
            self.kind,
            self.inputs[0].map_or(String::new(), |v| format!("{v:?}")),
            self.output.class().bit_width().unwrap_or(0),
            if self.strict { "_strict" } else { "" },
        )
        .replace(['(', ')'], "")
    }

    /// Whether the rounding mode changes the result of the form.
    fn rounds(&self) -> bool {
        use FloatingOp::*;
        matches!(
            self.op,
            Add | Sub | Mul | Div | Convert | FromSigned | FromUnsigned
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Alias {
    Distinct,
    DestIsLeft,
    DestIsRight,
    SameOperand,
}

/// The register of an operand (position 0 and 1) or of the result (position
/// 2). A float register is above the 64, an integer one is not `rax`.
fn register(value: Value, alias: Alias, position: usize) -> u8 {
    match (value, position) {
        (Value::X87 | Value::F32 | Value::F64, 0) => 64,
        (Value::X87 | Value::F32 | Value::F64, 1) => 65,
        (Value::X87 | Value::F32 | Value::F64, _) => match alias {
            Alias::DestIsLeft => 64,
            Alias::DestIsRight => 65,
            _ => 66,
        },
        (_, 2) => 2,
        (_, _) => 1,
    }
}

/// The function of a form: the operands at offsets 0 and 16 of `ev_data`, the
/// result at offset 32.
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
            offset: 16 * position as i64,
            kind: input.load(),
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
        offset: 32,
        kind: form.output.store(),
        volatile: false,
        mask: None,
        transport: false,
    });
    finish(name, insts, assignment)
}

/// The module of one function, parsed back from its text, validated, and
/// allocated as the assignment says.
fn finish(name: &str, insts: Vec<MInst>, assignment: BTreeMap<u32, u8>) -> Allocated {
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

/// The `f80` operands that probe the formats: the zeros, the units, the
/// halves, the subnormals, the largest and the smallest normal numbers, the
/// infinities and the NaNs, then the halfway cases of a narrowing, and the
/// boundaries of a conversion to an integer.
fn x87_operands() -> Vec<u128> {
    vec![
        0x0000_0000_0000_0000_0000,
        0x8000_0000_0000_0000_0000,
        0x3fff_8000_0000_0000_0000,
        0xbfff_8000_0000_0000_0000,
        0x3ffe_8000_0000_0000_0000,
        0x4000_c000_0000_0000_0000,
        0x0000_0000_0000_0000_0001,
        0x0000_7fff_ffff_ffff_ffff,
        0x0001_8000_0000_0000_0000,
        0x7ffe_ffff_ffff_ffff_ffff,
        0x7fff_8000_0000_0000_0000,
        0xffff_8000_0000_0000_0000,
        0x7fff_c000_0000_0000_0000,
        0xffff_c000_0000_0000_0000,
        0x7fff_8000_0000_0000_0001,
        0xffff_c000_0000_0000_0042,
        // 1 + 2^-53 and 1 + 2^-24: a tie of the narrowing to f64 and to f32.
        0x3fff_8000_0000_0000_0400,
        0x3fff_8000_0080_0000_0000,
        // 2^63, 2^63 - 1, -2^63, -2^63 - 1, 2^64 - 1, 2^64, 2^32, 2^31 and -1.5.
        0x403e_8000_0000_0000_0000,
        0x403d_ffff_ffff_ffff_ffff,
        0xc03e_8000_0000_0000_0000,
        0xc03e_8000_0000_0000_0001,
        0x403e_ffff_ffff_ffff_ffff,
        0x403f_8000_0000_0000_0000,
        0x401f_8000_0000_0000_0000,
        0x401e_8000_0000_0000_0000,
        0xbfff_c000_0000_0000_0000,
        // Out of the range of a double and of a float.
        0x4400_8000_0000_0000_0000,
        0x3bff_8000_0000_0000_0000,
        0x37ff_8000_0000_0000_0000,
    ]
}

fn f32_operands() -> Vec<u128> {
    [
        0x0000_0000u32,
        0x8000_0000,
        0x3f80_0000,
        0xbf80_0000,
        0x0000_0001,
        0x007f_ffff,
        0x7f7f_ffff,
        0x7f80_0000,
        0xff80_0000,
        0x7fc0_0000,
        0x7f80_0001,
        0xffc0_0042,
    ]
    .map(u128::from)
    .to_vec()
}

fn f64_operands() -> Vec<u128> {
    [
        0x0000_0000_0000_0000u64,
        0x8000_0000_0000_0000,
        0x3ff0_0000_0000_0000,
        0xbff0_0000_0000_0000,
        0x0000_0000_0000_0001,
        0x000f_ffff_ffff_ffff,
        0x7fef_ffff_ffff_ffff,
        0x7ff0_0000_0000_0000,
        0xfff0_0000_0000_0000,
        0x7ff8_0000_0000_0000,
        0x7ff0_0000_0000_0001,
        0xfff8_0000_0000_0042,
    ]
    .map(u128::from)
    .to_vec()
}

/// The integers that probe each boundary of a 32- or 64-bit conversion.
fn integers(wide: bool) -> Vec<u128> {
    let mut values = vec![0, 1, 0xffff_ffff, 0x8000_0000, 0x7fff_ffff, 0x0100_0001, 3];
    if wide {
        values.extend([
            u64::MAX,
            1 << 63,
            (1 << 63) - 1,
            (1 << 53) + 1,
            0x0123_4567_89ab_cdef,
            0xffff_ffff_ffff_f800,
            0x8000_0000_0000_0001,
        ]);
    } else {
        values.extend([0xff00_00ff, 0x8000_0001]);
    }
    values.into_iter().map(u128::from).collect()
}

/// What a form computes, under the model: the bits of the result and the
/// exception flags.
fn expected(form: &Form, rounding: FpRounding, (a, b): (u128, u128)) -> (u128, FpStatus) {
    use FloatingOp::*;
    let input = |value: Option<Value>, bits| {
        value
            .and_then(Value::kind)
            .and_then(|kind| FloatBits::from_bits(kind, bits))
    };
    let x = input(form.inputs[0], a);
    let y = input(form.inputs[1], b);
    let result = |value: FloatBits, status| (value.bits(), status);
    match form.op {
        Add | Sub | Mul | Div => {
            let op = match form.op {
                Add => FiniteOp::Add,
                Sub => FiniteOp::Sub,
                Mul => FiniteOp::Mul,
                _ => FiniteOp::Div,
            };
            let done = x
                .unwrap()
                .target_binary_round_in(X86, y.unwrap(), op, rounding)
                .unwrap();
            result(done.value, done.status)
        }
        Neg => result(x.unwrap().negated(), FpStatus::NONE),
        Convert => {
            let target = form.output.kind().unwrap();
            let done = x
                .unwrap()
                .target_convert_round_in(X86, target, rounding)
                .unwrap();
            result(done.value, done.status)
        }
        FromSigned | FromUnsigned => {
            let Some(Value::Int(width)) = form.inputs[0] else {
                unreachable!()
            };
            let done = if form.op == FromSigned {
                let value = if width == 64 {
                    a as u64 as i64
                } else {
                    i64::from(a as u32 as i32)
                };
                FloatBits::from_signed_round(FloatKind::X87, i128::from(value), rounding)
            } else {
                let value = if width == 64 {
                    a as u64
                } else {
                    u64::from(a as u32)
                };
                FloatBits::from_unsigned_round(FloatKind::X87, u128::from(value), rounding)
            };
            result(done.value, done.status)
        }
        ToSigned | ToUnsigned => {
            let width = if form.integer_bits == 0 {
                form.output.class().bit_width().unwrap()
            } else {
                form.integer_bits
            };
            let done = x
                .unwrap()
                .to_integer_status(width, form.op == ToSigned)
                .unwrap();
            let bits = done.value.unwrap_or(0) & (u128::MAX >> (128 - u32::from(width)));
            // A conversion that raises no flag of its own: the inexact flag
            // is the one that C wants.
            (bits, done.status)
        }
        ToIntDefined { width, signed } => {
            let done = x.unwrap().to_integer_status(width, signed).unwrap();
            (u128::from(done.value.is_some()), FpStatus::NONE)
        }
        Oeq | Une | Olt | Ole | Ogt | Oge | QuietOlt | QuietOle | QuietOgt | QuietOge => {
            let signaling = matches!(form.op, Olt | Ole | Ogt | Oge);
            let done = x.unwrap().target_compare(y.unwrap(), signaling).unwrap();
            let order = done.value;
            let holds = match form.op {
                Oeq => order == Some(std::cmp::Ordering::Equal),
                Une => order != Some(std::cmp::Ordering::Equal),
                Olt | QuietOlt => order == Some(std::cmp::Ordering::Less),
                Ole | QuietOle => order.is_some_and(|o| o.is_le()),
                Ogt | QuietOgt => order == Some(std::cmp::Ordering::Greater),
                _ => order.is_some_and(|o| o.is_ge()),
            };
            (u128::from(holds), done.status)
        }
        other => unreachable!("{other:?} is no instruction of x87"),
    }
}

/// The bits of the x87 status word that an exception flag sets.
fn x87_flags(status: FpStatus) -> u32 {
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
    fn add(&mut self, form: Form, alias: Alias, pairs: &[(u128, u128)]) {
        let name = format!("x87_{}_{}", self.functions.len(), form.name(alias));
        let allocated = build(&name, &form, alias);
        self.assembly.push_str(&emit_function(&allocated).unwrap());
        writeln!(self.declarations, "extern void {name}(void);").unwrap();
        let index = self.functions.len();
        self.functions.push(name);
        let roundings = if form.strict && form.rounds() { 4 } else { 1 };
        // One operand twice is the same value twice.
        let pairs: Vec<(u128, u128)> = if alias == Alias::SameOperand {
            let mut same: Vec<_> = pairs.iter().map(|(a, _)| (*a, *a)).collect();
            same.dedup();
            same
        } else {
            pairs.to_vec()
        };
        let (mask_low, mask_high) = form.output.mask();
        for (rounding, mode) in ROUNDINGS.into_iter().enumerate().take(roundings) {
            for &(a, b) in &pairs {
                let (bits, status) = expected(&form, mode, (a, b));
                // A fixed operation promises nothing about the flags.
                let flags = if form.strict {
                    x87_flags(status)
                } else {
                    0x100
                };
                writeln!(
                    self.rows,
                    "{{{index},{rounding},{}ULL,{}ULL,{}ULL,{}ULL,{}ULL,{}ULL,{mask_low}ULL,{mask_high}ULL,{flags}}},",
                    a as u64,
                    (a >> 64) as u64,
                    b as u64,
                    (b >> 64) as u64,
                    bits as u64,
                    (bits >> 64) as u64,
                )
                .unwrap();
                self.count += 1;
            }
        }
    }

    /// The program: for each row it loads the control words, calls the
    /// function, reads the status words and compares.
    fn run(self, label: &str) {
        let root =
            std::env::temp_dir().join(format!("evocc-x86-x87-{label}-{}", std::process::id()));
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
                "#include <stdio.h>\n#include <stdint.h>\nuint64_t ev_data[8] __attribute__((aligned(16)));\n{}\n\
                 static void (*const functions[])(void) = {{ {table} }};\n\
                 struct row {{ unsigned f, rc; uint64_t a0, a1, b0, b1, w0, w1, m0, m1; unsigned flags; }};\n\
                 static const struct row rows[] = {{\n{}}};\n\
                 int main(void) {{\n  unsigned bad = 0;\n  \
                 for (unsigned i = 0; i < sizeof rows / sizeof rows[0]; i++) {{\n    \
                 const struct row *r = &rows[i];\n    \
                 unsigned set = 0x1f80 | (r->rc << 13); unsigned short cw = 0x37f | (r->rc << 10), status;\n    \
                 ev_data[0] = r->a0; ev_data[1] = r->a1; ev_data[2] = r->b0; ev_data[3] = r->b1;\n    \
                 ev_data[4] = 0xdeadbeefdeadbeefULL; ev_data[5] = 0xdeadbeefdeadbeefULL;\n    \
                 __asm__ volatile (\"ldmxcsr %0\" :: \"m\"(set));\n    \
                 __asm__ volatile (\"fnclex; fldcw %0\" :: \"m\"(cw));\n    \
                 functions[r->f]();\n    \
                 __asm__ volatile (\"fnstsw %0\" : \"=m\"(status));\n    \
                 cw = 0x37f; set = 0x1f80;\n    \
                 __asm__ volatile (\"fldcw %0\" :: \"m\"(cw));\n    \
                 __asm__ volatile (\"ldmxcsr %0\" :: \"m\"(set));\n    \
                 uint64_t g0 = ev_data[4] & r->m0, g1 = ev_data[5] & r->m1;\n    \
                 unsigned flags = status & 0x3d;\n    \
                 if (g0 != r->w0 || g1 != r->w1 || (r->flags != 0x100 && flags != r->flags)) {{\n      \
                 printf(\"FAIL f=%u rc=%u a=%04llx%016llx b=%04llx%016llx got=%04llx%016llx want=%04llx%016llx flags=%02x want=%02x\\n\", r->f, r->rc, (unsigned long long)r->a1, (unsigned long long)r->a0, (unsigned long long)r->b1, (unsigned long long)r->b0, (unsigned long long)g1, (unsigned long long)g0, (unsigned long long)r->w1, (unsigned long long)r->w0, flags, r->flags);\n      \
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
            let text = String::from_utf8_lossy(&ran.stdout);
            assert!(
                ran.status.success() && text.contains(&format!("rows={} failed=0", self.count)),
                "{label} {program}: {}\n{}\nretained {}",
                &text[..text.len().min(4000)],
                String::from_utf8_lossy(&ran.stderr),
                root.display()
            );
        }
        let disassembly = std::fs::read_to_string(root.join("disassembly")).unwrap();
        // The baseline of x86-64 has no `fisttp`, no AVX and no x87 instruction
        // that a later processor added to `cmov`.
        for forbidden in ["fisttp", "vmov", "vpinsr", "vpextr"] {
            assert!(!disassembly.contains(forbidden), "{label}: {forbidden}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

fn pairs(left: &[u128], right: &[u128]) -> Vec<(u128, u128)> {
    left.iter()
        .flat_map(|a| right.iter().map(move |b| (*a, *b)))
        .collect()
}

fn form(op: FloatingOp, kind: FloatKind, inputs: [Option<Value>; 2], output: Value) -> Form {
    Form {
        op,
        kind,
        strict: false,
        integer_bits: 0,
        inputs,
        output,
    }
}

fn strict(mut form: Form) -> Form {
    form.strict = true;
    form
}

#[test]
fn arithmetic_comparison_and_negation_follow_the_model() {
    use FloatingOp::*;
    let x87 = x87_operands();
    let both = pairs(&x87, &x87);
    let mut lane = Lane::new();
    let binary = |op| form(op, FloatKind::X87, [Some(Value::X87); 2], Value::X87);
    for op in [Add, Sub, Mul, Div] {
        for alias in [
            Alias::Distinct,
            Alias::DestIsLeft,
            Alias::DestIsRight,
            Alias::SameOperand,
        ] {
            lane.add(binary(op), alias, &both);
            lane.add(strict(binary(op)), alias, &both);
        }
    }
    let compare = |op| form(op, FloatKind::X87, [Some(Value::X87); 2], Value::Flag);
    for op in [
        Oeq, Une, Olt, Ole, Ogt, Oge, QuietOlt, QuietOle, QuietOgt, QuietOge,
    ] {
        lane.add(compare(op), Alias::Distinct, &both);
        lane.add(strict(compare(op)), Alias::Distinct, &both);
        lane.add(compare(op), Alias::SameOperand, &both);
    }
    let negate = form(Neg, FloatKind::X87, [Some(Value::X87), None], Value::X87);
    for alias in [Alias::Distinct, Alias::DestIsLeft] {
        lane.add(negate, alias, &both);
    }
    lane.run("arithmetic");
}

#[test]
fn conversions_between_the_formats_follow_the_model() {
    use FloatingOp::*;
    let x87 = x87_operands();
    let mut lane = Lane::new();
    for (to, wide) in [(Value::F32, &f32_operands()), (Value::F64, &f64_operands())] {
        // f80 to f32 or f64.
        let narrowing = form(Convert, FloatKind::X87, [Some(Value::X87), None], to);
        lane.add(narrowing, Alias::Distinct, &pairs(&x87, &[0]));
        lane.add(strict(narrowing), Alias::Distinct, &pairs(&x87, &[0]));
        // f32 or f64 to f80.
        let kind = to.kind().unwrap();
        let widening = form(Convert, kind, [Some(to), None], Value::X87);
        lane.add(widening, Alias::Distinct, &pairs(wide, &[0]));
        lane.add(strict(widening), Alias::Distinct, &pairs(wide, &[0]));
    }
    for width in [32, 64] {
        let integers = integers(width == 64);
        for op in [FromSigned, FromUnsigned] {
            let widening = form(
                op,
                FloatKind::X87,
                [Some(Value::Int(width)), None],
                Value::X87,
            );
            lane.add(widening, Alias::Distinct, &pairs(&integers, &[0]));
            lane.add(strict(widening), Alias::Distinct, &pairs(&integers, &[0]));
        }
        for op in [ToSigned, ToUnsigned] {
            let truncating = form(
                op,
                FloatKind::X87,
                [Some(Value::X87), None],
                Value::Int(width),
            );
            lane.add(truncating, Alias::Distinct, &pairs(&x87, &[0]));
            let mut checked = strict(truncating);
            checked.integer_bits = width as u16;
            lane.add(checked, Alias::Distinct, &pairs(&x87, &[0]));
        }
        for signed in [true, false] {
            let defined = form(
                ToIntDefined {
                    width: width as u16,
                    signed,
                },
                FloatKind::X87,
                [Some(Value::X87), None],
                Value::Flag,
            );
            lane.add(defined, Alias::Distinct, &pairs(&x87, &[0]));
        }
    }
    lane.run("conversions");
}

/// The bits of an `f80` as a pair of `gpr64`, and back; a load and a store of
/// the ten bytes, plain and volatile.
#[test]
fn bits_loads_and_stores_move_the_ten_bytes_and_keep_every_bit() {
    use FloatingOp::*;
    let x87 = x87_operands();
    // `to_bits` of the significand then `from_bits`: a round trip through two
    // general registers, which keeps a signaling NaN.
    let mut lane = Lane::new();
    let name = "x87_round_trip";
    let page = VReg::new(0, RegClass::Gpr64);
    let base = VReg::new(11, RegClass::Gpr64);
    let value = VReg::new(1, RegClass::Simd128);
    let (low, high) = (VReg::new(2, RegClass::Gpr64), VReg::new(3, RegClass::Gpr64));
    let back = VReg::new(10, RegClass::Simd128);
    let insts = vec![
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
        MInst::Load {
            align: 0,
            dst: value,
            base,
            offset: 0,
            kind: LoadKind::T,
            volatile: false,
            mask: None,
            transport: false,
        },
        MInst::Floating {
            strict: false,
            integer_bits: 64,
            dst: low,
            op: ToBits,
            kind: FloatKind::X87,
            args: vec![value],
        },
        MInst::Floating {
            strict: false,
            integer_bits: 16,
            dst: high,
            op: ToBits,
            kind: FloatKind::X87,
            args: vec![value],
        },
        MInst::Floating {
            strict: false,
            integer_bits: 0,
            dst: back,
            op: FromBits,
            kind: FloatKind::X87,
            args: vec![low, high],
        },
        MInst::Store {
            align: 0,
            src: back,
            base,
            offset: 32,
            kind: StoreKind::T,
            volatile: false,
            mask: None,
            transport: false,
        },
    ];
    let assignment = BTreeMap::from([(0, 6), (11, 6), (1, 64), (2, 1), (3, 2), (10, 65)]);
    let allocated = finish(name, insts, assignment);
    lane.assembly.push_str(&emit_function(&allocated).unwrap());
    writeln!(lane.declarations, "extern void {name}(void);").unwrap();
    lane.functions.push(name.into());
    for &a in &x87 {
        writeln!(
            lane.rows,
            "{{0,0,{}ULL,{}ULL,0ULL,0ULL,{}ULL,{}ULL,{}ULL,{}ULL,256}},",
            a as u64,
            (a >> 64) as u64,
            a as u64,
            (a >> 64) as u64,
            u64::MAX,
            0xffffu64,
        )
        .unwrap();
        lane.count += 1;
    }
    lane.run("bits");
}
