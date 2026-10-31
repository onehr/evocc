//! Memory forms of the x86-64 emitter: the x86-TSO atomics (design Section
//! 3.9), register pairs and the copy of a stack argument.

use std::fmt::Write as _;

use super::{physical, suffix, Emitter};
use crate::{AsmBody, AsmClobber, LoadKind, MInst, VReg};
use evocc_memory::{AtomicOrder, AtomicRmwOp};

/// The width in bits of an atomic access of `kind`.
fn atomic_bits(kind: LoadKind) -> Result<u16, String> {
    match kind {
        LoadKind::B => Ok(8),
        LoadKind::H => Ok(16),
        LoadKind::W => Ok(32),
        LoadKind::X | LoadKind::P | LoadKind::Pf => Ok(64),
        _ => Err("x86-64 atomics access 1, 2, 4 or 8 bytes".into()),
    }
}

impl Emitter<'_> {
    /// The forms that carry memory semantics beyond a load and a store, and
    /// the pseudo-forms of a frame.
    pub(super) fn memory_forms(&mut self, inst: &MInst) -> Result<(), String> {
        match inst {
            MInst::Atomic {
                load,
                value,
                base,
                kind,
                order,
                ..
            } => self.atomic_access((*load, *value, *base), *kind, *order)?,
            MInst::AtomicRmw {
                dst,
                base,
                value,
                expected,
                operation,
                kind,
                ..
            } => self.atomic_rmw((*dst, *base, *value), *expected, *operation, *kind)?,
            MInst::Ldp {
                rt1,
                rt2,
                base,
                offset,
                writeback,
                ..
            } => self.pair(true, (*rt1, *rt2), *base, *offset, *writeback)?,
            MInst::Stp {
                rt1,
                rt2,
                base,
                offset,
                writeback,
                ..
            } => self.pair(false, (*rt1, *rt2), *base, *offset, *writeback)?,
            MInst::IncomingAddress { dst, slot } => self.line(format!(
                "leaq {}(%rbp), {}",
                16 + 8 * u64::from(*slot),
                self.reg(*dst, 64)
            )),
            MInst::OutgoingCopy { src, slot, size } => self.outgoing_copy(*src, *slot, *size),
            MInst::StackAlloc {
                dst, size, align, ..
            } => self.stack_alloc(*dst, *size, *align),
            MInst::StackRelease { address } => self.stack_release(*address),
            MInst::Asm(body) => self.assembly(body)?,
            _ => return Err(format!("x86-64 integer emission does not admit {inst:?}")),
        }
        Ok(())
    }

    /// An operand-free `asm`: its template, copied line by line. The register
    /// allocator and the lowering admit nothing else (design Section 3.11).
    fn assembly(&mut self, body: &AsmBody) -> Result<(), String> {
        if !body.outputs.is_empty()
            || !body.inputs.is_empty()
            || body
                .clobbers
                .iter()
                .any(|clobber| !matches!(clobber, AsmClobber::Flags | AsmClobber::Memory))
        {
            return Err("x86-64 inline assembly admits no operands or register clobbers".into());
        }
        for line in body.template.replace("%%", "%").lines() {
            let line = line.trim();
            if !line.is_empty() {
                self.line(line);
            }
        }
        Ok(())
    }

    /// `destination := source`, zero-extended from `bits` to 32 or 64 bits.
    fn zero_extend(&mut self, source: &str, bits: u16, destination: &str) {
        let mnemonic = match bits {
            8 => "movzbl",
            16 => "movzwl",
            32 => "movl",
            _ => "movq",
        };
        self.line(format!("{mnemonic} {source}, {destination}"));
    }

    /// An aligned load or store is atomic on x86-64. A sequentially
    /// consistent store is an exchange, which is a full barrier.
    pub(super) fn atomic_access(
        &mut self,
        (load, value, base): (bool, VReg, VReg),
        kind: LoadKind,
        order: AtomicOrder,
    ) -> Result<(), String> {
        let bits = atomic_bits(kind)?;
        let address = format!("0({})", self.reg(base, 64));
        if load {
            let wide = bits.max(32);
            let destination = self.reg(value, wide);
            self.zero_extend(&address, bits, &destination);
        } else if order == AtomicOrder::SeqCst {
            let scratch = physical(10, bits);
            self.copy(&self.reg(value, bits), &scratch, bits);
            self.line(format!("xchg{} {scratch}, {address}", suffix(bits)));
        } else {
            self.line(format!(
                "mov{} {}, {address}",
                suffix(bits),
                self.reg(value, bits)
            ));
        }
        Ok(())
    }

    /// One locked read-modify-write. The old value, zero-extended, is the
    /// result. A `lock` prefix and `xchg` are full barriers, so every order
    /// is met.
    pub(super) fn atomic_rmw(
        &mut self,
        (dst, base, value): (VReg, VReg, VReg),
        expected: Option<VReg>,
        operation: AtomicRmwOp,
        kind: LoadKind,
    ) -> Result<(), String> {
        let bits = atomic_bits(kind)?;
        let wide = bits.max(32);
        let s = suffix(bits);
        let address = format!("0({})", self.reg(base, 64));
        let accumulator = physical(0, bits);
        let result = self.reg(dst, wide);
        match operation {
            AtomicRmwOp::Add | AtomicRmwOp::Sub | AtomicRmwOp::Exchange => {
                self.zero_extend(&self.reg(value, bits), bits, &result);
                let register = self.reg(dst, bits);
                if operation == AtomicRmwOp::Sub {
                    self.line(format!("neg{s} {register}"));
                }
                let instruction = if operation == AtomicRmwOp::Exchange {
                    "xchg"
                } else {
                    "lock xadd"
                };
                self.line(format!("{instruction}{s} {register}, {address}"));
            }
            AtomicRmwOp::And | AtomicRmwOp::Or | AtomicRmwOp::Xor | AtomicRmwOp::Nand => {
                let scratch = physical(10, bits);
                let retry = self.local_label();
                self.zero_extend(&address, bits, &physical(0, wide));
                let _ = writeln!(self.text, "{retry}:");
                self.copy(&accumulator, &scratch, bits);
                let instruction = match operation {
                    AtomicRmwOp::And | AtomicRmwOp::Nand => "and",
                    AtomicRmwOp::Or => "or",
                    _ => "xor",
                };
                self.line(format!(
                    "{instruction}{s} {}, {scratch}",
                    self.reg(value, bits)
                ));
                if operation == AtomicRmwOp::Nand {
                    self.line(format!("not{s} {scratch}"));
                }
                self.line(format!("lock cmpxchg{s} {scratch}, {address}"));
                self.line(format!("jne {retry}"));
                self.copy(&physical(0, wide), &result, wide);
            }
            AtomicRmwOp::CompareExchange => {
                let expected = expected.ok_or("x86-64 compare-exchange has no expected value")?;
                self.zero_extend(&self.reg(expected, bits), bits, &physical(0, wide));
                self.line(format!(
                    "lock cmpxchg{s} {}, {address}",
                    self.reg(value, bits)
                ));
                self.copy(&physical(0, wide), &result, wide);
            }
        }
        Ok(())
    }

    /// `ldp` and `stp` of two eight-byte registers: two moves at `offset`
    /// and `offset + 8`. A load into the base register goes last.
    pub(super) fn pair(
        &mut self,
        load: bool,
        (first, second): (VReg, VReg),
        base: VReg,
        offset: i64,
        writeback: bool,
    ) -> Result<(), String> {
        if writeback {
            return Err("x86-64 has no register pair with a base update".into());
        }
        if Self::bits(first)? != 64 || Self::bits(second)? != 64 {
            return Err("x86-64 register pairs hold eight-byte registers".into());
        }
        let base_name = self.reg(base, 64);
        let (low, high) = match (i32::try_from(offset), i32::try_from(offset + 8)) {
            (Ok(low), Ok(high)) => (
                format!("{low}({base_name})"),
                format!("{high}({base_name})"),
            ),
            _ => {
                let at = self.address(base, offset);
                (at, "8(%r10)".to_owned())
            }
        };
        let (a, b) = (self.reg(first, 64), self.reg(second, 64));
        if !load {
            self.line(format!("movq {a}, {low}"));
            self.line(format!("movq {b}, {high}"));
        } else if a == base_name {
            self.line(format!("movq {high}, {b}"));
            self.line(format!("movq {low}, {a}"));
        } else {
            self.line(format!("movq {low}, {a}"));
            self.line(format!("movq {high}, {b}"));
        }
        Ok(())
    }

    /// `arg.outgoing.copy`: `size` bytes from the address in `src` into the
    /// outgoing argument area at stack slot `slot`. The source can be any
    /// alignment, which x86-64 accepts for ordinary moves.
    pub(super) fn outgoing_copy(&mut self, src: VReg, slot: u32, size: u64) {
        let source = self.reg(src, 64);
        let area = 8 * u64::from(slot);
        if size >= super::super::expansions::STRING_COPY_MIN_BYTES {
            self.line(format!("leaq {area}(%rsp), %rdi"));
            self.copy(&source, "%rsi", 64);
            self.immediate(1, size, 64);
            self.line("rep movsb");
            return;
        }
        let mut offset = 0;
        while offset < size {
            let bytes = [8, 4, 2, 1]
                .into_iter()
                .find(|bytes| *bytes <= size - offset)
                .unwrap();
            let bits = (8 * bytes) as u16;
            let scratch = physical(10, bits);
            self.line(format!("mov{} {offset}({source}), {scratch}", suffix(bits)));
            self.line(format!(
                "mov{} {scratch}, {}(%rsp)",
                suffix(bits),
                area + offset
            ));
            offset += bytes;
        }
    }
}
