//! Binary128 operations on RISC-V64 (`docs/design/riscv64-linux.md`, Sections
//! 3.4 and 3.10), audited by operation. One C program runs each arithmetic
//! operation, conversion and comparison of `long double` in all four
//! rounding modes on generated operands and prints the bits of the result
//! and the `fflags` it raised. This test generates the same operands, asks
//! the RISC-V model for the same results, and requires three outputs to be
//! equal to it: GCC 14 with libgcc, and EvoCC with its libgcc calls, built
//! with GNU as and with the LLVM assembler. A second test covers the operands
//! that C gives no value to.

#[path = "../../evocc-mir/tests/support/riscv64_lane.rs"]
mod lane;

use std::cmp::Ordering::{self, Equal, Greater, Less};
use std::process::Command;

use evocc_types::floating::{FiniteOp, FloatBits, FpModel, FpRounding, FpStatus};
use evocc_types::FloatKind;

const SEED: u64 = 0x9e37_79b9_7f4a_7c15;
const COUNT: usize = 100;
const MODEL: FpModel = FpModel::Riscv64;

const SPECIAL: [(u64, u64); 24] = [
    (0x0000000000000000, 0x0000000000000000),
    (0x8000000000000000, 0x0000000000000000),
    (0x0000000000000000, 0x0000000000000001),
    (0x8000000000000000, 0x0000000000000001),
    (0x0000ffffffffffff, 0xffffffffffffffff),
    (0x0001000000000000, 0x0000000000000000),
    (0x0001000000000000, 0x0000000000000001),
    (0x3ffe000000000000, 0x0000000000000000),
    (0x3ffeffffffffffff, 0xffffffffffffffff),
    (0x3fff000000000000, 0x0000000000000000),
    (0x3fff000000000000, 0x0000000000000001),
    (0x4000000000000000, 0x0000000000000000),
    (0x4000800000000000, 0x0000000000000000),
    (0x7ffeffffffffffff, 0xffffffffffffffff),
    (0x7ffeffffffffffff, 0xfffffffffffffffe),
    (0x7fff000000000000, 0x0000000000000000),
    (0xffff000000000000, 0x0000000000000000),
    (0x7fff800000000000, 0x0000000000000000),
    (0x7fff800000000000, 0x0000000000000123),
    (0xffff800000000000, 0x0000000000000042),
    (0x7fff000000000000, 0x0000000000000001),
    (0xffff000000000000, 0x0000000000000123),
    (0x3f8e000000000000, 0x0000000000000000),
    (0x3f8f000000000000, 0x0000000000000000),
];
const EXPONENTS: [u64; 12] = [
    0, 1, 2, 3, 0x3f8e, 0x3ffe, 0x3fff, 0x4000, 0x7ffc, 0x7ffd, 0x7ffe, 0x7fff,
];

struct Generator(u64);

impl Generator {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// The fraction of a generated value: zero, one, all ones, the top bit
    /// or random. The result is `(high 48 bits, low 64 bits)`.
    fn fraction(&mut self, selector: u64) -> (u64, u64) {
        let low = self.next();
        let high = self.next() & 0xffff_ffff_ffff;
        match selector % 5 {
            0 => (0, 0),
            1 => (0, 1),
            2 => (0xffff_ffff_ffff, u64::MAX),
            3 => (0x8000_0000_0000, 0),
            _ => (high, low),
        }
    }

    fn pick(&mut self) -> u128 {
        let r = self.next();
        let sign = (r >> 40) & 1;
        match r & 7 {
            0 => {
                let (high, low) = SPECIAL[((r >> 3) % 24) as usize];
                return pair(high, low);
            }
            1 => {
                let low = self.next();
                let high = self.next();
                return pair(high, low);
            }
            _ => {}
        }
        let exponent = EXPONENTS[((r >> 8) % 12) as usize];
        let (high, low) = self.fraction(r >> 20);
        pair((sign << 63) | (exponent << 48) | high, low)
    }

    /// A value whose truncation fits `width` bits.
    fn pick_in_range(&mut self, width: u32, signed: bool) -> u128 {
        let r = self.next();
        let mut sign = if signed { (r >> 40) & 1 } else { 0 };
        let top = if signed { width - 2 } else { width - 1 };
        if r & 7 == 0 {
            return match (r >> 3) % 6 {
                0 => pair(
                    ((0x3fff + u64::from(top)) << 48) | 0xffff_ffff_ffff,
                    u64::MAX,
                ),
                1 => {
                    let high = if signed {
                        (1 << 63) | ((0x3fff + u64::from(width) - 1) << 48)
                    } else {
                        0x3fff << 48
                    };
                    pair(high, 0)
                }
                2 => 0,
                3 => pair(1 << 63, 0),
                4 => pair(0xbffe_0000_0000_0000, 0),
                _ if signed && width <= 112 => {
                    let bit = 1u128 << (112 - width);
                    pair(
                        (1 << 63) | ((0x3fff + u64::from(width) - 1) << 48) | (bit >> 64) as u64,
                        bit as u64,
                    )
                }
                _ => pair(0x3fff_0000_0000_0000, 0),
            };
        }
        // An exponent from 2^-2 up to the largest power that fits.
        let exponent = 0x3fff - 2 + (r >> 8) % u64::from(top + 3);
        let (high, low) = self.fraction(r >> 20);
        if exponent < 0x3fff {
            sign = (r >> 41) & 1;
        }
        pair((sign << 63) | (exponent << 48) | high, low)
    }

    fn pick_double(&mut self) -> u64 {
        const SPECIAL: [u64; 28] = [
            0x0000000000000000,
            0x8000000000000000,
            0x0000000000000001,
            0x8000000000000001,
            0x000fffffffffffff,
            0x0010000000000000,
            0x0010000000000001,
            0x3fe0000000000000,
            0x3feffffffffffffe,
            0x3fefffffffffffff,
            0x3ff0000000000000,
            0x3ff0000000000001,
            0x4000000000000000,
            0x4008000000000000,
            0x7fefffffffffffff,
            0x7feffffffffffffe,
            0x7ff0000000000000,
            0xfff0000000000000,
            0x7ff8000000000000,
            0x7ff8000000000123,
            0xfff8000000000042,
            0x7ff0000000000001,
            0xfff0000000000123,
            0x3ca0000000000000,
            0x3cb0000000000000,
            0x0008000000000000,
            0x0018000000000000,
            0x7fe8000000000000,
        ];
        const EXPONENTS: [u64; 12] = [
            0, 1, 2, 3, 0x3fb, 0x3fe, 0x3ff, 0x400, 0x7fc, 0x7fd, 0x7fe, 0x7ff,
        ];
        let r = self.next();
        let sign = (r >> 40) & 1;
        match r & 7 {
            0 => return SPECIAL[((r >> 3) % 28) as usize],
            1 => return self.next(),
            _ => {}
        }
        let exponent = EXPONENTS[((r >> 8) % 12) as usize];
        let m = self.next();
        let fraction = match (r >> 20) % 5 {
            0 => 0,
            1 => 1,
            2 => 0xf_ffff_ffff_ffff,
            3 => 0x8_0000_0000_0000,
            _ => m & 0xf_ffff_ffff_ffff,
        };
        (sign << 63) | (exponent << 52) | fraction
    }

    fn pick_single(&mut self) -> u32 {
        const SPECIAL: [u32; 28] = [
            0x00000000, 0x80000000, 0x00000001, 0x80000001, 0x007fffff, 0x00800000, 0x00800001,
            0x3f000000, 0x3f7ffffe, 0x3f7fffff, 0x3f800000, 0x3f800001, 0x40000000, 0x40400000,
            0x7f7fffff, 0x7f7ffffe, 0x7f800000, 0xff800000, 0x7fc00000, 0x7fc00123, 0xffc00042,
            0x7f800001, 0xff800123, 0x33800000, 0x34000000, 0x00400000, 0x00c00000, 0x7f000000,
        ];
        const EXPONENTS: [u32; 12] = [0, 1, 2, 3, 0x7b, 0x7e, 0x7f, 0x80, 0xfc, 0xfd, 0xfe, 0xff];
        let r = self.next();
        let sign = ((r >> 40) & 1) as u32;
        match r & 7 {
            0 => return SPECIAL[((r >> 3) % 28) as usize],
            1 => return self.next() as u32,
            _ => {}
        }
        let exponent = EXPONENTS[((r >> 8) % 12) as usize];
        let m = self.next();
        let fraction = match (r >> 20) % 5 {
            0 => 0,
            1 => 1,
            2 => 0x7f_ffff,
            3 => 0x40_0000,
            _ => (m as u32) & 0x7f_ffff,
        };
        (sign << 31) | (exponent << 23) | fraction
    }
}

fn pair(high: u64, low: u64) -> u128 {
    (u128::from(high) << 64) | u128::from(low)
}

/// The integer operand of a conversion: a word shifted right by a random
/// count, or its complement.
fn shifted(value: u64, selector: u64) -> u64 {
    let m = value >> (selector % 64);
    if (selector >> 6) & 1 == 1 {
        !m
    } else {
        m
    }
}

/// The `fflags` bits of a status: NX, UF, OF, DZ and NV in bits 0 to 4.
fn flags(status: FpStatus) -> u32 {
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

fn rounding(mode: u32) -> FpRounding {
    [
        FpRounding::NearestEven,
        FpRounding::TowardZero,
        FpRounding::Downward,
        FpRounding::Upward,
    ][mode as usize]
}

fn quad(bits: u128) -> FloatBits {
    FloatBits::from_bits(FloatKind::F128, bits).unwrap()
}

fn line(tag: &str, mode: u32, operands: [u128; 3], result: u128, status: FpStatus) -> String {
    format!(
        "{tag} {mode} {:032x} {:032x} {:032x} {result:032x} {:02x}\n",
        operands[0],
        operands[1],
        operands[2],
        flags(status)
    )
}

/// `a OP b`, `a OP b + c` and the other operations of one rounding mode.
fn arithmetic(text: &mut String, mode: u32, (a, b, c): (u128, u128, u128)) {
    let round = rounding(mode);
    for (tag, op) in [
        ("add_q", FiniteOp::Add),
        ("sub_q", FiniteOp::Sub),
        ("mul_q", FiniteOp::Mul),
        ("div_q", FiniteOp::Div),
    ] {
        let result = quad(a)
            .target_binary_round_in(MODEL, quad(b), op, round)
            .unwrap();
        *text += &line(tag, mode, [a, b, 0], result.value.bits(), result.status);
    }
    let result = quad(a)
        .target_fma_round_in(MODEL, quad(b), quad(c), round)
        .unwrap();
    *text += &line("fma_q", mode, [a, b, c], result.value.bits(), result.status);
    *text += &line(
        "neg_q",
        mode,
        [a, 0, 0],
        quad(a).negated().bits(),
        FpStatus::NONE,
    );
}

fn conversions(text: &mut String, mode: u32, g: &mut Generator, a: u128) {
    let round = rounding(mode);
    let s = g.pick_single();
    let result = FloatBits::from_bits(FloatKind::F32, u128::from(s))
        .unwrap()
        .target_convert_round_in(MODEL, FloatKind::F128, round)
        .unwrap();
    *text += &line(
        "ext_s",
        mode,
        [s.into(), 0, 0],
        result.value.bits(),
        result.status,
    );
    let d = g.pick_double();
    let result = FloatBits::from_bits(FloatKind::F64, u128::from(d))
        .unwrap()
        .target_convert_round_in(MODEL, FloatKind::F128, round)
        .unwrap();
    *text += &line(
        "ext_d",
        mode,
        [d.into(), 0, 0],
        result.value.bits(),
        result.status,
    );
    for (tag, kind) in [("trunc_s", FloatKind::F32), ("trunc_d", FloatKind::F64)] {
        let result = quad(a).target_convert_round_in(MODEL, kind, round).unwrap();
        *text += &line(tag, mode, [a, 0, 0], result.value.bits(), result.status);
    }
    // The integer operands of the six conversions from an integer.
    let (w0, w1) = (g.next(), g.next());
    let n = pair(w1, w0);
    let lo = shifted(w0, w1);
    let hi = shifted(w1, w0 >> 7);
    let wide = pair(hi, lo);
    for (tag, result) in [
        (
            "from_i32",
            FloatBits::from_signed_round(FloatKind::F128, i128::from(lo as u32 as i32), round),
        ),
        (
            "from_u32",
            FloatBits::from_unsigned_round(FloatKind::F128, u128::from(lo as u32), round),
        ),
        (
            "from_i64",
            FloatBits::from_signed_round(FloatKind::F128, i128::from(lo as i64), round),
        ),
        (
            "from_u64",
            FloatBits::from_unsigned_round(FloatKind::F128, u128::from(lo), round),
        ),
        (
            "from_i128",
            FloatBits::from_signed_round(FloatKind::F128, wide as i128, round),
        ),
        (
            "from_u128",
            FloatBits::from_unsigned_round(FloatKind::F128, wide, round),
        ),
    ] {
        *text += &line(tag, mode, [n, 0, 0], result.value.bits(), result.status);
    }
    for (tag, width, signed) in [
        ("to_i32", 32, true),
        ("to_u32", 32, false),
        ("to_i64", 64, true),
        ("to_u64", 64, false),
        ("to_i128", 128, true),
        ("to_u128", 128, false),
    ] {
        let operand = g.pick_in_range(width, signed);
        let result = quad(operand)
            .to_integer_status(width as u16, signed)
            .unwrap();
        let value = result.value.expect("an operand in range");
        *text += &line(tag, mode, [operand, 0, 0], value, result.status);
    }
}

/// `a == b`, `a < b` and the quiet comparisons, in round-to-nearest.
fn comparisons(text: &mut String, a: u128, b: u128) {
    let ordered = |signaling: bool| quad(a).target_compare(quad(b), signaling).unwrap();
    let quiet = ordered(false);
    let signaling = ordered(true);
    let holds = |ordering: Option<Ordering>, wanted: &[Ordering]| {
        u128::from(ordering.is_some_and(|found| wanted.contains(&found)))
    };
    for (tag, result, wanted, negate) in [
        ("eq_q", &quiet, &[Equal][..], false),
        ("ne_q", &quiet, &[Equal][..], true),
        ("lt_q", &signaling, &[Less][..], false),
        ("le_q", &signaling, &[Less, Equal][..], false),
        ("gt_q", &signaling, &[Greater][..], false),
        ("ge_q", &signaling, &[Greater, Equal][..], false),
    ] {
        let value = holds(result.value, wanted) ^ u128::from(negate);
        *text += &line(tag, 0, [a, b, 0], value, result.status);
    }
    for (tag, wanted) in [
        ("isless_q", &[Less][..]),
        ("islessequal_q", &[Less, Equal][..]),
        ("isgreater_q", &[Greater][..]),
        ("isgreaterequal_q", &[Greater, Equal][..]),
    ] {
        *text += &line(tag, 0, [a, b, 0], holds(quiet.value, wanted), quiet.status);
    }
}

/// The output that the model predicts for the operands of the program.
fn expected() -> String {
    let mut g = Generator(SEED);
    let mut text = String::new();
    for mode in 0..4 {
        for _ in 0..COUNT {
            let (a, b, c) = (g.pick(), g.pick(), g.pick());
            arithmetic(&mut text, mode, (a, b, c));
            conversions(&mut text, mode, &mut g, a);
        }
    }
    for _ in 0..COUNT {
        let (a, b) = (g.pick(), g.pick());
        comparisons(&mut text, a, b);
    }
    text
}

/// The RISC-V64 assembly the driver writes for `source`.
fn assembly(source: &std::path::Path) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_evocc"))
        .env_remove("EVOCC_SYSROOT")
        .args([
            "--error-format=short",
            "--emit=asm",
            "-nostdinc",
            "--target=riscv64-unknown-linux-gnu",
        ])
        .arg(source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}: {}",
        source.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn the_model_gcc_and_evocc_agree_on_every_binary128_operation() {
    if let Some(reason) = lane::unavailable() {
        println!("skipped={reason}");
        return;
    }
    let lane = lane::Lane::new("riscv64_quad");
    let root = lane::root();
    let source = root.join("tests/riscv64/model/quadops.c");
    let output = lane.write("quadops.expected", &expected());
    let expect = format!("{{\"stdout_file\": {}}}", lane::json(&output));
    let mut cases = vec![lane::case_timed(
        "quadops-gcc",
        (
            &[format!(
                "{{\"path\": {}, \"flags\": [\"-O0\"]}}",
                lane::json(&lane.repository("tests/riscv64/model/quadops.c"))
            )],
            &[],
        ),
        &["-lm"],
        (&expect, 120),
    )];
    let unit = lane.write("quadops.s", &assembly(&source));
    for assembler in ["gnu", "llvm"] {
        cases.push(lane::case_timed(
            &format!("quadops-evocc-{assembler}"),
            (&[lane::unit(&unit, assembler, true)], &[]),
            &["-lm"],
            (&expect, 120),
        ));
    }
    if let Err(output) = lane.run(&cases) {
        panic!(
            "the model and the libgcc helpers differ:\n{}",
            lane::excerpt(&output, 20_000)
        );
    }
}

/// The EvoIR conversion of binary128 to an integer is total. Where truncation
/// has no value of the width, the result is zero, and a strict conversion
/// raises INVALID. The helper sees an operand only where its result fits. C has
/// no source for these operands, so a module in the textual form carries the
/// functions and a C driver calls them.
const TOTAL_WIDTHS: [(&str, u32, bool); 6] = [
    ("to_s32", 32, true),
    ("to_u32", 32, false),
    ("to_s64", 64, true),
    ("to_u64", 64, false),
    ("to_s128", 128, true),
    ("to_u128", 128, false),
];

fn total_module() -> String {
    const EFFECTS: &str = "effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=FENV, may_trap=false, may_unwind=false }";
    let mut text = String::new();
    for (name, width, signed) in TOTAL_WIDTHS {
        let op = if signed { "to_signed" } else { "to_unsigned" };
        text += &format!(
            "func @{name}(%arg0: f128, %arg1: mem<all>, %arg2: world) -> (bits<{width}>, mem<all>, world) cc = target_default\n    {}\n{{\n^entry(%v0: f128, %v1: mem<all>, %v2: world):\n    (%v3, %v4) = fp.strict.{op} %v2, %v0 : bits<{width}>\n    ret %v3, %v1, %v4\n}}\n\n",
            EFFECTS.replace("FENV", "true")
        );
    }
    text += &format!(
        "func @fixed_s32(%arg0: f128, %arg1: mem<all>, %arg2: world) -> (bits<32>, mem<all>, world) cc = target_default\n    {}\n{{\n^entry(%v0: f128, %v1: mem<all>, %v2: world):\n    %v3 = fp.to_signed %v0 : bits<32>\n    ret %v3, %v1, %v2\n}}\n",
        EFFECTS.replace("FENV", "false")
    );
    text
}

/// `2^exponent` as a binary128 pattern.
fn power(exponent: i32) -> u128 {
    u128::from((0x3fff + exponent) as u32) << 112
}

/// The largest binary128 value below `2^exponent`.
fn below(exponent: i32) -> u128 {
    power(exponent - 1) | ((1u128 << 112) - 1)
}

/// Operands around every edge of the six widths, and those with no value.
fn total_operands() -> Vec<u128> {
    const NEGATIVE: u128 = 1 << 127;
    let mut operands = vec![
        0,
        NEGATIVE,
        power(-1),
        NEGATIVE | power(-1),
        power(0),
        NEGATIVE | power(0),
        power(0) | (1 << 111),
        below(0),
        NEGATIVE | below(0),
        1,
        NEGATIVE | 1,
        0x7fff_0000_0000_0000_0000_0000_0000_0000,
        0xffff_0000_0000_0000_0000_0000_0000_0000,
        0x7fff_8000_0000_0000_0000_0000_0000_0123,
        0xffff_8000_0000_0000_0000_0000_0000_0000,
        0x7fff_0000_0000_0000_0000_0000_0000_0001,
        0x7ffe_ffff_ffff_ffff_ffff_ffff_ffff_ffff,
        power(16000),
        NEGATIVE | power(16000),
    ];
    for width in [32, 64, 128] {
        // A signed width ends at 2^(width-1), and an unsigned one at 2^width.
        for exponent in [width - 1, width] {
            operands.push(power(exponent));
            operands.push(below(exponent));
            operands.push(NEGATIVE | power(exponent));
            operands.push(NEGATIVE | below(exponent));
            // The smallest step past the power, and half a unit past it.
            operands.push(NEGATIVE | power(exponent) | (1u128 << (112 - exponent).max(0) as u32));
            if exponent < 112 {
                operands.push(NEGATIVE | power(exponent) | (1u128 << (111 - exponent) as u32));
            }
        }
    }
    operands
}

#[test]
fn a_conversion_without_a_value_is_zero_and_a_strict_one_raises_invalid() {
    if let Some(reason) = lane::unavailable() {
        println!("skipped={reason}");
        return;
    }
    let lane = lane::Lane::new("riscv64_quad_total");
    let module = evocc_evoir::parse_section9_module(total_module().as_bytes()).unwrap();
    let assembly =
        evocc_mir::compile_module_for(evocc_mir::Target::LinuxRiscv64, &module, &|_| true)
            .unwrap_or_else(|stop| panic!("{}: {}", stop.component(), stop.detail()));
    let unit = lane.write("total.s", &assembly);
    let operands = total_operands();
    let mut driver = String::from(
        "#pragma STDC FENV_ACCESS ON\nint printf(const char *, ...);\nint feclearexcept(int);\nint fetestexcept(int);\ntypedef unsigned long u64;\ntypedef unsigned __int128 u128;\ntypedef union { long double q; u64 w[2]; } Quad;\nint to_s32(long double);\nunsigned to_u32(long double);\nlong to_s64(long double);\nu64 to_u64(long double);\n__int128 to_s128(long double);\nu128 to_u128(long double);\nint fixed_s32(long double);\nstatic const u64 operands[][2] = {\n",
    );
    for operand in &operands {
        driver += &format!(
            "    {{ {:#x}ul, {:#x}ul }},\n",
            (operand >> 64) as u64,
            *operand as u64
        );
    }
    driver += "};\n";
    driver += "#define LINE(name, call) { Quad a; a.w[1] = operands[i][0]; a.w[0] = operands[i][1]; feclearexcept(31); u128 r = (u128)(call); unsigned f = (unsigned)fetestexcept(31); printf(\"%s %016lx%016lx %016lx%016lx %02x\\n\", name, a.w[1], a.w[0], (u64)(r >> 64), (u64)r, f); }\n";
    driver += "#define VALUE(name, call) { Quad a; a.w[1] = operands[i][0]; a.w[0] = operands[i][1]; u128 r = (u128)(call); printf(\"%s %016lx%016lx %016lx%016lx 00\\n\", name, a.w[1], a.w[0], (u64)(r >> 64), (u64)r); }\n";
    driver += "int main(void) {\n    for (unsigned i = 0; i < sizeof operands / sizeof *operands; i++) {\n";
    for (name, _, _) in TOTAL_WIDTHS {
        driver += &format!("        LINE(\"{name}\", {name}(a.q))\n");
    }
    driver += "        VALUE(\"fixed_s32\", fixed_s32(a.q))\n    }\n    return 0;\n}\n";
    let driver = lane.write("total_driver.c", &driver);
    let mut expected = String::new();
    for operand in &operands {
        for (name, width, signed) in TOTAL_WIDTHS {
            let result = quad(*operand)
                .to_integer_status(width as u16, signed)
                .unwrap();
            let (value, status) = match result.value {
                Some(value) => (value, result.status),
                None => (0, FpStatus::INVALID),
            };
            expected += &format!("{name} {operand:032x} {value:032x} {:02x}\n", flags(status));
        }
        // A fixed conversion promises no flags; the program prints none.
        let result = quad(*operand).to_integer_status(32, true).unwrap();
        let value = result.value.unwrap_or(0);
        expected += &format!("fixed_s32 {operand:032x} {value:032x} 00\n");
    }
    let output = lane.write("total.expected", &expected);
    let expect = format!("{{\"stdout_file\": {}}}", lane::json(&output));
    let cases: Vec<String> = ["gnu", "llvm"]
        .into_iter()
        .map(|assembler| {
            lane::case_timed(
                &format!("total-{assembler}"),
                (
                    &[
                        lane::unit(&unit, assembler, true),
                        format!(
                            "{{\"path\": {}, \"flags\": [\"-O0\"]}}",
                            lane::json(&driver)
                        ),
                    ],
                    &[],
                ),
                &["-lm"],
                (&expect, 60),
            )
        })
        .collect();
    if let Err(output) = lane.run(&cases) {
        panic!("{}", lane::excerpt(&output, 6_000));
    }
}
