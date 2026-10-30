//! The RISC-V64 floating-point model (`FpModel::Riscv64`) against the F and D
//! instructions under QEMU (`docs/design/riscv64-linux.md`, Section 3.10).
//!
//! A C program runs each arithmetic, conversion and comparison instruction in
//! all four rounding modes on generated operands and prints the result bits
//! and the `fflags` it raised. This test generates the same operands, asks the
//! model for the same results and requires the two outputs to be equal.

#[path = "support/riscv64_lane.rs"]
mod lane;

use evocc_types::floating::{FiniteOp, FloatBits, FpModel, FpRounding, FpStatus};
use evocc_types::FloatKind;
use std::fmt::Write;

const SEED: u64 = 0x9e37_79b9_7f4a_7c15;
/// Generated operands per operation, rounding mode and format.
const PER_MODE: usize = 600;

const PROGRAM: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static uint64_t state = 0x9e3779b97f4a7c15ull;
static uint64_t next(void) {
  state ^= state << 13;
  state ^= state >> 7;
  state ^= state << 17;
  return state;
}

static const uint64_t special64[] = {
  0x0000000000000000ull, 0x8000000000000000ull, 0x0000000000000001ull, 0x8000000000000001ull,
  0x000fffffffffffffull, 0x0010000000000000ull, 0x0010000000000001ull, 0x3fe0000000000000ull,
  0x3feffffffffffffeull, 0x3fefffffffffffffull, 0x3ff0000000000000ull, 0x3ff0000000000001ull,
  0x4000000000000000ull, 0x4008000000000000ull, 0x7fefffffffffffffull, 0x7feffffffffffffeull,
  0x7ff0000000000000ull, 0xfff0000000000000ull, 0x7ff8000000000000ull, 0x7ff8000000000123ull,
  0xfff8000000000042ull, 0x7ff0000000000001ull, 0xfff0000000000123ull, 0x3ca0000000000000ull,
  0x3cb0000000000000ull, 0x0008000000000000ull, 0x0018000000000000ull, 0x7fe8000000000000ull,
};
static const uint32_t special32[] = {
  0x00000000u, 0x80000000u, 0x00000001u, 0x80000001u, 0x007fffffu, 0x00800000u, 0x00800001u,
  0x3f000000u, 0x3f7ffffeu, 0x3f7fffffu, 0x3f800000u, 0x3f800001u, 0x40000000u, 0x40400000u,
  0x7f7fffffu, 0x7f7ffffeu, 0x7f800000u, 0xff800000u, 0x7fc00000u, 0x7fc00123u, 0xffc00042u,
  0x7f800001u, 0xff800123u, 0x33800000u, 0x34000000u, 0x00400000u, 0x00c00000u, 0x7f000000u,
};
static const uint32_t exponents64[] = { 0, 1, 2, 3, 0x3fb, 0x3fe, 0x3ff, 0x400, 0x7fc, 0x7fd, 0x7fe, 0x7ff };
static const uint32_t exponents32[] = { 0, 1, 2, 3, 0x7b, 0x7e, 0x7f, 0x80, 0xfc, 0xfd, 0xfe, 0xff };

static uint64_t pick64(void) {
  uint64_t r = next();
  uint64_t sign = (r >> 40) & 1;
  uint64_t choice = r & 7;
  if (choice == 0) return special64[(r >> 3) % (sizeof special64 / sizeof *special64)];
  if (choice == 1) return next();
  uint64_t exponent = exponents64[(r >> 8) % 12];
  uint64_t m = next();
  uint64_t fraction;
  switch ((r >> 20) % 5) {
    case 0: fraction = 0; break;
    case 1: fraction = 1; break;
    case 2: fraction = 0xfffffffffffffull; break;
    case 3: fraction = 0x8000000000000ull; break;
    default: fraction = m & 0xfffffffffffffull; break;
  }
  return (sign << 63) | (exponent << 52) | fraction;
}
static uint32_t pick32(void) {
  uint64_t r = next();
  uint32_t sign = (r >> 40) & 1;
  uint64_t choice = r & 7;
  if (choice == 0) return special32[(r >> 3) % (sizeof special32 / sizeof *special32)];
  if (choice == 1) return (uint32_t)next();
  uint32_t exponent = exponents32[(r >> 8) % 12];
  uint64_t m = next();
  uint32_t fraction;
  switch ((r >> 20) % 5) {
    case 0: fraction = 0; break;
    case 1: fraction = 1; break;
    case 2: fraction = 0x7fffffu; break;
    case 3: fraction = 0x400000u; break;
    default: fraction = (uint32_t)m & 0x7fffffu; break;
  }
  return (sign << 31) | (exponent << 23) | fraction;
}

static inline void set_mode(unsigned mode) { __asm__ volatile("fsrm %0" ::"r"(mode)); }
static inline void clear_flags(void) { __asm__ volatile("fsflags zero"); }
static inline unsigned flags(void) { unsigned f; __asm__ volatile("frflags %0" : "=r"(f)); return f; }

#define DOUBLE(bits) ({ double d_; uint64_t b_ = (bits); memcpy(&d_, &b_, 8); d_; })
#define SINGLE(bits) ({ float f_; uint32_t b_ = (bits); memcpy(&f_, &b_, 4); f_; })
#define BITS_D(value) ({ double d_ = (value); uint64_t b_; memcpy(&b_, &d_, 8); b_; })
#define BITS_S(value) ({ float f_ = (value); uint32_t b_; memcpy(&b_, &f_, 4); (uint64_t)b_; })

#define LINE(tag, mode, a, b, c, result) \
  printf("%s %u %016llx %016llx %016llx %016llx %02x\n", tag, mode, \
         (unsigned long long)(a), (unsigned long long)(b), (unsigned long long)(c), \
         (unsigned long long)(result), flags())

#define BINARY_D(name, insn) \
  static void name(unsigned mode, uint64_t a, uint64_t b) { \
    double x = DOUBLE(a), y = DOUBLE(b), z; \
    set_mode(mode); clear_flags(); \
    __asm__ volatile(insn " %0, %1, %2" : "=f"(z) : "f"(x), "f"(y)); \
    uint64_t r = BITS_D(z); LINE(#name, mode, a, b, 0, r); }
#define BINARY_S(name, insn) \
  static void name(unsigned mode, uint32_t a, uint32_t b) { \
    float x = SINGLE(a), y = SINGLE(b), z; \
    set_mode(mode); clear_flags(); \
    __asm__ volatile(insn " %0, %1, %2" : "=f"(z) : "f"(x), "f"(y)); \
    uint64_t r = BITS_S(z); LINE(#name, mode, a, b, 0, r); }

BINARY_D(add_d, "fadd.d") BINARY_D(sub_d, "fsub.d") BINARY_D(mul_d, "fmul.d") BINARY_D(div_d, "fdiv.d")
BINARY_S(add_s, "fadd.s") BINARY_S(sub_s, "fsub.s") BINARY_S(mul_s, "fmul.s") BINARY_S(div_s, "fdiv.s")

static void fma_d(unsigned mode, uint64_t a, uint64_t b, uint64_t c) {
  double x = DOUBLE(a), y = DOUBLE(b), w = DOUBLE(c), z;
  set_mode(mode); clear_flags();
  __asm__ volatile("fmadd.d %0, %1, %2, %3" : "=f"(z) : "f"(x), "f"(y), "f"(w));
  uint64_t r = BITS_D(z); LINE("fma_d", mode, a, b, c, r);
}
static void fma_s(unsigned mode, uint32_t a, uint32_t b, uint32_t c) {
  float x = SINGLE(a), y = SINGLE(b), w = SINGLE(c), z;
  set_mode(mode); clear_flags();
  __asm__ volatile("fmadd.s %0, %1, %2, %3" : "=f"(z) : "f"(x), "f"(y), "f"(w));
  uint64_t r = BITS_S(z); LINE("fma_s", mode, a, b, c, r);
}
static void narrow(unsigned mode, uint64_t a) {
  double x = DOUBLE(a); float z;
  set_mode(mode); clear_flags();
  __asm__ volatile("fcvt.s.d %0, %1" : "=f"(z) : "f"(x));
  uint64_t r = BITS_S(z); LINE("narrow", mode, a, 0, 0, r);
}
static void widen(unsigned mode, uint32_t a) {
  float x = SINGLE(a); double z;
  set_mode(mode); clear_flags();
  __asm__ volatile("fcvt.d.s %0, %1" : "=f"(z) : "f"(x));
  uint64_t r = BITS_D(z); LINE("widen", mode, a, 0, 0, r);
}

#define COMPARE(name, insn, kind, convert) \
  static void name(uint64_t a, uint64_t b) { \
    kind x = convert(a), y = convert(b); uint64_t r; \
    set_mode(0); clear_flags(); \
    __asm__ volatile(insn " %0, %1, %2" : "=r"(r) : "f"(x), "f"(y)); \
    LINE(#name, 0, a, b, 0, r); }
COMPARE(eq_d, "feq.d", double, DOUBLE) COMPARE(lt_d, "flt.d", double, DOUBLE)
COMPARE(le_d, "fle.d", double, DOUBLE)
COMPARE(eq_s, "feq.s", float, SINGLE) COMPARE(lt_s, "flt.s", float, SINGLE)
COMPARE(le_s, "fle.s", float, SINGLE)

int main(void) {
  for (unsigned mode = 0; mode < 4; mode++) {
    for (unsigned i = 0; i < COUNT; i++) {
      uint64_t a = pick64(), b = pick64(), c = pick64();
      add_d(mode, a, b); sub_d(mode, a, b); mul_d(mode, a, b); div_d(mode, a, b);
      fma_d(mode, a, b, c); narrow(mode, a);
      uint32_t s = pick32(), t = pick32(), u = pick32();
      add_s(mode, s, t); sub_s(mode, s, t); mul_s(mode, s, t); div_s(mode, s, t);
      fma_s(mode, s, t, u); widen(mode, s);
    }
  }
  for (unsigned i = 0; i < COUNT; i++) {
    uint64_t a = pick64(), b = pick64();
    eq_d(a, b); lt_d(a, b); le_d(a, b);
    uint32_t s = pick32(), t = pick32();
    eq_s(s, t); lt_s(s, t); le_s(s, t);
  }
  return 0;
}
"#;

struct Generator(u64);

impl Generator {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn pick64(&mut self) -> u64 {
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
            2 => 0xfffffffffffff,
            3 => 0x8000000000000,
            _ => m & 0xfffffffffffff,
        };
        (sign << 63) | (exponent << 52) | fraction
    }

    fn pick32(&mut self) -> u32 {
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
            2 => 0x7fffff,
            3 => 0x400000,
            _ => (m as u32) & 0x7fffff,
        };
        (sign << 31) | (exponent << 23) | fraction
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

fn line(tag: &str, mode: u32, operands: [u64; 3], result: u64, status: FpStatus) -> String {
    format!(
        "{tag} {mode} {:016x} {:016x} {:016x} {result:016x} {:02x}\n",
        operands[0],
        operands[1],
        operands[2],
        flags(status)
    )
}

/// The output that the model predicts for the operands of `PROGRAM`.
fn expected(count: usize) -> String {
    use FpModel::Riscv64 as Model;
    let mut generator = Generator(SEED);
    let double = |bits: u64| FloatBits::from_bits(FloatKind::F64, u128::from(bits)).unwrap();
    let single = |bits: u32| FloatBits::from_bits(FloatKind::F32, u128::from(bits)).unwrap();
    let mut text = String::new();
    for mode in 0..4 {
        let round = rounding(mode);
        for _ in 0..count {
            let (a, b, c) = (generator.pick64(), generator.pick64(), generator.pick64());
            for (tag, op) in [
                ("add_d", FiniteOp::Add),
                ("sub_d", FiniteOp::Sub),
                ("mul_d", FiniteOp::Mul),
                ("div_d", FiniteOp::Div),
            ] {
                let result = double(a)
                    .target_binary_round_in(Model, double(b), op, round)
                    .unwrap();
                text += &line(
                    tag,
                    mode,
                    [a, b, 0],
                    result.value.bits() as u64,
                    result.status,
                );
            }
            let result = double(a)
                .target_fma_round_in(Model, double(b), double(c), round)
                .unwrap();
            text += &line(
                "fma_d",
                mode,
                [a, b, c],
                result.value.bits() as u64,
                result.status,
            );
            let result = double(a)
                .target_convert_round_in(Model, FloatKind::F32, round)
                .unwrap();
            text += &line(
                "narrow",
                mode,
                [a, 0, 0],
                result.value.bits() as u64,
                result.status,
            );
            let (s, t, u) = (generator.pick32(), generator.pick32(), generator.pick32());
            for (tag, op) in [
                ("add_s", FiniteOp::Add),
                ("sub_s", FiniteOp::Sub),
                ("mul_s", FiniteOp::Mul),
                ("div_s", FiniteOp::Div),
            ] {
                let result = single(s)
                    .target_binary_round_in(Model, single(t), op, round)
                    .unwrap();
                text += &line(
                    tag,
                    mode,
                    [s.into(), t.into(), 0],
                    result.value.bits() as u64,
                    result.status,
                );
            }
            let result = single(s)
                .target_fma_round_in(Model, single(t), single(u), round)
                .unwrap();
            text += &line(
                "fma_s",
                mode,
                [s.into(), t.into(), u.into()],
                result.value.bits() as u64,
                result.status,
            );
            let result = single(s)
                .target_convert_round_in(Model, FloatKind::F64, round)
                .unwrap();
            text += &line(
                "widen",
                mode,
                [s.into(), 0, 0],
                result.value.bits() as u64,
                result.status,
            );
        }
    }
    for _ in 0..count {
        let (a, b) = (generator.pick64(), generator.pick64());
        for (tag, quiet, ordered) in [
            ("eq_d", true, false),
            ("lt_d", false, false),
            ("le_d", false, true),
        ] {
            text += &compare(tag, FloatKind::F64, [a, b], quiet, ordered);
        }
        let (s, t) = (generator.pick32(), generator.pick32());
        for (tag, quiet, ordered) in [
            ("eq_s", true, false),
            ("lt_s", false, false),
            ("le_s", false, true),
        ] {
            text += &compare(tag, FloatKind::F32, [s.into(), t.into()], quiet, ordered);
        }
    }
    text
}

fn compare(tag: &str, kind: FloatKind, [a, b]: [u64; 2], quiet: bool, or_equal: bool) -> String {
    use std::cmp::Ordering::{Equal, Less};
    let value = |bits: u64| FloatBits::from_bits(kind, u128::from(bits)).unwrap();
    let result = value(a).target_compare(value(b), !quiet).unwrap();
    let holds = if quiet {
        result.value == Some(Equal)
    } else if or_equal {
        matches!(result.value, Some(Less | Equal))
    } else {
        result.value == Some(Less)
    };
    line(tag, 0, [a, b, 0], u64::from(holds), result.status)
}

#[test]
fn the_model_agrees_with_the_f_and_d_instructions_in_every_rounding_mode() {
    if let Some(reason) = lane::unavailable() {
        eprintln!("skipped: {reason}");
        return;
    }
    let lane = lane::Lane::new("riscv64_fp_model");
    let program = PROGRAM.replace("COUNT", &PER_MODE.to_string());
    let source = lane.write("model.c", &program);
    let expected = expected(PER_MODE);
    let output = lane.write("model.expected", &expected);
    let mut text = String::new();
    let _ = write!(text, "{{\"stdout_file\": {}}}", lane::json(&output));
    let case = lane::case(
        "model",
        &[format!(
            "{{\"path\": {}, \"flags\": [\"-O0\"]}}",
            lane::json(&source)
        )],
        &[],
        &text,
        120,
    );
    if let Err(output) = lane.run(&[case]) {
        panic!("the model and the instructions differ:\n{output}");
    }
}

const ADDER: &str = "\
func @add(%arg0: bits<64>, %arg1: bits<64>) -> (bits<64>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<64>, %v1: bits<64>):
    %v2 = fp.from_bits %v0 : f64
    %v3 = fp.from_bits %v1 : f64
    %v4 = fp.add %v2, %v3 : f64
    %v5 = fp.to_bits %v4 : bits<64>
    ret %v5
}

func @narrow(%arg0: bits<64>) -> (bits<32>) cc = target_default
    effects { reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false }
{
^entry(%v0: bits<64>):
    %v1 = fp.from_bits %v0 : f64
    %v2 = fp.convert %v1 : f32
    %v3 = fp.to_bits %v2 : bits<32>
    ret %v3
}
";

/// The machine interpreter takes the NaN rules from the target it runs for.
#[test]
fn the_interpreter_selects_the_model_by_target() {
    use evocc_evoir::parse_section9_module;
    use evocc_mir::{interp::interpret_module_with_target, lower_module, MirLimits, MirValue};
    use evocc_types::TargetDataLayout;

    let machine = lower_module(&parse_section9_module(ADDER.as_bytes()).unwrap()).unwrap();
    let quiet = 0x7ff8_0000_0000_0123;
    let one = 0x3ff0_0000_0000_0000;
    let run = |target: &TargetDataLayout, entry: &str, args: &[u64]| {
        let args: Vec<MirValue> = args.iter().map(|value| MirValue::Int(*value)).collect();
        let outcome =
            interpret_module_with_target(&machine, entry, &args, target, MirLimits::new(1_000))
                .unwrap();
        outcome.results
    };
    let riscv = TargetDataLayout::riscv64_unknown_linux_gnu();
    let aarch64 = TargetDataLayout::aarch64_unknown_linux_gnu();
    assert_eq!(
        run(&riscv, "add", &[quiet, one]),
        vec![MirValue::Int(0x7ff8_0000_0000_0000)]
    );
    assert_eq!(
        run(&aarch64, "add", &[quiet, one]),
        vec![MirValue::Int(quiet)]
    );
    assert_eq!(
        run(&riscv, "narrow", &[quiet]),
        vec![MirValue::Int(0x7fc0_0000)]
    );
    assert_eq!(
        run(&aarch64, "narrow", &[quiet]),
        vec![MirValue::Int(0x7fc0_0000)]
    );
    // The narrowing keeps the leading payload bits on AArch64.
    let leading = 0x7ff8_0000_2000_0000;
    assert_eq!(
        run(&aarch64, "narrow", &[leading]),
        vec![MirValue::Int(0x7fc0_0001)]
    );
    assert_eq!(
        run(&riscv, "narrow", &[leading]),
        vec![MirValue::Int(0x7fc0_0000)]
    );
}
