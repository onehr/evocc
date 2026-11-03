//! The x87 forms (`spec/evomir.md` Section 1.5, EvoIR 3.13.7). A `long double`
//! lives in a `simd128` register as its 80 bits, with zeros above them. The
//! x87 stack is empty before and after every form, except that a call which
//! returns an `f80` leaves it in `%st(0)` and `%st(1)` and a function pushes
//! its result there before it returns. A form moves its operands to the 64
//! bytes below `%rsp` (no call and no push comes between), runs the x87
//! instruction and moves the result back. It uses `%r10` and those bytes,
//! nothing else. Only instructions of the x86-64 baseline appear: no
//! `fisttp`, which is SSE3.

use evocc_evoir::FloatingOp;
use evocc_types::FloatKind;

use super::Emitter;
use crate::{MInst, RegClass, VReg};

/// The ten-byte image of the first operand and of the result. Its bytes 10 to
/// 15 are the 6 bytes at `-22` to `-17`.
const IMAGE: &str = "-32(%rsp)";
/// The 8 bytes from `-24`: cleared before a store, so that bytes 10 to 15 of
/// the image are zero.
const IMAGE_TAIL: &str = "-24(%rsp)";
const SECOND: &str = "-48(%rsp)";
/// A bound of a range test, a significand and an exponent word.
const BOUND: &str = "-64(%rsp)";
const BOUND_EXPONENT: &str = "-56(%rsp)";
/// An integer or a double in transit, and a float in transit.
const WORD: &str = "-16(%rsp)";
const WORD_HIGH: &str = "-12(%rsp)";
const SMALL: &str = "-8(%rsp)";
/// The control word as found, and with the rounding toward zero.
const SAVED: &str = "-4(%rsp)";
const TRUNCATING: &str = "-2(%rsp)";

/// The binary32 value of 2^64, which `fadds` adds to the signed reading of an
/// unsigned 64-bit integer.
const TWO_POW_64: u32 = 0x5f80_0000;

/// A bound of a conversion to an integer: the sign and exponent word, the
/// significand, and whether the value itself is out of range.
struct Bound {
    exponent: u16,
    significand: u64,
    strict: bool,
}

/// `[lower, upper]` of the values that truncate to a `width`-bit integer: `x`
/// is in range when `lower < x < upper`, or `lower <= x < upper` where the
/// bound `-2^k - 1` has more than the 64 bits of a significand.
fn bounds(width: u16, signed: bool) -> (Bound, Bound) {
    let power = |k: u16| 0x3fff + k;
    let top = 1u64 << 63;
    if !signed {
        let upper = Bound {
            exponent: power(width),
            significand: top,
            strict: true,
        };
        let lower = Bound {
            exponent: 0xbfff,
            significand: top,
            strict: true,
        };
        return (lower, upper);
    }
    let k = width - 1;
    let upper = Bound {
        exponent: power(k),
        significand: top,
        strict: true,
    };
    let lower = match k {
        0 => Bound {
            exponent: 0x8000 | power(1),
            significand: top,
            strict: true,
        },
        1..=63 => Bound {
            exponent: 0x8000 | power(k),
            significand: top | (1 << (63 - k)),
            strict: true,
        },
        _ => Bound {
            exponent: 0x8000 | power(k),
            significand: top,
            strict: false,
        },
    };
    (lower, upper)
}

impl Emitter<'_> {
    /// `movups register, at; fldt at`.
    fn x87_push(&mut self, register: VReg, at: &str) {
        self.line(format!("movups {}, {at}", self.xmm(register)));
        self.line(format!("fldt {at}"));
    }

    /// `st(0)` into `dst`, which holds the 80 bits and zeros above them.
    fn x87_pop(&mut self, dst: VReg) {
        self.line(format!("movq $0, {IMAGE_TAIL}"));
        self.line(format!("fstpt {IMAGE}"));
        self.line(format!("movups {IMAGE}, {}", self.xmm(dst)));
    }

    /// Push a constant of the x87 format from the scratch.
    fn x87_constant(&mut self, exponent: u16, significand: u64) {
        self.line(format!("movabsq $0x{significand:x}, %r10"));
        self.line(format!("movq %r10, {BOUND}"));
        self.line(format!("movw $0x{exponent:x}, {BOUND_EXPONENT}"));
        self.line(format!("fldt {BOUND}"));
    }

    /// The control word with the rounding toward zero in `TRUNCATING`.
    fn x87_truncate_on(&mut self) {
        self.line(format!("fnstcw {SAVED}"));
        self.line(format!("movzwl {SAVED}, %r10d"));
        self.line("orl $0xc00, %r10d");
        self.line(format!("movw %r10w, {TRUNCATING}"));
        self.line(format!("fldcw {TRUNCATING}"));
    }

    fn x87_truncate_off(&mut self) {
        self.line(format!("fldcw {SAVED}"));
    }

    /// The check of the control word of the x87: extended precision, round to
    /// nearest (anything for a strict operation) and every exception masked.
    pub(super) fn x87_environment_check(&mut self, strict: bool) {
        let admitted = self.local_label();
        self.line(format!("fnstcw {SAVED}"));
        self.line(format!("movzwl {SAVED}, %r10d"));
        self.line(format!(
            "andl $0x{:x}, %r10d",
            if strict { 0x33f } else { 0xf3f }
        ));
        self.line("cmpl $0x33f, %r10d");
        self.line(format!("je {admitted}"));
        self.line(format!(
            "ud1l {}(%eax), %eax",
            super::floating::ENVIRONMENT_TRAP
        ));
        self.place_label(&admitted);
    }

    /// A form with an x87 operand or result.
    pub(super) fn x87_floating(&mut self, inst: &MInst) -> Result<(), String> {
        use FloatingOp::*;
        let MInst::Floating {
            dst,
            op,
            kind,
            args,
            strict,
            integer_bits,
        } = inst
        else {
            unreachable!("the x87 emitter receives only floating instructions")
        };
        let (dst, kind) = (*dst, *kind);
        match *op {
            Add | Sub | Mul | Div => {
                // `st(1) := st(1) op st(0)` with the first operand pushed first.
                let mnemonic = match op {
                    Add => "faddp",
                    Sub => "fsubrp",
                    Mul => "fmulp",
                    _ => "fdivrp",
                };
                self.x87_push(args[0], IMAGE);
                self.x87_push(args[1], SECOND);
                self.line(format!("{mnemonic} %st, %st(1)"));
                self.x87_pop(dst);
            }
            Neg => {
                // The sign bit alone: no x87 instruction, so no quieting.
                self.line(format!("pextrw $4, {}, %r10d", self.xmm(args[0])));
                self.line("xorl $0x8000, %r10d");
                let d = self.xmm(dst);
                self.copy_float(args[0], &d);
                self.line(format!("pinsrw $4, %r10d, {d}"));
            }
            ToBits => {
                let source = self.xmm(args[0]);
                if *integer_bits == 64 {
                    self.line(format!("movq {source}, {}", self.reg(dst, 64)));
                } else {
                    self.line(format!("pextrw $4, {source}, {}", self.reg(dst, 32)));
                }
            }
            FromBits => {
                let d = self.xmm(dst);
                self.line(format!("movq {}, {d}", self.reg(args[0], 64)));
                self.line(format!("pinsrw $4, {}, {d}", self.reg(args[1], 32)));
            }
            Convert => self.x87_convert(kind, dst, args[0]),
            FromSigned | FromUnsigned => self.x87_from_integer(*op == FromSigned, dst, args[0]),
            Oeq | Une | Olt | Ole | Ogt | Oge | QuietOlt | QuietOle | QuietOgt | QuietOge => {
                self.x87_compare(*op, dst, [args[0], args[1]]);
            }
            ToIntDefined { width, signed } => {
                let (nan, invalid, done) =
                    (self.local_label(), self.local_label(), self.local_label());
                self.x87_defined(args[0], (width, signed), (&nan, &invalid));
                self.line("fstp %st(0)");
                self.line(format!("movl $1, {}", self.reg(dst, 32)));
                self.line(format!("jmp {done}"));
                self.place_label(&invalid);
                self.line("fstp %st(0)");
                self.place_label(&nan);
                self.line(format!("xorl {0}, {0}", self.reg(dst, 32)));
                self.place_label(&done);
            }
            ToSigned | ToUnsigned => {
                let width = if *integer_bits == 0 {
                    dst.class.bit_width().unwrap_or(64)
                } else {
                    *integer_bits
                };
                self.x87_to_integer((dst, args[0]), (*op == ToSigned, width, *strict));
            }
            Fma | Constant(_) | ComplexMul { .. } | ComplexDiv { .. } => {
                return Err(format!("x86-64 refuses {op:?} of an x87 value"));
            }
        }
        Ok(())
    }

    /// `kind` is the format of the operand.
    fn x87_convert(&mut self, kind: FloatKind, dst: VReg, source: VReg) {
        match (kind, dst.class) {
            (FloatKind::X87, RegClass::Simd128) => {
                let d = self.xmm(dst);
                self.copy_float(source, &d);
            }
            (FloatKind::X87, RegClass::Simd32) => {
                self.x87_push(source, IMAGE);
                self.line(format!("fstps {SMALL}"));
                self.line(format!("movss {SMALL}, {}", self.xmm(dst)));
            }
            (FloatKind::X87, _) => {
                self.x87_push(source, IMAGE);
                self.line(format!("fstpl {WORD}"));
                self.line(format!("movsd {WORD}, {}", self.xmm(dst)));
            }
            (FloatKind::F32, _) => {
                self.line(format!("movss {}, {SMALL}", self.xmm(source)));
                self.line(format!("flds {SMALL}"));
                self.x87_pop(dst);
            }
            _ => {
                self.line(format!("movsd {}, {WORD}", self.xmm(source)));
                self.line(format!("fldl {WORD}"));
                self.x87_pop(dst);
            }
        }
    }

    /// An integer of 32 or 64 bits converts exactly. The unsigned 64-bit value
    /// is read as a signed one and, if its top bit is set, gets 2^64 added.
    fn x87_from_integer(&mut self, signed: bool, dst: VReg, source: VReg) {
        let wide = source.class == RegClass::Gpr64;
        if wide {
            self.line(format!("movq {}, {WORD}", self.reg(source, 64)));
        } else {
            self.line(format!("movl {}, {WORD}", self.reg(source, 32)));
        }
        if signed {
            self.line(format!("fild{} {WORD}", if wide { "q" } else { "l" }));
        } else {
            if !wide {
                self.line(format!("movl $0, {WORD_HIGH}"));
            }
            self.line(format!("fildq {WORD}"));
            if wide {
                let done = self.local_label();
                let n = self.reg(source, 64);
                self.line(format!("testq {n}, {n}"));
                self.line(format!("jns {done}"));
                self.line(format!("movl $0x{TWO_POW_64:x}, {SMALL}"));
                self.line(format!("fadds {SMALL}"));
                self.place_label(&done);
            }
        }
        self.x87_pop(dst);
    }

    /// The ordered and unordered predicates. `fcomip` raises INVALID for any
    /// NaN, `fucomip` for a signaling NaN only. Unordered sets ZF, PF and CF.
    fn x87_compare(&mut self, op: FloatingOp, dst: VReg, [a, b]: [VReg; 2]) {
        use FloatingOp::*;
        let quiet = matches!(op, Oeq | Une | QuietOlt | QuietOle | QuietOgt | QuietOge);
        let compare = if quiet { "fucomip" } else { "fcomip" };
        let d8 = self.reg(dst, 8);
        // `a > b` and `a >= b` compare the other way round, as for SSE: the
        // unordered case is then false without a parity test.
        let swap = matches!(op, Ogt | Oge | QuietOgt | QuietOge);
        let (first, second) = if swap { (b, a) } else { (a, b) };
        self.x87_push(first, IMAGE);
        self.x87_push(second, SECOND);
        self.line(format!("{compare} %st(1), %st"));
        self.line("fstp %st(0)");
        match op {
            Oeq | Une => {
                let (equal, parity, join) = if op == Oeq {
                    ("sete", "setnp", "andb")
                } else {
                    ("setne", "setp", "orb")
                };
                self.line(format!("{equal} {d8}"));
                self.line(format!("{parity} %r10b"));
                self.line(format!("{join} %r10b, {d8}"));
            }
            Olt | QuietOlt | Ogt | QuietOgt => self.line(format!("seta {d8}")),
            _ => self.line(format!("setae {d8}")),
        }
        self.line(format!("movzbl {d8}, {}", self.reg(dst, 32)));
    }

    /// Jump to `nan` for an infinity or a NaN, and, with `x` on the x87 stack,
    /// to `invalid` for a finite value that does not truncate to an integer of
    /// `width` bits. The exponent decides the first case before any x87
    /// instruction sees the value, so a NaN raises no flag. On the fall-through
    /// path `x` is `st(0)`; on `invalid` it is still there, and on `nan` it is
    /// not.
    fn x87_defined(&mut self, x: VReg, (width, signed): (u16, bool), (nan, invalid): (&str, &str)) {
        self.line(format!("pextrw $4, {}, %r10d", self.xmm(x)));
        self.line("andl $0x7fff, %r10d");
        self.line("cmpl $0x7fff, %r10d");
        self.line(format!("je {nan}"));
        self.x87_push(x, IMAGE);
        let (lower, upper) = bounds(width, signed);
        // `fcomip` compares the bound with x: CF is set when the bound is below
        // x, ZF when they are equal.
        self.x87_constant(upper.exponent, upper.significand);
        self.line("fcomip %st(1), %st");
        self.line(format!("jbe {invalid}"));
        self.x87_constant(lower.exponent, lower.significand);
        self.line("fcomip %st(1), %st");
        self.line(format!(
            "{} {invalid}",
            if lower.strict { "jae" } else { "ja" }
        ));
    }

    /// The total conversion of EvoIR: the truncated integer where it has
    /// `width` bits, and zero where it has not. A strict conversion raises
    /// INVALID for the second case by dividing zero by zero; `fistp` raises
    /// INEXACT itself.
    fn x87_to_integer(
        &mut self,
        (dst, x): (VReg, VReg),
        (signed, width, strict): (bool, u16, bool),
    ) {
        let (nan, invalid, done) = (self.local_label(), self.local_label(), self.local_label());
        self.x87_defined(x, (width, signed), (&nan, &invalid));
        let wide = dst.class == RegClass::Gpr64;
        let d = self.reg(dst, if wide { 64 } else { 32 });
        let store = if signed && !wide { "l" } else { "q" };
        if signed || !wide || width < 64 {
            self.x87_truncated_store(store, &d, wide);
        } else {
            // From 2^63 on, subtract 2^63 first and set the top bit after.
            let small = self.local_label();
            self.x87_constant(0x3fff + 63, 1 << 63);
            self.line("fcomip %st(1), %st");
            self.line(format!("ja {small}"));
            self.x87_constant(0x3fff + 63, 1 << 63);
            self.line("fsubrp %st, %st(1)");
            self.x87_truncated_store("q", &d, true);
            self.line(format!("btsq $63, {d}"));
            self.line(format!("jmp {done}"));
            self.place_label(&small);
            self.x87_truncated_store("q", &d, true);
        }
        self.line(format!("jmp {done}"));
        self.place_label(&invalid);
        self.line("fstp %st(0)");
        self.place_label(&nan);
        if strict {
            self.line("fldz");
            self.line("fldz");
            self.line("fdivp %st, %st(1)");
            self.line("fstp %st(0)");
        }
        self.line(format!("xorl {0}, {0}", self.reg(dst, 32)));
        self.place_label(&done);
    }

    /// `fistp` with the rounding toward zero, into `d`.
    fn x87_truncated_store(&mut self, size: &str, d: &str, wide: bool) {
        self.x87_truncate_on();
        self.line(format!("fistp{size} {WORD}"));
        self.x87_truncate_off();
        self.line(format!("mov{} {WORD}, {d}", if wide { "q" } else { "l" }));
    }

    /// A load or a store of ten bytes at `base + offset`, with a displacement
    /// of 32 bits (the address of a larger one would take `%r10`).
    pub(super) fn ten_bytes(
        &mut self,
        register: VReg,
        (base, offset): (VReg, i64),
        access: (bool, bool),
    ) -> Result<(), String> {
        if i32::try_from(offset).is_err() || i32::try_from(offset + 8).is_err() {
            return Err("x86-64 accesses ten bytes at a displacement of 32 bits".into());
        }
        let base = self.reg(base, 64);
        let (low, high) = (
            format!("{offset}({base})"),
            format!("{}({base})", offset + 8),
        );
        self.x87_access(register, access, (&low, &high));
        Ok(())
    }

    /// A load or a store of ten bytes. A plain access moves the first eight
    /// bytes and the last two and never touches the x87, so every bit stays,
    /// also those of a signaling NaN and of an encoding that the x87 refuses.
    /// A volatile access is one `fldt` or `fstpt`, as GCC and Clang make it.
    fn x87_access(
        &mut self,
        register: VReg,
        (load, volatile): (bool, bool),
        (low, high): (&str, &str),
    ) {
        let x = self.xmm(register);
        match (load, volatile) {
            (true, false) => {
                self.line(format!("movq {low}, {x}"));
                self.line(format!("pinsrw $4, {high}, {x}"));
            }
            (true, true) => {
                self.line(format!("fldt {low}"));
                self.x87_pop(register);
            }
            (false, false) => {
                self.line(format!("movq {x}, {low}"));
                self.line(format!("pextrw $4, {x}, %r10d"));
                self.line(format!("movw %r10w, {high}"));
            }
            (false, true) => {
                self.x87_push(register, IMAGE);
                self.line(format!("fstpt {low}"));
            }
        }
    }

    /// The results of a call that returned in the x87 registers: `st(0)`, then
    /// `st(1)`, go to the registers of the results in order.
    pub(super) fn x87_results(&mut self, results: &[VReg]) {
        for result in results.iter().filter(|r| r.class == RegClass::Simd128) {
            if self.allocated.assignment.contains_key(&result.id) {
                self.x87_pop(*result);
            } else {
                self.line("fstp %st(0)");
            }
        }
    }

    /// Put the `f80` results of a function on the x87 stack, so that the first
    /// is `st(0)`.
    pub(super) fn x87_return(&mut self, values: &[VReg]) {
        for value in values.iter().rev().filter(|v| v.class == RegClass::Simd128) {
            self.x87_push(*value, IMAGE);
        }
    }
}

/// Whether the instruction runs the x87 or leaves a value on it.
pub(super) fn touches_x87(inst: &MInst) -> bool {
    match inst {
        MInst::Floating { kind, dst, .. } => {
            *kind == FloatKind::X87 || dst.class == RegClass::Simd128
        }
        MInst::Bl { symbol, .. } => matches!(
            symbol.as_str(),
            "__fixxfti"
                | "__fixunsxfti"
                | "__floattixf"
                | "__floatuntixf"
                | "__mulxc3"
                | "__divxc3"
                | "__extendhfxf2"
                | "__truncxfhf2"
        ),
        _ => false,
    }
}
