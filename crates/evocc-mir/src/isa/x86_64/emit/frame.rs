//! Frames of the x86-64 emitter: the prologue and epilogue, call frame
//! information, the glibc canary and the dynamic allocation of EvoMIR
//! Section 6.11.

use std::fmt::Write as _;

use super::{physical, Emitter};
use crate::VReg;

/// The DWARF number of the x86-64 general register with hardware number `n`.
fn dwarf_number(n: u8) -> u8 {
    match n {
        1 => 2,
        2 => 1,
        4 => 7,
        5 => 6,
        6 => 4,
        7 => 5,
        other => other,
    }
}

impl Emitter<'_> {
    /// The operand for the byte `offset` above the bottom of the fixed frame.
    /// A dynamic allocation moves `%rsp`, so a dynamic frame addresses its
    /// fixed objects from `%rbp`. When the frame is also over-aligned, `%rbp`
    /// is not a fixed distance from the aligned bottom: the prologue keeps the
    /// aligned `%rsp` at `-8(%rbp)`, in the slack of the frame, and an access
    /// loads it into `%r11` first. Only `mov` is used, so the flags that a
    /// consumer reads are not disturbed.
    pub(super) fn frame_operand(&mut self, offset: u64) -> String {
        if self.frame.dynamic && self.frame.alignment > 16 {
            self.line("movq -8(%rbp), %r11");
            format!("{offset}(%r11)")
        } else if self.frame.dynamic {
            format!("{}(%rbp)", offset as i64 - self.frame.size as i64)
        } else {
            format!("{offset}(%rsp)")
        }
    }

    /// The label of the code that reports a smashed canary.
    fn guard_label(&self) -> String {
        format!(".L{}.guard", self.allocated.name)
    }

    pub(super) fn prologue(&mut self) {
        let cfi = self.frame.unwind_tables;
        self.line("pushq %rbp");
        if cfi {
            self.line(".cfi_def_cfa_offset 16");
            self.line(".cfi_offset 6, -16");
        }
        self.line("movq %rsp, %rbp");
        if cfi {
            self.line(".cfi_def_cfa_register 6");
        }
        if self.frame.size != 0 {
            self.line(format!("subq ${}, %rsp", self.frame.size));
        }
        let over_aligned = self.frame.alignment > 16;
        if over_aligned {
            self.line(format!("andq $-{}, %rsp", self.frame.alignment));
            if self.frame.dynamic {
                self.line("movq %rsp, -8(%rbp)");
            }
        }
        for (number, offset) in self.frame.saved.clone() {
            let slot = self.frame_operand(offset);
            self.line(format!("movq {}, {slot}", physical(number, 64)));
            // The slot of an over-aligned frame is not a fixed distance from
            // the frame pointer, so its register has no offset to record.
            if cfi && !over_aligned {
                let at = offset as i64 - self.frame.size as i64 - 16;
                self.line(format!(".cfi_offset {}, {at}", dwarf_number(number)));
            }
        }
        if let Some((_, offset)) = self.frame.register_save {
            self.save_argument_registers(offset);
        }
        if let Some((offset, _)) = self.frame.stack_guard.clone() {
            let slot = self.frame_operand(offset);
            self.line("movq %fs:40, %r10");
            self.line(format!("movq %r10, {slot}"));
        }
    }

    /// The register save area of a variadic function (psABI 3.5.7): the six
    /// integer argument registers, then `xmm0` to `xmm7` at 16 bytes each. A
    /// callee does not test `%al`: the eight stores are harmless, and the area
    /// is 16-byte aligned for `movaps`.
    fn save_argument_registers(&mut self, offset: u64) {
        for (index, number) in [7, 6, 2, 1, 8, 9].into_iter().enumerate() {
            let slot = self.frame_operand(offset + 8 * index as u64);
            self.line(format!("movq {}, {slot}", physical(number, 64)));
        }
        for index in 0..8 {
            let slot = self.frame_operand(offset + 48 + 16 * index);
            self.line(format!("movaps %xmm{index}, {slot}"));
        }
    }

    /// The code of a return: check the canary, restore the callee-saved
    /// registers, then `leave; ret`.
    pub(super) fn epilogue(&mut self) {
        let cfi = self.frame.unwind_tables;
        if let Some((offset, _)) = self.frame.stack_guard.clone() {
            let slot = self.frame_operand(offset);
            self.line(format!("movq {slot}, %r10"));
            self.line("subq %fs:40, %r10");
            self.line(format!("jne {}", self.guard_label()));
        }
        for (number, offset) in self.frame.saved.clone() {
            let slot = self.frame_operand(offset);
            self.line(format!("movq {slot}, {}", physical(number, 64)));
        }
        if cfi {
            self.line(".cfi_remember_state");
        }
        self.line("leave");
        if cfi {
            self.line(".cfi_def_cfa 7, 8");
        }
        self.line("ret");
        if cfi {
            self.line(".cfi_restore_state");
        }
    }

    /// The end of a protected function: the one place that reports a
    /// smashed canary.
    pub(super) fn guard_failure(&mut self) {
        if self.frame.stack_guard.is_some() {
            let _ = writeln!(self.text, "{}:", self.guard_label());
            self.line("call __stack_chk_fail@PLT");
        }
    }

    /// `stack.alloc`: subtract the size, round the object down to its
    /// alignment, keep the previous `%rsp` in a 16-byte header below the
    /// object and leave a fresh outgoing area below the header.
    pub(super) fn stack_alloc(&mut self, dst: VReg, size: VReg, align: u32) {
        let alignment = u64::from(align).max(16);
        let below = self.frame.outgoing.next_multiple_of(16) + 16;
        self.line("movq %rsp, %r10");
        self.line(format!("subq {}, %rsp", self.reg(size, 64)));
        self.line(format!("andq $-{alignment}, %rsp"));
        self.line("movq %r10, -16(%rsp)");
        self.copy("%rsp", &self.reg(dst, 64), 64);
        self.line(format!("subq ${below}, %rsp"));
    }

    /// `stack.release` pops the allocation only when it is the current top.
    pub(super) fn stack_release(&mut self, address: VReg) {
        let kept = self.local_label();
        let below = self.frame.outgoing.next_multiple_of(16) + 16;
        let object = self.reg(address, 64);
        self.line(format!("leaq {below}(%rsp), %r10"));
        self.line(format!("cmpq %r10, {object}"));
        self.line(format!("jne {kept}"));
        self.line(format!("movq -16({object}), %rsp"));
        let _ = writeln!(self.text, "{kept}:");
    }
}
