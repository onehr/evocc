//! The scalar floating-point forms of M3 (design Sections 3.10 and 4.8).
//!
//! `float` and `double` live in the low lanes of `xmm0` to `xmm13`; `xmm14`
//! is the emission scratch. Every arithmetic form keeps the left operand as
//! the first source, so the NaN that SSE2 returns is the one the model
//! (`FpModel::X86_64`) names. MXCSR is only read: the fixed profile admits
//! round-to-nearest with every exception masked, and a strict operation admits
//! any rounding mode of C (`environment_check`). A conversion to an integer is
//! the total operation of EvoIR: it tests the range itself, so `cvtt` never
//! sees the operands for which it returns the integer indefinite.

use std::fmt::Write as _;

use evocc_evoir::FloatingOp;
use evocc_types::{floating::FloatBits, FloatKind};

use super::Emitter;
use crate::{MInst, RegClass, VReg};

/// The `E3064` reason that a rejected environment leaves in `ud1l`.
pub(super) const ENVIRONMENT_TRAP: u64 = 3064;
/// MXCSR with every exception masked, round to nearest, no FZ and no DAZ.
const MXCSR_DEFAULT: u32 = 0x1f80;
/// DAZ, the six exception masks, the rounding field and FZ.
const FIXED_MASK: u32 = 0xffc0;
/// The same without the rounding field.
const STRICT_MASK: u32 = 0x9fc0;

const SCRATCH: &str = "%xmm14";

fn precision(kind: FloatKind) -> &'static str {
    if kind == FloatKind::F32 {
        "ss"
    } else {
        "sd"
    }
}

impl Emitter<'_> {
    /// The SSE spelling of a register.
    pub(super) fn xmm(&self, reg: VReg) -> String {
        format!(
            "%{}",
            super::regfile::SIMD128_VIEW.spell(self.allocated.assignment[&reg.id])
        )
    }

    /// The code that stops with `E3064` unless MXCSR is one that the profile
    /// admits. `r10` and the flags are the only registers written.
    pub(super) fn environment_check(&mut self, strict: bool) {
        let admitted = self.local_label();
        self.line("stmxcsr -4(%rsp)");
        self.line("movl -4(%rsp), %r10d");
        let mask = if strict { STRICT_MASK } else { FIXED_MASK };
        self.line(format!("andl $0x{mask:x}, %r10d"));
        self.line(format!("cmpl $0x{MXCSR_DEFAULT:x}, %r10d"));
        self.line(format!("je {admitted}"));
        self.line(format!("ud1l {ENVIRONMENT_TRAP}(%eax), %eax"));
        self.place_label(&admitted);
        if self.x87 {
            self.x87_environment_check(strict);
        }
    }

    /// `xmm14 := bits`, by way of `r10`.
    fn load_constant(&mut self, kind: FloatKind, bits: u128) {
        if kind == FloatKind::F32 {
            self.line(format!("movl $0x{bits:x}, %r10d"));
            self.line(format!("movd %r10d, {SCRATCH}"));
        } else {
            self.line(format!("movabsq $0x{bits:x}, %r10"));
            self.line(format!("movq %r10, {SCRATCH}"));
        }
    }

    /// A move or a zero in an SSE register, or a floating-point form.
    pub(super) fn floating(&mut self, inst: &MInst) -> Result<(), String> {
        match *inst {
            MInst::Mov { dst, src } => {
                if !src.class.is_simd() {
                    return Err("x86-64 moves a floating value only between SSE registers".into());
                }
                self.copy_float(src, &self.xmm(dst));
                return Ok(());
            }
            MInst::MovImm { dst, imm } => {
                if imm != 0 {
                    return Err("x86-64 loads only the zero constant into an SSE register".into());
                }
                let d = self.xmm(dst);
                self.line(format!("xorps {d}, {d}"));
                return Ok(());
            }
            _ => {}
        }
        let MInst::Floating {
            dst,
            op,
            kind,
            args,
            strict,
            integer_bits,
        } = inst
        else {
            unreachable!("the floating emitter receives only floating instructions")
        };
        let (dst, kind, strict) = (*dst, *kind, *strict);
        if kind == FloatKind::X87 || dst.class == RegClass::Simd128 {
            return self.x87_floating(inst);
        }
        if !matches!(kind, FloatKind::F32 | FloatKind::F64) {
            return Err(format!("x86-64 has no SSE2 form for {kind:?}"));
        }
        let s = precision(kind);
        use FloatingOp::*;
        match *op {
            Add | Sub | Mul | Div => {
                let mnemonic = format!("{}{s}", op.mnemonic());
                self.binary_float(&mnemonic, dst, args[0], args[1]);
            }
            Neg => {
                let sign = if kind == FloatKind::F32 {
                    1 << 31
                } else {
                    1 << 63
                };
                self.load_constant(kind, sign);
                let d = self.xmm(dst);
                self.copy_float(args[0], &d);
                self.line(format!("xorps {SCRATCH}, {d}"));
            }
            // `kind` is the format of the operand.
            Convert => {
                let mnemonic = if kind == FloatKind::F32 {
                    "cvtss2sd"
                } else {
                    "cvtsd2ss"
                };
                self.line(format!(
                    "{mnemonic} {}, {}",
                    self.xmm(args[0]),
                    self.xmm(dst)
                ));
            }
            FromSigned | FromUnsigned => self.integer_to_float(*op == FromSigned, dst, args[0], s),
            ToBits => {
                let (mnemonic, bits) = if kind == FloatKind::F32 {
                    ("movd", 32)
                } else {
                    ("movq", 64)
                };
                self.line(format!(
                    "{mnemonic} {}, {}",
                    self.xmm(args[0]),
                    self.reg(dst, bits)
                ));
            }
            FromBits => {
                let (mnemonic, bits) = if kind == FloatKind::F32 {
                    ("movd", 32)
                } else {
                    ("movq", 64)
                };
                self.line(format!(
                    "{mnemonic} {}, {}",
                    self.reg(args[0], bits),
                    self.xmm(dst)
                ));
            }
            Oeq | Une | Olt | Ole | Ogt | Oge | QuietOlt | QuietOle | QuietOgt | QuietOge => {
                self.compare_float(*op, dst, [args[0], args[1]], s);
            }
            ToIntDefined { width, signed } => {
                let (invalid, done) = (self.local_label(), self.local_label());
                self.defined(kind, args[0], dst, (width, signed), &invalid);
                self.line(format!("movl $1, {}", self.reg(dst, 32)));
                self.line(format!("jmp {done}"));
                self.place_label(&invalid);
                self.line(format!("xorl {0}, {0}", self.reg(dst, 32)));
                self.place_label(&done);
            }
            ToSigned | ToUnsigned => {
                let width = if *integer_bits == 0 {
                    dst.class.bit_width().unwrap_or(64)
                } else {
                    *integer_bits
                };
                self.float_to_integer(kind, (dst, args[0]), (*op == ToSigned, width, strict));
            }
            Fma | Constant(_) | ComplexMul { .. } | ComplexDiv { .. } => {
                return Err(format!("x86-64 refuses {op:?} before emission"));
            }
        }
        Ok(())
    }

    /// `movaps` unless the registers are equal.
    pub(super) fn copy_float(&mut self, from: VReg, to: &str) {
        let from = self.xmm(from);
        if from != to {
            self.line(format!("movaps {from}, {to}"));
        }
    }

    /// `d := n op m` with `n` the first source. A result that shares the
    /// register of `m` is built in the scratch register.
    fn binary_float(&mut self, mnemonic: &str, dst: VReg, lhs: VReg, rhs: VReg) {
        let (d, n, m) = (self.xmm(dst), self.xmm(lhs), self.xmm(rhs));
        if d == m && d != n {
            self.line(format!("movaps {n}, {SCRATCH}"));
            self.line(format!("{mnemonic} {m}, {SCRATCH}"));
            self.line(format!("movaps {SCRATCH}, {d}"));
        } else {
            self.copy_float(lhs, &d);
            self.line(format!("{mnemonic} {m}, {d}"));
        }
    }

    /// `d := (int)n`, exact for 32 bits and a sticky halving for an unsigned
    /// 64-bit value that has its top bit set. `rax` is free for that case.
    fn integer_to_float(&mut self, signed: bool, dst: VReg, src: VReg, s: &str) {
        let d = self.xmm(dst);
        let wide = src.class == RegClass::Gpr64;
        let convert = |width: u16| format!("cvtsi2{s}{} ", if width == 64 { "q" } else { "l" });
        if signed {
            let bits = if wide { 64 } else { 32 };
            self.line(format!("{}{}, {d}", convert(bits), self.reg(src, bits)));
        } else if !wide {
            self.line(format!("movl {}, %r10d", self.reg(src, 32)));
            self.line(format!("{}%r10, {d}", convert(64)));
        } else {
            let (negative, done) = (self.local_label(), self.local_label());
            let n = self.reg(src, 64);
            self.line(format!("movq {n}, %r10"));
            self.line("testq %r10, %r10");
            self.line(format!("js {negative}"));
            self.line(format!("{}%r10, {d}", convert(64)));
            self.line(format!("jmp {done}"));
            self.place_label(&negative);
            self.line("movq %r10, %rax");
            self.line("andl $1, %r10d");
            self.line("shrq %rax");
            self.line("orq %r10, %rax");
            self.line(format!("{}%rax, {d}", convert(64)));
            self.line(format!("add{s} {d}, {d}"));
            self.place_label(&done);
        }
    }

    /// The ordered and unordered predicates. `ucomis` raises INVALID for a
    /// signaling NaN only, `comis` for any NaN. Unordered sets ZF, PF and CF,
    /// so a predicate on `a > b` or `a >= b` of the swapped operands is false
    /// for it without a parity test; equality needs one.
    fn compare_float(&mut self, op: FloatingOp, dst: VReg, [a, b]: [VReg; 2], s: &str) {
        use FloatingOp::*;
        let (n, m) = (self.xmm(a), self.xmm(b));
        let d8 = self.reg(dst, 8);
        let quiet = matches!(op, Oeq | Une | QuietOlt | QuietOle | QuietOgt | QuietOge);
        let compare = if quiet { "ucomi" } else { "comi" };
        match op {
            Oeq | Une => {
                self.line(format!("{compare}{s} {m}, {n}"));
                let (first, parity, join) = if op == Oeq {
                    ("sete", "setnp", "andb")
                } else {
                    ("setne", "setp", "orb")
                };
                self.line(format!("{first} {d8}"));
                self.line(format!("{parity} %r10b"));
                self.line(format!("{join} %r10b, {d8}"));
            }
            Olt | QuietOlt | Ole | QuietOle => {
                self.line(format!("{compare}{s} {n}, {m}"));
                let condition = if matches!(op, Olt | QuietOlt) {
                    "seta"
                } else {
                    "setae"
                };
                self.line(format!("{condition} {d8}"));
            }
            _ => {
                self.line(format!("{compare}{s} {m}, {n}"));
                let condition = if matches!(op, Ogt | QuietOgt) {
                    "seta"
                } else {
                    "setae"
                };
                self.line(format!("{condition} {d8}"));
            }
        }
        self.line(format!("movzbl {d8}, {}", self.reg(dst, 32)));
    }

    /// Jump to `invalid` unless truncating `x` toward zero gives an integer
    /// of `width` bits, and raise no flag for a NaN: it is classified by its
    /// representation before any comparison sees it. `dst` is free until the
    /// result is written, so its 64-bit view holds the constant of the test.
    fn defined(
        &mut self,
        kind: FloatKind,
        x: VReg,
        dst: VReg,
        (width, signed): (u16, bool),
        invalid: &str,
    ) {
        let s = precision(kind);
        let n = self.xmm(x);
        if kind == FloatKind::F32 {
            self.line(format!("movd {n}, %r10d"));
            self.line("shll $1, %r10d");
            self.line("cmpl $0xff000000, %r10d");
        } else {
            self.line(format!("movq {n}, %r10"));
            self.line("shlq $1, %r10");
            self.line(format!(
                "movabsq $0xffe0000000000000, {}",
                self.reg(dst, 64)
            ));
            self.line(format!("cmpq {}, %r10", self.reg(dst, 64)));
        }
        self.line(format!("ja {invalid}"));
        let upper_exponent = width - u16::from(signed);
        let upper = FloatBits::parse(kind, &format!("0x1p{upper_exponent}")).unwrap();
        // Truncation reaches x when lower < x < upper; below the point where a
        // float has a fraction bit the bound -2^k - 1 is not a float, and x >=
        // -2^k says the same.
        let precision = if kind == FloatKind::F32 { 24 } else { 53 };
        let (lower, strict) = if !signed {
            (FloatBits::from_signed(kind, -1), true)
        } else if upper_exponent < precision {
            (
                FloatBits::from_signed(kind, -(1_i128 << upper_exponent) - 1),
                true,
            )
        } else {
            (upper.negated(), false)
        };
        self.load_constant(kind, upper.bits());
        self.line(format!("ucomi{s} {SCRATCH}, {n}"));
        self.line(format!("jae {invalid}"));
        self.load_constant(kind, lower.bits());
        self.line(format!("ucomi{s} {SCRATCH}, {n}"));
        self.line(format!("{} {invalid}", if strict { "jbe" } else { "jb" }));
    }

    /// The total conversion of EvoIR: the truncated integer where it has
    /// `width` bits, and zero where it has not. A strict conversion raises
    /// INVALID for the second case by dividing zero by zero, and `cvtt` raises
    /// INEXACT itself.
    fn float_to_integer(
        &mut self,
        kind: FloatKind,
        (dst, x): (VReg, VReg),
        (signed, width, strict): (bool, u16, bool),
    ) {
        let s = precision(kind);
        let (invalid, done) = (self.local_label(), self.local_label());
        self.defined(kind, x, dst, (width, signed), &invalid);
        let n = self.xmm(x);
        let wide = dst.class == RegClass::Gpr64;
        let d = self.reg(dst, if wide { 64 } else { 32 });
        if signed || !wide {
            // An unsigned value below 2^32 fits a signed 64-bit conversion.
            let (mnemonic, target) = if signed && !wide {
                ("l", self.reg(dst, 32))
            } else {
                ("q", self.reg(dst, 64))
            };
            self.line(format!("cvtt{s}2si{mnemonic} {n}, {target}"));
        } else {
            // From 2^63 on, the integer is the significand shifted into place.
            let (small, shift) = (
                self.local_label(),
                if kind == FloatKind::F32 { 40 } else { 11 },
            );
            self.load_constant(kind, FloatBits::parse(kind, "0x1p63").unwrap().bits());
            self.line(format!("ucomi{s} {SCRATCH}, {n}"));
            self.line(format!("jb {small}"));
            if kind == FloatKind::F32 {
                self.line(format!("movd {n}, {}", self.reg(dst, 32)));
            } else {
                self.line(format!("movq {n}, {d}"));
            }
            self.line(format!("shlq ${shift}, {d}"));
            self.line(format!("btsq $63, {d}"));
            self.line(format!("jmp {done}"));
            self.place_label(&small);
            self.line(format!("cvtt{s}2siq {n}, {d}"));
        }
        self.line(format!("jmp {done}"));
        self.place_label(&invalid);
        if strict {
            self.line(format!("xorps {SCRATCH}, {SCRATCH}"));
            self.line(format!("div{s} {SCRATCH}, {SCRATCH}"));
        }
        self.line(format!("xorl {0}, {0}", self.reg(dst, 32)));
        self.place_label(&done);
    }

    pub(super) fn place_label(&mut self, label: &str) {
        let _ = writeln!(self.text, "{label}:");
    }
}
