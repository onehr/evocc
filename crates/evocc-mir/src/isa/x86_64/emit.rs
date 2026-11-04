use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::{conditions::Family, regfile};
use crate::emit::CodegenOptions;
use crate::{
    Allocated, BinOp, CarryOp, Cond, ExtOp, FlagOp, FramePlace, LoadKind, MInst, MTerm, RegClass,
    StoreKind, Target, UnaryOp, VReg, WideMul, Width,
};

fn suffix(bits: u16) -> &'static str {
    match bits {
        8 => "b",
        16 => "w",
        32 => "l",
        64 => "q",
        _ => unreachable!(),
    }
}

fn physical(number: u8, bits: u16) -> String {
    let view = match bits {
        8 => regfile::GPR8_VIEW,
        16 => regfile::GPR16_VIEW,
        32 => regfile::GPR32_VIEW,
        64 => regfile::GPR64_VIEW,
        _ => unreachable!(),
    };
    format!("%{}", view.spell(number))
}

mod assembly;
mod floating;
mod frame;
mod memory;
mod vector;
mod x87;

/// What the unit emitter knows about one function besides its code: the
/// frame, the symbols that need indirection and the placement of the function.
struct FunctionEnv<'a> {
    frame: crate::emit::Frame,
    indirect: &'a BTreeSet<(crate::SymbolKind, &'a str)>,
    alignment: u32,
    weak: bool,
    patchable_entry: Option<(u16, u16)>,
}

pub fn emit_function(allocated: &Allocated) -> Result<String, String> {
    emit_function_in(
        allocated,
        FunctionEnv {
            frame: crate::emit::frame_of_for(Target::LinuxX86_64, allocated),
            indirect: &BTreeSet::new(),
            alignment: 1,
            weak: false,
            patchable_entry: None,
        },
    )
}

/// The emission of the unit emitter. `place` is the alignment, the weakness
/// and the patchable entry of the function. `context` is the symbols with
/// indirection, the code generation options and whether the function keeps a
/// canary.
pub(crate) fn emit_function_for<'a>(
    allocated: &Allocated,
    place: (u32, bool, Option<(u16, u16)>),
    context: (
        &'a BTreeSet<(crate::SymbolKind, &'a str)>,
        &CodegenOptions,
        bool,
    ),
) -> Result<String, String> {
    let (alignment, weak, patchable_entry) = place;
    let (indirect, options, stack_protect) = context;
    emit_function_in(
        allocated,
        FunctionEnv {
            frame: crate::emit::emission_frame(
                Target::LinuxX86_64,
                allocated,
                options,
                patchable_entry,
                stack_protect,
            ),
            indirect,
            alignment,
            weak,
            patchable_entry,
        },
    )
}

fn emit_function_in(allocated: &Allocated, env: FunctionEnv<'_>) -> Result<String, String> {
    crate::verify_allocation_for(Target::LinuxX86_64, allocated)
        .map_err(|error| format!("{}: {}", error.code, error.detail))?;
    let frame = env.frame;
    if frame.size > i32::MAX as u64
        || frame.alignment > i32::MAX as u64
        || allocated.indirect_result
    {
        return Err("x86-64 emission does not admit this frame".into());
    }
    let mut emitter = Emitter {
        allocated,
        frame,
        text: String::new(),
        flags: None,
        next_label: 0,
        indirect_addresses: env.indirect,
        alignment: env.alignment,
        weak: env.weak,
        patchable_entry: env.patchable_entry,
        x87: allocated
            .blocks
            .iter()
            .any(|block| block.insts.iter().any(x87::touches_x87)),
    };
    emitter.function()?;
    Ok(emitter.text)
}

struct Emitter<'a> {
    allocated: &'a Allocated,
    frame: crate::emit::Frame,
    text: String,
    flags: Option<(VReg, Family)>,
    next_label: usize,
    indirect_addresses: &'a BTreeSet<(crate::SymbolKind, &'a str)>,
    alignment: u32,
    weak: bool,
    patchable_entry: Option<(u16, u16)>,
    /// Whether some form runs the x87, so that an environment check reads its
    /// control word.
    x87: bool,
}

impl Emitter<'_> {
    fn line(&mut self, line: impl AsRef<str>) {
        let _ = writeln!(self.text, "    {}", line.as_ref());
    }

    fn reg(&self, reg: VReg, bits: u16) -> String {
        physical(self.allocated.assignment[&reg.id], bits)
    }

    fn bits(reg: VReg) -> Result<u16, String> {
        Width::for_class(reg.class)
            .map(Width::bits)
            .ok_or_else(|| "x86-64 integer emission requires a general register".into())
    }

    fn label(&self, block: u32) -> String {
        format!(".L{}.{}", self.allocated.name, block)
    }

    fn local_label(&mut self) -> String {
        let label = format!(".L{}.expand.{}", self.allocated.name, self.next_label);
        self.next_label += 1;
        label
    }

    fn copy(&mut self, src: &str, dst: &str, bits: u16) {
        // A 32-bit self move still clears the upper half of the register.
        if src != dst || bits == 32 {
            self.line(format!("mov{} {src}, {dst}", suffix(bits)));
        }
    }

    fn immediate(&mut self, dst: u8, value: u64, bits: u16) {
        if bits == 32 || value <= u64::from(u32::MAX) {
            self.line(format!("movl ${}, {}", value as u32, physical(dst, 32)));
        } else if (value as i64) == i64::from(value as i32) {
            self.line(format!("movq ${}, {}", value as i64, physical(dst, 64)));
        } else {
            self.line(format!("movabsq ${value}, {}", physical(dst, 64)));
        }
    }

    fn function(&mut self) -> Result<(), String> {
        let name = self.allocated.name.clone();
        if !self.allocated.internal {
            let directive = if self.weak { ".weak" } else { ".globl" };
            let _ = writeln!(self.text, "{directive} {name}");
        }
        let alignment = self.alignment.max(1);
        if alignment > 1 {
            let _ = writeln!(self.text, ".balign {alignment}");
        }
        // The callable symbol, not the patch region, keeps the alignment.
        let (total, before) = self.patchable_entry.unwrap_or((0, 0));
        let patch_label = format!(".L{name}_patch");
        if total != 0 {
            let padding = (alignment - u32::from(before) % alignment) % alignment;
            if padding != 0 {
                let _ = writeln!(self.text, ".skip {padding}, 0x90");
            }
            let _ = writeln!(self.text, "{patch_label}:");
            for _ in 0..before {
                self.line("nop");
            }
        }
        let _ = writeln!(self.text, ".type {name}, @function");
        let _ = writeln!(self.text, "{name}:");
        if self.frame.unwind_tables {
            self.line(".cfi_startproc");
        }
        for _ in before..total {
            self.line("nop");
        }
        self.prologue();
        let guards = crate::floating::guard_points(&self.allocated.blocks);
        for block in &self.allocated.blocks {
            let _ = writeln!(self.text, "{}:", self.label(block.id));
            self.flags = None;
            for (index, inst) in block.insts.iter().enumerate() {
                if let Some(strict) = guards.get(&(block.id, index)) {
                    self.environment_check(*strict);
                    self.flags = None;
                }
                self.instruction(inst)?;
                if let Some(producer) = Family::producer(inst) {
                    self.flags = Some(producer);
                } else if !Self::preserves_flags(inst) {
                    self.flags = None;
                }
            }
            self.terminator(&block.term)?;
        }
        self.guard_failure();
        if self.frame.unwind_tables {
            self.line(".cfi_endproc");
        }
        let _ = writeln!(self.text, ".size {name}, .-{name}");
        if total != 0 {
            let _ = writeln!(
                self.text,
                ".pushsection __patchable_function_entries,\"awo\",@progbits,{name}\n.p2align 3\n.quad {patch_label}\n.popsection"
            );
        }
        Ok(())
    }

    fn preserves_flags(inst: &MInst) -> bool {
        matches!(
            inst,
            MInst::Mov { .. }
                | MInst::MovImm { .. }
                | MInst::Load { .. }
                | MInst::Store { .. }
                | MInst::SpillStore { .. }
                | MInst::SpillReload { .. }
                | MInst::IncomingArg { .. }
                | MInst::OutgoingArg { .. }
                | MInst::ArgPlacement { .. }
                | MInst::FrameSlot { .. }
                | MInst::FrameAddress { .. }
                | MInst::Cset { .. }
                | MInst::Csel { .. }
                | MInst::Extend { .. }
        )
    }

    fn family(&self, flags: VReg) -> Result<Family, String> {
        self.flags
            .filter(|(value, _)| *value == flags)
            .map(|(_, family)| family)
            .ok_or_else(|| "x86-64 flags consumer has no matching producer".into())
    }

    fn instruction(&mut self, inst: &MInst) -> Result<(), String> {
        match *inst {
            MInst::Floating { .. } => self.floating(inst)?,
            MInst::Mov { dst, .. } | MInst::MovImm { dst, .. } if dst.class.is_simd() => {
                self.floating(inst)?
            }
            MInst::Mov { dst, src } => {
                let bits = Self::bits(dst)?.min(Self::bits(src)?);
                self.copy(&self.reg(src, bits), &self.reg(dst, bits), bits);
            }
            MInst::MovImm { dst, imm } => {
                self.immediate(self.allocated.assignment[&dst.id], imm, Self::bits(dst)?)
            }
            MInst::Binary {
                op,
                dst,
                lhs,
                rhs,
                width,
            } => self.binary(op, dst, lhs, rhs, width),
            MInst::BinaryImm {
                op,
                dst,
                lhs,
                imm,
                width,
            } => self.binary_immediate(op, dst, lhs, imm, width)?,
            MInst::FlagBinary {
                op,
                dst,
                lhs,
                rhs,
                width,
                ..
            } => self.alu(
                if op == FlagOp::Adds { "add" } else { "sub" },
                false,
                dst,
                lhs,
                rhs,
                width,
            ),
            MInst::WideMultiply { op, dst, lhs, rhs } => self.wide(op, dst, lhs, rhs),
            MInst::Madd {
                dst,
                n,
                m,
                a,
                width,
            }
            | MInst::Msub {
                dst,
                n,
                m,
                a,
                width,
            } => {
                self.multiply_accumulate(matches!(inst, MInst::Msub { .. }), dst, [n, m, a], width);
            }
            MInst::CarryBinary {
                op,
                dst,
                flags,
                lhs,
                rhs,
                width,
            } => {
                self.carry(op, flags, lhs, rhs, width)?;
                self.copy(
                    &physical(10, width.bits()),
                    &self.reg(dst, width.bits()),
                    width.bits(),
                );
            }
            MInst::AddCarryFlags {
                flags_in,
                lhs,
                rhs,
                width,
                ..
            } => self.carry(CarryOp::Adc, flags_in, lhs, rhs, width)?,
            MInst::SubCarryFlags {
                flags_in,
                lhs,
                rhs,
                width,
                ..
            } => self.carry(CarryOp::Sbc, flags_in, lhs, rhs, width)?,
            MInst::Cmp {
                lhs, rhs, width, ..
            } => self.line(format!(
                "cmp{} {}, {}",
                suffix(width.bits()),
                self.reg(rhs, width.bits()),
                self.reg(lhs, width.bits())
            )),
            MInst::CmpImm {
                lhs, imm, width, ..
            } => self.test_immediate("cmp", lhs, imm, width),
            MInst::TstImm {
                lhs, imm, width, ..
            } => self.test_immediate("test", lhs, imm, width),
            MInst::Cset { dst, flags, cond } => {
                let cc = self.family(flags)?.condition(cond)?;
                self.line(format!("set{cc} {}", self.reg(dst, 8)));
                self.line(format!(
                    "movzbl {}, {}",
                    self.reg(dst, 8),
                    self.reg(dst, 32)
                ));
            }
            MInst::Csel {
                dst,
                flags,
                lhs,
                rhs,
                cond,
                width,
            } => self.select(dst, flags, lhs, rhs, cond, width)?,
            MInst::Unary {
                op,
                dst,
                src,
                width,
            } => self.unary(op, dst, src, width),
            MInst::Extend { op, dst, src } => self.extend(op, dst, src)?,
            MInst::Bfx {
                signed,
                dst,
                src,
                lsb,
                bits,
                width,
            } => self.bit_field_extract(signed, (dst, src), (lsb, bits), width),
            MInst::Vector { .. } => self.vector(inst)?,
            _ => self.memory_or_call(inst)?,
        }
        Ok(())
    }

    /// `sbfx` and `ubfx`: a shift left that drops the bits above the field,
    /// then a shift right that drops the bits below it.
    fn bit_field_extract(
        &mut self,
        signed: bool,
        (dst, src): (VReg, VReg),
        (lsb, bits): (u16, u16),
        width: Width,
    ) {
        let n = width.bits();
        let s = suffix(n);
        let d = self.reg(dst, n);
        self.copy(&self.reg(src, n), &d, n);
        if n != lsb + bits {
            self.line(format!("shl{s} ${}, {d}", n - lsb - bits));
        }
        if n != bits {
            self.line(format!(
                "{}{s} ${}, {d}",
                if signed { "sar" } else { "shr" },
                n - bits
            ));
        }
    }

    fn alu(&mut self, op: &str, commutative: bool, dst: VReg, lhs: VReg, rhs: VReg, width: Width) {
        let bits = width.bits();
        let s = suffix(bits);
        let (d, n, m) = (
            self.reg(dst, bits),
            self.reg(lhs, bits),
            self.reg(rhs, bits),
        );
        if d == n {
            self.line(format!("{op}{s} {m}, {d}"));
        } else if d == m && commutative {
            self.line(format!("{op}{s} {n}, {d}"));
        } else {
            let out = if d == m {
                physical(10, bits)
            } else {
                d.clone()
            };
            self.copy(&n, &out, bits);
            self.line(format!("{op}{s} {m}, {out}"));
            self.copy(&out, &d, bits);
        }
    }

    fn multiply_accumulate(&mut self, subtract: bool, dst: VReg, args: [VReg; 3], width: Width) {
        let [n, m, a] = args;
        let bits = width.bits();
        let s = suffix(bits);
        let t = physical(10, bits);
        self.copy(&self.reg(n, bits), &t, bits);
        self.line(format!("imul{s} {}, {t}", self.reg(m, bits)));
        if subtract {
            self.line(format!("neg{s} {t}"));
        }
        self.line(format!("add{s} {}, {t}", self.reg(a, bits)));
        self.copy(&t, &self.reg(dst, bits), bits);
    }

    fn binary(&mut self, op: BinOp, dst: VReg, lhs: VReg, rhs: VReg, width: Width) {
        match op {
            BinOp::Add => self.alu("add", true, dst, lhs, rhs, width),
            BinOp::Sub => self.alu("sub", false, dst, lhs, rhs, width),
            BinOp::Mul => self.alu("imul", true, dst, lhs, rhs, width),
            BinOp::And => self.alu("and", true, dst, lhs, rhs, width),
            BinOp::Orr => self.alu("or", true, dst, lhs, rhs, width),
            BinOp::Eor => self.alu("xor", true, dst, lhs, rhs, width),
            BinOp::SDiv | BinOp::UDiv => self.divide(op == BinOp::SDiv, dst, lhs, rhs, width),
            BinOp::Lsl | BinOp::Lsr | BinOp::Asr => {
                let bits = width.bits();
                let d = self.reg(dst, bits);
                self.copy(&self.reg(rhs, 32), "%ecx", 32);
                self.copy(&self.reg(lhs, bits), &d, bits);
                self.line(format!("{}{} %cl, {d}", Self::shift(op), suffix(bits)));
            }
        }
    }

    fn shift(op: BinOp) -> &'static str {
        match op {
            BinOp::Lsl => "shl",
            BinOp::Lsr => "shr",
            BinOp::Asr => "sar",
            _ => unreachable!(),
        }
    }

    fn binary_immediate(
        &mut self,
        op: BinOp,
        dst: VReg,
        lhs: VReg,
        imm: u64,
        width: Width,
    ) -> Result<(), String> {
        let bits = width.bits();
        let d = self.reg(dst, bits);
        let s = suffix(bits);
        let mnemonic = match op {
            BinOp::Add => "add",
            BinOp::Sub => "sub",
            BinOp::And => "and",
            BinOp::Orr => "or",
            BinOp::Eor => "xor",
            BinOp::Lsl | BinOp::Lsr | BinOp::Asr => Self::shift(op),
            _ => return Err("x86-64 immediate form is unsupported".into()),
        };
        let shift = matches!(op, BinOp::Lsl | BinOp::Lsr | BinOp::Asr);
        let value = if shift {
            imm % u64::from(bits)
        } else {
            imm & width.mask()
        };
        let operand = if bits == 64 && !shift && value as i64 != i64::from(value as i32) {
            self.immediate(10, value, bits);
            physical(10, bits)
        } else {
            format!(
                "${}",
                if bits == 32 {
                    i64::from(value as u32)
                } else {
                    value as i64
                }
            )
        };
        self.copy(&self.reg(lhs, bits), &d, bits);
        self.line(format!("{mnemonic}{s} {operand}, {d}"));
        Ok(())
    }

    fn divide(&mut self, signed: bool, dst: VReg, lhs: VReg, rhs: VReg, width: Width) {
        let bits = width.bits();
        let s = suffix(bits);
        let a = physical(0, bits);
        let m = self.reg(rhs, bits);
        let zero = self.local_label();
        let done = self.local_label();
        let divide = self.local_label();
        self.copy(&self.reg(lhs, bits), &a, bits);
        self.line(format!("test{s} {m}, {m}"));
        self.line(format!("je {zero}"));
        if signed {
            // Negation also handles MIN/-1 without an x86 division exception.
            self.line(format!("cmp{s} $-1, {m}"));
            self.line(format!("jne {divide}"));
            self.line(format!("neg{s} {a}"));
            self.line(format!("jmp {done}"));
            let _ = writeln!(self.text, "{divide}:");
            self.line(if bits == 64 { "cqto" } else { "cltd" });
            self.line(format!("idiv{s} {m}"));
        } else {
            self.line("xorl %edx, %edx");
            self.line(format!("div{s} {m}"));
        }
        self.line(format!("jmp {done}"));
        let _ = writeln!(self.text, "{zero}:");
        self.line("xorl %eax, %eax");
        let _ = writeln!(self.text, "{done}:");
        self.copy(&a, &self.reg(dst, bits), bits);
    }

    fn wide(&mut self, op: WideMul, dst: VReg, lhs: VReg, rhs: VReg) {
        if op == WideMul::Smull {
            self.line(format!("movslq {}, %r10", self.reg(rhs, 32)));
            self.line(format!(
                "movslq {}, {}",
                self.reg(lhs, 32),
                self.reg(dst, 64)
            ));
            self.line(format!("imulq %r10, {}", self.reg(dst, 64)));
        } else {
            self.copy(&self.reg(lhs, 64), "%rax", 64);
            self.line(format!(
                "{}q {}",
                if op == WideMul::Smulh { "imul" } else { "mul" },
                self.reg(rhs, 64)
            ));
            self.copy("%rdx", &self.reg(dst, 64), 64);
        }
    }

    fn carry(
        &mut self,
        op: CarryOp,
        flags: VReg,
        lhs: VReg,
        rhs: VReg,
        width: Width,
    ) -> Result<(), String> {
        if self.family(flags)?.invert_carry(op) {
            self.line("cmc");
        }
        let bits = width.bits();
        let t = physical(10, bits);
        self.copy(&self.reg(lhs, bits), &t, bits);
        self.line(format!(
            "{}{} {}, {t}",
            if op == CarryOp::Adc { "adc" } else { "sbb" },
            suffix(bits),
            self.reg(rhs, bits)
        ));
        Ok(())
    }

    fn test_immediate(&mut self, op: &str, lhs: VReg, imm: u64, width: Width) {
        let bits = width.bits();
        let value = imm & width.mask();
        let operand = if bits == 64 && value as i64 != i64::from(value as i32) {
            self.immediate(10, value, bits);
            physical(10, bits)
        } else {
            format!(
                "${}",
                if bits == 32 {
                    i64::from(value as u32)
                } else {
                    value as i64
                }
            )
        };
        self.line(format!(
            "{op}{} {operand}, {}",
            suffix(bits),
            self.reg(lhs, bits)
        ));
    }

    fn select(
        &mut self,
        dst: VReg,
        flags: VReg,
        lhs: VReg,
        rhs: VReg,
        cond: Cond,
        width: Width,
    ) -> Result<(), String> {
        let bits = width.bits();
        let (d, n, m) = (
            self.reg(dst, bits),
            self.reg(lhs, bits),
            self.reg(rhs, bits),
        );
        let family = self.family(flags)?;
        let cc = family.condition(if d == n { cond.inverted() } else { cond })?;
        let src = if d == n {
            m
        } else {
            self.copy(&m, &d, bits);
            n
        };
        self.line(format!("cmov{cc}{} {src}, {d}", suffix(bits)));
        Ok(())
    }

    fn extend(&mut self, op: ExtOp, dst: VReg, src: VReg) -> Result<(), String> {
        let bits = Self::bits(dst)?;
        let from = op.source_bits();
        if !op.is_signed() {
            self.line(format!(
                "movz{}l {}, {}",
                suffix(from),
                self.reg(src, from),
                self.reg(dst, 32)
            ));
        } else if from == bits {
            self.copy(&self.reg(src, bits), &self.reg(dst, bits), bits);
        } else {
            self.line(format!(
                "movs{}{} {}, {}",
                suffix(from),
                suffix(bits),
                self.reg(src, from),
                self.reg(dst, bits)
            ));
        }
        Ok(())
    }

    fn unary(&mut self, op: UnaryOp, dst: VReg, src: VReg, width: Width) {
        let bits = width.bits();
        let d = self.reg(dst, bits);
        let n = self.reg(src, bits);
        let s = suffix(bits);
        if op == UnaryOp::Clz {
            self.line(format!("bsr{s} {n}, {d}"));
            self.immediate(10, u64::from(2 * bits - 1), bits);
            self.line(format!("cmovz{s} {}, {d}", physical(10, bits)));
            self.line(format!("xor{s} ${}, {d}", bits - 1));
            return;
        }
        self.copy(&n, &d, bits);
        match op {
            UnaryOp::Rev => self.line(format!("bswap{s} {d}")),
            UnaryOp::Rev16 if bits == 32 => {
                self.line(format!("bswapl {d}"));
                self.line(format!("roll $16, {d}"));
            }
            UnaryOp::Rev16 => self.swap_groups(&d, 64, 8, 0x00ff00ff00ff00ff),
            UnaryOp::Rbit => {
                self.line(format!("bswap{s} {d}"));
                for (shift, mask) in [
                    (4, 0x0f0f0f0f0f0f0f0f),
                    (2, 0x3333333333333333),
                    (1, 0x5555555555555555),
                ] {
                    self.swap_groups(&d, bits, shift, mask & width.mask());
                }
            }
            UnaryOp::Clz => unreachable!(),
        }
    }

    fn swap_groups(&mut self, dst: &str, bits: u16, shift: u8, mask: u64) {
        let s = suffix(bits);
        let t = physical(10, bits);
        let operand = if bits == 64 {
            self.immediate(0, mask, bits);
            "%rax".into()
        } else {
            format!("${mask}")
        };
        self.copy(dst, &t, bits);
        self.line(format!("shr{s} ${shift}, {t}"));
        self.line(format!("and{s} {operand}, {t}"));
        self.line(format!("and{s} {operand}, {dst}"));
        self.line(format!("shl{s} ${shift}, {dst}"));
        self.line(format!("or{s} {t}, {dst}"));
    }

    fn address(&mut self, base: VReg, offset: i64) -> String {
        let n = self.reg(base, 64);
        if i32::try_from(offset).is_ok() {
            format!("{offset}({n})")
        } else {
            self.immediate(10, offset as u64, 64);
            self.line(format!("leaq ({n},%r10), %r10"));
            "(%r10)".into()
        }
    }

    fn memory_or_call(&mut self, inst: &MInst) -> Result<(), String> {
        match inst {
            MInst::ArgPlacement { .. } => {}
            MInst::Adrp { dst, symbol, kind } => {
                let d = self.reg(*dst, 64);
                if self.indirect_addresses.contains(&(*kind, symbol.as_str())) {
                    self.line(format!("movq {symbol}@GOTPCREL(%rip), {d}"));
                } else {
                    self.line(format!("leaq {symbol}(%rip), {d}"));
                }
            }
            MInst::AddPageOff { dst, src, .. } => {
                self.copy(&self.reg(*src, 64), &self.reg(*dst, 64), 64)
            }
            MInst::Adr { dst, block } => self.line(format!(
                "leaq {}(%rip), {}",
                self.label(*block),
                self.reg(*dst, 64)
            )),
            MInst::MemCopy {
                dst,
                src,
                size,
                align,
                volatile,
            } => {
                self.mem_copy(*dst, *src, *size, *align, *volatile)?;
            }
            MInst::Load { .. } | MInst::Store { .. } => self.load_or_store(inst)?,
            MInst::SpillReload { dst, slot } => {
                let at = self.frame_operand(self.frame.spills[slot]);
                if dst.class.is_simd() {
                    self.line(format!(
                        "{} {at}, {}",
                        Self::scalar_move(*dst)?,
                        self.xmm(*dst)
                    ));
                    return Ok(());
                }
                let bits = Self::bits(*dst)?;
                self.line(format!(
                    "mov{} {at}, {}",
                    suffix(bits),
                    self.reg(*dst, bits)
                ));
            }
            MInst::SpillStore { src, slot } => {
                let at = self.frame_operand(self.frame.spills[slot]);
                if src.class.is_simd() {
                    self.line(format!(
                        "{} {}, {at}",
                        Self::scalar_move(*src)?,
                        self.xmm(*src)
                    ));
                    return Ok(());
                }
                let bits = Self::bits(*src)?;
                self.line(format!(
                    "mov{} {}, {at}",
                    suffix(bits),
                    self.reg(*src, bits)
                ));
            }
            MInst::IncomingArg { dst, slot } => {
                let offset = 16 + 8 * u64::from(*slot);
                if dst.class.is_simd() {
                    self.line(format!(
                        "{} {offset}(%rbp), {}",
                        Self::scalar_move(*dst)?,
                        self.xmm(*dst)
                    ));
                    return Ok(());
                }
                let bits = Self::bits(*dst)?;
                self.line(format!(
                    "mov{} {offset}(%rbp), {}",
                    suffix(bits),
                    self.reg(*dst, bits)
                ));
            }
            MInst::OutgoingArg { src, slot } if src.class.is_simd() => self.line(format!(
                "{} {}, {}(%rsp)",
                Self::scalar_move(*src)?,
                self.xmm(*src),
                8 * u64::from(*slot)
            )),
            MInst::OutgoingArg { src, slot } => self.line(format!(
                "movq {}, {}(%rsp)",
                self.reg(*src, 64),
                8 * u64::from(*slot)
            )),
            MInst::FrameSlot { dst, origin, .. } => {
                let at = self.frame_operand(self.frame.slots[origin]);
                self.line(format!("leaq {at}, {}", self.reg(*dst, 64)));
            }
            MInst::FrameAddress { dst, place } => self.frame_address(*dst, *place)?,
            MInst::FpEnvCheck { .. } | MInst::VaSaveArea { .. } => {}
            MInst::Bl { .. } | MInst::Blr { .. } => self.call(inst),
            _ => self.memory_forms(inst)?,
        }
        Ok(())
    }

    /// A load or a store of a scalar, of ten bytes (an x87 value) or of the
    /// widths of the integer and SSE registers.
    fn load_or_store(&mut self, inst: &MInst) -> Result<(), String> {
        match inst {
            MInst::Load {
                dst,
                base,
                offset,
                kind: LoadKind::T,
                volatile,
                ..
            } => self.ten_bytes(*dst, (*base, *offset), (true, *volatile))?,
            MInst::Store {
                src,
                base,
                offset,
                kind: StoreKind::T,
                volatile,
                ..
            } => self.ten_bytes(*src, (*base, *offset), (false, *volatile))?,
            MInst::Load {
                dst,
                base,
                offset,
                kind,
                ..
            } => {
                let address = self.address(*base, *offset);
                self.load(*dst, *kind, &address)?;
            }
            MInst::Store {
                src,
                base,
                offset,
                kind,
                ..
            } => {
                let address = self.address(*base, *offset);
                self.store(*src, *kind, &address)?;
            }
            _ => unreachable!("a load or a store"),
        }
        Ok(())
    }

    /// A call. The count of SSE arguments goes to `%al` for a variadic
    /// callee, and the x87 results, if any, move to their registers.
    fn call(&mut self, inst: &MInst) {
        let results = match inst {
            MInst::Bl {
                symbol,
                args,
                results,
                ..
            } => {
                let vectors = Self::vector_count(args);
                self.line(format!("movl ${vectors}, %eax"));
                self.line(format!(
                    "call {symbol}{}",
                    if self
                        .indirect_addresses
                        .contains(&(crate::SymbolKind::Function, symbol.as_str()))
                    {
                        "@PLT"
                    } else {
                        ""
                    }
                ));
                results
            }
            MInst::Blr {
                target,
                args,
                results,
                ..
            } => {
                self.copy(&self.reg(*target, 64), "%r10", 64);
                let vectors = Self::vector_count(args);
                self.line(format!("movl ${vectors}, %eax"));
                self.line("call *%r10");
                results
            }
            _ => unreachable!("a call"),
        };
        self.x87_results(results);
    }

    fn mem_copy(
        &mut self,
        dst: VReg,
        src: VReg,
        size: u64,
        align: u32,
        volatile: evocc_memory::CopyVolatility,
    ) -> Result<(), String> {
        if !align.is_power_of_two() {
            return Err("x86-64 memory copy requires a power-of-two alignment".into());
        }
        if volatile != evocc_memory::CopyVolatility::None
            && (!matches!(size, 1 | 2 | 4 | 8) || u64::from(align) < size)
        {
            return Err("x86-64 volatile copy requires one aligned scalar access".into());
        }
        let d = self.reg(dst, 64);
        let s = self.reg(src, 64);
        if size >= super::expansions::STRING_COPY_MIN_BYTES {
            self.copy(&s, "%rsi", 64);
            self.copy(&d, "%rdi", 64);
            self.immediate(1, size, 64);
            self.line("rep movsb");
        } else {
            let bytes = [8, 4, 2, 1]
                .into_iter()
                .find(|b| size.is_multiple_of(*b) && *b <= u64::from(align))
                .unwrap();
            let mut offset = 0;
            while offset < size {
                let bits = (8 * bytes) as u16;
                let scratch = physical(10, bits);
                self.line(format!("mov{} {offset}({s}), {scratch}", suffix(bits)));
                self.line(format!("mov{} {scratch}, {offset}({d})", suffix(bits)));
                offset += bytes;
            }
        }
        Ok(())
    }

    /// The move of one `float` or `double` between an SSE register and memory.
    fn scalar_move(reg: VReg) -> Result<&'static str, String> {
        match reg.class {
            RegClass::Simd32 => Ok("movss"),
            RegClass::Simd64 => Ok("movsd"),
            RegClass::Simd128 | RegClass::Vec128 => Ok("movups"),
            _ => Err("x86-64 moves only a float, a double or a long double through memory".into()),
        }
    }

    /// The count that a variadic callee reads from `%al`: the arguments of
    /// the call that travel in SSE registers. Eight is the most there are. An
    /// x87 value is an argument in memory.
    fn vector_count(args: &[VReg]) -> usize {
        args.iter()
            .filter(|arg| arg.class.is_simd() && arg.class != RegClass::Simd128)
            .count()
            .min(8)
    }

    fn load(&mut self, dst: VReg, kind: LoadKind, address: &str) -> Result<(), String> {
        if dst.class.is_simd() {
            let mnemonic = match (kind, dst.class) {
                (LoadKind::S, RegClass::Simd32) => "movss",
                (LoadKind::D, RegClass::Simd64) => "movsd",
                (LoadKind::Q, RegClass::Vec128) => "movups",
                _ => return Err("x86-64 loads a float or a double into an SSE register".into()),
            };
            self.line(format!("{mnemonic} {address}, {}", self.xmm(dst)));
            return Ok(());
        }
        let bits = Self::bits(dst)?;
        let (op, bits) = match kind {
            LoadKind::B => ("movzbl", 32),
            LoadKind::H => ("movzwl", 32),
            LoadKind::W => ("movl", 32),
            LoadKind::X | LoadKind::P | LoadKind::Pf => ("movq", 64),
            LoadKind::Sb => (if bits == 64 { "movsbq" } else { "movsbl" }, bits),
            LoadKind::Sh => (if bits == 64 { "movswq" } else { "movswl" }, bits),
            LoadKind::Sw => (if bits == 64 { "movslq" } else { "movl" }, bits),
            _ => return Err("x86-64 integer emission requires a scalar load".into()),
        };
        self.line(format!("{op} {address}, {}", self.reg(dst, bits)));
        Ok(())
    }

    fn store(&mut self, src: VReg, kind: StoreKind, address: &str) -> Result<(), String> {
        if src.class.is_simd() {
            let mnemonic = match (kind, src.class) {
                (StoreKind::S, RegClass::Simd32) => "movss",
                (StoreKind::D, RegClass::Simd64) => "movsd",
                (StoreKind::Q, RegClass::Vec128) => "movups",
                _ => return Err("x86-64 stores a float or a double from an SSE register".into()),
            };
            self.line(format!("{mnemonic} {}, {address}", self.xmm(src)));
            return Ok(());
        }
        let bits = match kind {
            StoreKind::B => 8,
            StoreKind::H => 16,
            StoreKind::W => 32,
            StoreKind::X | StoreKind::P => 64,
            _ => return Err("x86-64 integer emission requires a scalar store".into()),
        };
        self.line(format!(
            "mov{} {}, {address}",
            suffix(bits),
            self.reg(src, bits)
        ));
        Ok(())
    }

    fn frame_address(&mut self, dst: VReg, place: FramePlace) -> Result<(), String> {
        let d = self.reg(dst, 64);
        match place {
            FramePlace::IncomingStack => self.line(format!("leaq 16(%rbp), {d}")),
            FramePlace::SavedLinkRegister => self.line(format!("movq 8(%rbp), {d}")),
            FramePlace::FramePointer => self.copy("%rbp", &d, 64),
            FramePlace::AncestorFrame(depth) => {
                self.copy("%rbp", &d, 64);
                for _ in 0..depth.get() {
                    self.line(format!("movq ({d}), {d}"));
                }
            }
            // The top of the six saved registers, which is where the vector
            // registers begin.
            FramePlace::RegisterSaveTop => {
                let (_, offset) = self
                    .frame
                    .register_save
                    .ok_or("a frame address names the save area of a function without one")?;
                let at = self.frame_operand(offset + 48);
                self.line(format!("leaq {at}, {d}"));
            }
        }
        Ok(())
    }

    fn terminator(&mut self, term: &MTerm) -> Result<(), String> {
        match term {
            MTerm::B { target, .. } => self.line(format!("jmp {}", self.label(*target))),
            MTerm::BCond {
                flags,
                cond,
                taken,
                untaken,
                ..
            } => {
                let cc = self.family(*flags)?.condition(*cond)?;
                self.branch(cc, *taken, *untaken);
            }
            MTerm::Cb {
                src,
                nonzero,
                taken,
                untaken,
                ..
            } => {
                let bits = Self::bits(*src)?;
                let n = self.reg(*src, bits);
                self.line(format!("test{} {n}, {n}", suffix(bits)));
                self.branch(if *nonzero { "ne" } else { "e" }, *taken, *untaken);
            }
            MTerm::Tb {
                src,
                bit,
                nonzero,
                taken,
                untaken,
                ..
            } => {
                let bits = Self::bits(*src)?;
                self.line(format!(
                    "bt{} ${bit}, {}",
                    suffix(bits),
                    self.reg(*src, bits)
                ));
                self.branch(if *nonzero { "c" } else { "nc" }, *taken, *untaken);
            }
            MTerm::Indirect { target, .. } => self.line(format!("jmp *{}", self.reg(*target, 64))),
            MTerm::Ret { values } => {
                self.x87_return(values);
                self.epilogue();
            }
            MTerm::Brk { imm } => self.line(format!("ud1l {imm}(%eax), %eax")),
            // The template may jump to a label; control that does not reaches the
            // fallthrough block.
            MTerm::AsmGoto {
                body,
                labels,
                fallthrough,
                ..
            } => {
                self.assembly(body, labels)?;
                self.line(format!("jmp {}", self.label(*fallthrough)));
            }
        }
        Ok(())
    }

    fn branch(&mut self, cc: &str, taken: u32, untaken: u32) {
        self.line(format!("j{cc} {}", self.label(taken)));
        self.line(format!("jmp {}", self.label(untaken)));
    }
}
