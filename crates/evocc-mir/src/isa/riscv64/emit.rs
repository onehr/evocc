//! RV64GC assembly text for the M1 forms (`docs/design/riscv64-linux.md`,
//! Sections 3.6, 3.7, 3.13 and 4.8).
//!
//! The text is the subset that GNU as 2.44 and the LLVM 19 integrated
//! assembler both accept: `#` comments, `.option norvc`, `@function` and no
//! assembler-chosen expansion such as `li`. Every `gpr32` value keeps zero
//! upper bits in its register, as EvoMIR masks a W result.
//!
//! The frame keeps `s0` as the frame pointer at the entry stack pointer. The
//! prologue stores `ra` at `s0 - 8` and the caller's `s0` at `s0 - 16`, then
//! lowers `sp` by the shared frame layout, whose offsets are above that `sp`.
//! Incoming stack arguments are at `s0 + 8 * slot`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Display, Write as _};

use evocc_evoir::{GlobalVisibility, Linkage, Module};

use super::constants::{fits_i12, materialize};
use super::regfile;
use crate::emit::{frame_of_for, Frame};
use crate::{Allocated, MInst, MTerm, SymbolKind, Target, VReg};

/// Lines of one function and the 4-byte instructions they hold.
pub(super) struct Body {
    pub(super) text: String,
    pub(super) instructions: usize,
    function: String,
    labels: u32,
}

impl Body {
    pub(super) fn new(function: &str) -> Self {
        Self {
            text: String::new(),
            instructions: 0,
            function: function.to_owned(),
            labels: 0,
        }
    }

    pub(super) fn op(&mut self, line: impl Display) {
        let _ = writeln!(self.text, "    {line}");
        self.instructions += 1;
    }

    /// A call to `symbol`: `call` is `auipc` and `jalr`, and reaches the PLT
    /// when the linker does not bind the symbol locally.
    pub(super) fn call(&mut self, symbol: &str) {
        let _ = writeln!(self.text, "    call {symbol}");
        self.instructions += 2;
    }

    /// The name of the function that this body belongs to.
    pub(super) fn function(&self) -> &str {
        &self.function
    }

    pub(super) fn label(&mut self, name: &str) {
        let _ = writeln!(self.text, "{name}:");
    }

    /// A label that no other part of the function uses.
    pub(super) fn local(&mut self) -> String {
        self.labels += 1;
        format!(".L{}_x{}", self.function, self.labels)
    }
}

/// The physical spelling of the registers of one allocated function. A value
/// without a register is never read and is spelled `zero`.
pub(super) struct Regs<'a> {
    assignment: &'a BTreeMap<u32, u8>,
}

impl Regs<'_> {
    /// The register of `reg`. A value that nothing reads has none: a general
    /// one is spelled `zero`, and a floating-point one `ft10`, which no live
    /// value holds inside an expansion.
    pub(super) fn of(&self, reg: VReg) -> &'static str {
        self.assignment.get(&reg.id).map_or_else(
            || if reg.class.is_simd() { "ft10" } else { "zero" },
            |number| register_name(*number),
        )
    }
}

/// The ABI name of physical register `number`.
pub(super) fn register_name(number: u8) -> &'static str {
    if number >= regfile::SIMD_BASE {
        regfile::SIMD64_VIEW.names[usize::from(number - regfile::SIMD_BASE)]
    } else {
        regfile::GPR64_VIEW.names[usize::from(number)]
    }
}

/// The store and load mnemonics of a saved or spilled register.
pub(super) fn save_ops(number: u8) -> (&'static str, &'static str) {
    if number >= regfile::SIMD_BASE {
        ("fsd", "fld")
    } else {
        ("sd", "ld")
    }
}

/// The frame of one function: the shared layout and the bytes between `sp`
/// and `s0`, with the facts of the module that its instructions read.
pub(super) struct FrameFacts {
    pub(super) layout: Frame,
    pub(super) total: u64,
    /// A dynamic allocation moves `sp`, so every fixed object is addressed
    /// from `s0`, which keeps the entry stack pointer.
    pub(super) dynamic: bool,
    /// An over-aligned frame lowers `sp` by an amount that depends on the
    /// incoming address, so `s0` does not locate its objects.
    pub(super) over_aligned: bool,
    /// The offset above `sp` of the stack protector's canary.
    pub(super) guard: Option<u64>,
    /// The symbols whose address comes from the GOT.
    pub(super) indirect: BTreeSet<(SymbolKind, String)>,
    /// The integer argument registers that the named parameters of a variadic
    /// function use. `a{n}` to `a7` are saved directly below the incoming
    /// stack arguments, and the frame record lies below them.
    pub(super) variadic: Option<u8>,
}

/// What the emission of one function reads from its module.
#[derive(Default)]
pub(crate) struct FunctionEnv<'a> {
    pub(crate) weak: bool,
    pub(crate) alignment: u32,
    pub(crate) indirect: BTreeSet<(SymbolKind, &'a str)>,
    /// Blocks whose address a static initializer takes.
    pub(crate) static_blocks: Option<&'a BTreeSet<u32>>,
    pub(crate) stack_protect: bool,
}

/// How far a branch of one function may need to reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Reach {
    /// The whole function is within a conditional branch's 4 KiB.
    Short,
    /// Within `jal`'s 1 MiB: an inverted branch over a `j`.
    Long,
    /// Beyond: `auipc` and `jalr` through `t0`.
    Far,
}

/// A conditional branch reaches -4096 to +4094 bytes, `jal` -1 MiB to
/// +1 MiB - 2. The limits are kept below the reach by a margin, because
/// `call` may stand for less after linker relaxation, never more.
const SHORT_BYTES: usize = 4_000;
const LONG_BYTES: usize = 1_040_000;

/// Write `op reg, offset(base)` for any offset; a far one goes through `t0`.
pub(super) fn memory_access(body: &mut Body, op: &str, reg: &str, base: &str, offset: i64) {
    if fits_i12(offset) {
        body.op(format_args!("{op} {reg}, {offset}({base})"));
    } else {
        materialize(body, "t0", offset as u64);
        body.op(format_args!("add t0, t0, {base}"));
        body.op(format_args!("{op} {reg}, 0(t0)"));
    }
}

impl FrameFacts {
    /// The bytes between `s0` and the incoming stack arguments: the saved
    /// registers of a variadic function, rounded up to the stack alignment.
    pub(super) fn bias(&self) -> u64 {
        self.variadic
            .map_or(0, |named| (8 * u64::from(8 - named)).next_multiple_of(16))
    }

    /// A dynamic frame with an over-aligned object finds its fixed objects at
    /// `(s0 - total) & -alignment`, the value that `sp` holds after the
    /// prologue and no later instruction can recover from `sp`.
    fn aligned(&self) -> bool {
        self.dynamic && self.over_aligned
    }

    /// `dst := ((s0 - total) & -alignment) + offset`. An offset that `addi`
    /// cannot carry goes through `spare`.
    fn aligned_address(&self, body: &mut Body, (dst, spare): (&str, &str), offset: u64) {
        let below = -(self.total as i64);
        if fits_i12(below) {
            body.op(format_args!("addi {dst}, s0, {below}"));
        } else {
            materialize(body, dst, below as u64);
            body.op(format_args!("add {dst}, s0, {dst}"));
        }
        let alignment = self.layout.alignment;
        if alignment <= 2048 {
            body.op(format_args!("andi {dst}, {dst}, -{alignment}"));
        } else {
            let shift = alignment.trailing_zeros();
            body.op(format_args!("srli {dst}, {dst}, {shift}"));
            body.op(format_args!("slli {dst}, {dst}, {shift}"));
        }
        if fits_i12(offset as i64) {
            if offset != 0 {
                body.op(format_args!("addi {dst}, {dst}, {offset}"));
            }
        } else {
            materialize(body, spare, offset);
            body.op(format_args!("add {dst}, {dst}, {spare}"));
        }
    }

    /// An access at `offset` bytes above `sp`, through `s0` when that is the
    /// one in range.
    pub(super) fn access(&self, body: &mut Body, op: &str, reg: &str, offset: u64) {
        let below = offset as i64 - self.total as i64;
        if self.aligned() {
            // A load into a general register forms the address in that
            // register; any other access forms it in `t0`, or in `t1` when
            // `t0` is the value.
            let base = match (op, reg) {
                ("ld", _) => reg,
                (_, "t0") => "t1",
                _ => "t0",
            };
            let spare = ["t0", "t1", "t3"]
                .into_iter()
                .find(|spare| *spare != base && *spare != reg)
                .unwrap_or("t3");
            self.aligned_address(body, (base, spare), offset);
            body.op(format_args!("{op} {reg}, 0({base})"));
        } else if self.dynamic {
            memory_access(body, op, reg, "s0", below);
        } else if !self.over_aligned && !fits_i12(offset as i64) && fits_i12(below) {
            body.op(format_args!("{op} {reg}, {below}(s0)"));
        } else {
            memory_access(body, op, reg, "sp", offset as i64);
        }
    }

    /// The address `offset` bytes above `sp`, written with `dst` alone.
    pub(super) fn address(&self, body: &mut Body, dst: &str, offset: u64) {
        if self.aligned() {
            let spare = if dst == "t0" { "t1" } else { "t0" };
            return self.aligned_address(body, (dst, spare), offset);
        }
        let (base, offset) = if self.dynamic {
            ("s0", offset as i64 - self.total as i64)
        } else {
            ("sp", offset as i64)
        };
        if fits_i12(offset) {
            body.op(format_args!("addi {dst}, {base}, {offset}"));
        } else {
            materialize(body, dst, offset as u64);
            body.op(format_args!("add {dst}, {base}, {dst}"));
        }
    }
}

fn block_label(function: &str, block: u32) -> String {
    format!(".L{function}_b{block}")
}

/// The symbols of one module that the emitted text names, with the
/// directives ELF needs for them.
fn symbol_directives(text: &mut String, functions: &[Allocated], module: &Module) {
    let called: std::collections::BTreeSet<&str> = functions
        .iter()
        .flat_map(|function| &function.blocks)
        .flat_map(|block| &block.insts)
        .filter_map(|inst| match inst {
            crate::MInst::Bl { symbol, .. } => Some(symbol.as_str()),
            _ => None,
        })
        .collect();
    let emitted: std::collections::BTreeSet<&str> = functions
        .iter()
        .map(|function| function.name.as_str())
        .collect();
    let defined = module
        .functions
        .iter()
        .filter(|function| emitted.contains(function.name.as_str()))
        .map(|function| {
            (
                function.name.as_str(),
                function.visibility,
                function.linkage,
            )
        });
    let declared = module
        .declares
        .iter()
        .filter(|declare| called.contains(declare.name.as_str()))
        .map(|declare| (declare.name.as_str(), declare.visibility, declare.linkage));
    for (name, visibility, linkage) in defined.chain(declared) {
        match visibility {
            GlobalVisibility::Hidden => {
                let _ = writeln!(text, ".hidden {name}");
            }
            GlobalVisibility::Protected => {
                let _ = writeln!(text, ".protected {name}");
            }
            GlobalVisibility::External | GlobalVisibility::Internal => {}
        }
        if linkage == Linkage::Weak {
            let _ = writeln!(text, ".weak {name}");
        }
    }
}

/// Emit every allocated function of `module` as one RV64GC assembly unit.
/// The driver emits through the shared module writer instead, which adds the
/// data, the aliases and the module assembly; this form serves the tests that
/// probe one function.
#[must_use]
pub fn emit_module(functions: &[Allocated], module: &Module) -> String {
    let mut text = String::from(".option norvc\n.text\n");
    symbol_directives(&mut text, functions, module);
    for allocated in functions {
        let source = module
            .functions
            .iter()
            .find(|function| function.name == allocated.name);
        let weak = source.is_some_and(|function| function.linkage == Linkage::Weak);
        let env = FunctionEnv {
            weak,
            alignment: source.map_or(4, |function| function.alignment.max(4)),
            ..FunctionEnv::default()
        };
        // The directives above already name a weak definition.
        emit_function_with(&mut text, allocated, &env, false);
    }
    let _ = writeln!(
        text,
        "\n.ident \"EvoCC {} riscv64-unknown-linux-gnu\"",
        env!("CARGO_PKG_VERSION")
    );
    text.push_str(".section .note.GNU-stack,\"\",@progbits\n");
    text
}

/// Emit one function with its linkage directives, for the shared module
/// writer.
pub(crate) fn emit_function(text: &mut String, allocated: &Allocated, env: &FunctionEnv<'_>) {
    emit_function_with(text, allocated, env, true);
}

/// `weak_directive` says whether this writer names a weak definition; the
/// probe writer names it with the other symbol directives.
fn emit_function_with(
    text: &mut String,
    allocated: &Allocated,
    env: &FunctionEnv<'_>,
    weak_directive: bool,
) {
    text.push('\n');
    if !allocated.internal {
        if !env.weak {
            let _ = writeln!(text, ".globl {}", allocated.name);
        } else if weak_directive {
            let _ = writeln!(text, ".weak {}", allocated.name);
        }
    }
    let _ = writeln!(text, ".p2align {}", env.alignment.max(4).trailing_zeros());
    let _ = writeln!(text, ".type {}, @function", allocated.name);
    let _ = writeln!(text, "{}:", allocated.name);
    text.push_str(&emit_function_body(allocated, env));
    let _ = writeln!(text, ".size {0}, .-{0}", allocated.name);
}

/// The body of one function, in the shortest reach that its size admits.
fn emit_function_body(allocated: &Allocated, env: &FunctionEnv<'_>) -> String {
    let mut layout = frame_of_for(Target::LinuxRiscv64, allocated);
    // The canary sits above every other object, next to the saved pair, so
    // that an overflow of a local reaches it before the return address.
    let guard = env.stack_protect.then(|| {
        let offset = layout.size;
        layout.size += 16;
        offset
    });
    let frame = FrameFacts {
        total: 16 + layout.size,
        dynamic: layout.dynamic,
        over_aligned: layout.alignment > 16,
        guard,
        variadic: allocated
            .blocks
            .iter()
            .flat_map(|block| &block.insts)
            .find_map(|inst| match inst {
                MInst::VaSaveArea { named } => Some((*named).min(8)),
                _ => None,
            }),
        indirect: env
            .indirect
            .iter()
            .map(|(kind, name)| (*kind, (*name).to_owned()))
            .collect(),
        layout,
    };
    let regs = Regs {
        assignment: &allocated.assignment,
    };
    let taken = address_taken(allocated, env);
    let mut reach = Reach::Short;
    loop {
        let body = emit_body(allocated, &frame, &regs, reach, &taken);
        let bytes = body.instructions * 4;
        let fits = match reach {
            Reach::Short => bytes <= SHORT_BYTES,
            Reach::Long => bytes <= LONG_BYTES,
            Reach::Far => true,
        };
        if fits {
            return body.text;
        }
        reach = if reach == Reach::Short {
            Reach::Long
        } else {
            Reach::Far
        };
    }
}

/// The blocks whose address is taken in the function or in static data.
fn address_taken(allocated: &Allocated, env: &FunctionEnv<'_>) -> BTreeSet<u32> {
    let mut blocks: BTreeSet<u32> = env.static_blocks.cloned().unwrap_or_default();
    blocks.extend(
        allocated
            .blocks
            .iter()
            .flat_map(|block| &block.insts)
            .filter_map(|inst| match inst {
                MInst::Adr { block, .. } => Some(*block),
                _ => None,
            }),
    );
    blocks
}

/// The label of a block whose address is taken, as the shared writer spells
/// it in static data.
pub(super) fn address_label(function: &str, block: u32) -> String {
    format!(".L{function}.{block}")
}

fn emit_body(
    allocated: &Allocated,
    frame: &FrameFacts,
    regs: &Regs<'_>,
    reach: Reach,
    taken: &BTreeSet<u32>,
) -> Body {
    let mut body = Body::new(&allocated.name);
    let guards = crate::floating::guard_points(&allocated.blocks);
    emit_prologue(&mut body, frame);
    for (index, block) in allocated.blocks.iter().enumerate() {
        body.label(&block_label(&allocated.name, block.id));
        if taken.contains(&block.id) {
            body.label(&address_label(&allocated.name, block.id));
        }
        for (position, inst) in block.insts.iter().enumerate() {
            if let Some(strict) = guards.get(&(block.id, position)) {
                super::floating::guard(&mut body, *strict);
            }
            super::insts::emit_inst(&mut body, inst, regs, frame);
        }
        let next = allocated.blocks.get(index + 1).map(|block| block.id);
        emit_term(
            &mut body,
            &allocated.name,
            &block.term,
            regs,
            frame,
            next,
            reach,
        );
    }
    body
}

fn emit_prologue(body: &mut Body, frame: &FrameFacts) {
    let bias = frame.bias();
    if let Some(named) = frame.variadic.filter(|_| bias != 0) {
        body.op(format_args!("addi sp, sp, -{bias}"));
        for register in named..8 {
            let offset = bias - 8 * u64::from(8 - register);
            body.op(format_args!("sd a{register}, {offset}(sp)"));
        }
    }
    body.op("addi sp, sp, -16");
    body.op("sd ra, 8(sp)");
    body.op("sd s0, 0(sp)");
    body.op("addi s0, sp, 16");
    let size = frame.layout.size;
    if size != 0 {
        if fits_i12(-(size as i64)) {
            body.op(format_args!("addi sp, sp, -{size}"));
        } else {
            materialize(body, "t0", size);
            body.op("sub sp, sp, t0");
        }
    }
    if frame.over_aligned {
        let alignment = frame.layout.alignment;
        if fits_i12(-(alignment as i64)) {
            body.op(format_args!("andi sp, sp, -{alignment}"));
        } else {
            materialize(body, "t0", alignment.wrapping_neg());
            body.op("and sp, sp, t0");
        }
    }
    for (register, offset) in &frame.layout.saved {
        frame.access(
            body,
            save_ops(*register).0,
            register_name(*register),
            *offset,
        );
    }
    if let Some(offset) = frame.guard {
        load_guard(body, frame);
        frame.access(body, "sd", "t0", offset);
    }
}

/// The value of `__stack_chk_guard` in `t0`. The guard is a variable of the
/// C library, whose address comes from the GOT (design Section 3.6).
fn load_guard(body: &mut Body, frame: &FrameFacts) {
    super::memory::symbol_address(
        body,
        frame,
        "t0",
        ("__stack_chk_guard", SymbolKind::Global),
        true,
    );
    body.op("ld t0, 0(t0)");
}

fn emit_epilogue(body: &mut Body, frame: &FrameFacts) {
    if let Some(offset) = frame.guard {
        load_guard(body, frame);
        frame.access(body, "ld", "t1", offset);
        let intact = body.local();
        body.op(format_args!("beq t0, t1, {intact}"));
        body.call("__stack_chk_fail");
        body.label(&intact);
    }
    for (register, offset) in &frame.layout.saved {
        frame.access(
            body,
            save_ops(*register).1,
            register_name(*register),
            *offset,
        );
    }
    body.op("addi sp, s0, -16");
    body.op("ld ra, 8(sp)");
    body.op("ld s0, 0(sp)");
    body.op("addi sp, sp, 16");
    if frame.bias() != 0 {
        body.op(format_args!("addi sp, sp, {}", frame.bias()));
    }
    body.op("ret");
}

/// An unconditional transfer to `target` in the reach of the function.
fn jump(body: &mut Body, target: &str, reach: Reach) {
    if reach == Reach::Far {
        // The `%pcrel_lo` operand names the `auipc`, not the target.
        let anchor = body.local();
        body.label(&anchor);
        body.op(format_args!("auipc t0, %pcrel_hi({target})"));
        body.op(format_args!("jalr zero, %pcrel_lo({anchor})(t0)"));
    } else {
        body.op(format_args!("j {target}"));
    }
}

/// `test reg` (`beqz` or `bnez`) branches to `taken`; otherwise control
/// reaches `untaken`.
#[allow(clippy::too_many_arguments)]
fn branch(
    body: &mut Body,
    function: &str,
    test: &str,
    reg: &str,
    (taken, untaken): (u32, u32),
    next: Option<u32>,
    reach: Reach,
) {
    let inverse = if test == "bnez" { "beqz" } else { "bnez" };
    // Branch on the condition whose target is not the next block.
    let (test, inverse, taken, untaken) = if next == Some(taken) && next != Some(untaken) {
        (inverse, test, untaken, taken)
    } else {
        (test, inverse, taken, untaken)
    };
    if reach == Reach::Short {
        body.op(format_args!(
            "{test} {reg}, {}",
            block_label(function, taken)
        ));
    } else {
        let skip = body.local();
        body.op(format_args!("{inverse} {reg}, {skip}"));
        jump(body, &block_label(function, taken), reach);
        body.label(&skip);
    }
    if next != Some(untaken) {
        jump(body, &block_label(function, untaken), reach);
    }
}

fn emit_term(
    body: &mut Body,
    function: &str,
    term: &MTerm,
    regs: &Regs<'_>,
    frame: &FrameFacts,
    next: Option<u32>,
    reach: Reach,
) {
    match term {
        MTerm::B { target, .. } => {
            if next != Some(*target) {
                jump(body, &block_label(function, *target), reach);
            }
        }
        MTerm::BCond {
            cond,
            taken,
            untaken,
            ..
        } => {
            super::flags::condition_into(body, "t1", *cond);
            branch(
                body,
                function,
                "bnez",
                "t1",
                (*taken, *untaken),
                next,
                reach,
            );
        }
        MTerm::Cb {
            nonzero,
            src,
            taken,
            untaken,
            ..
        } => {
            let test = if *nonzero { "bnez" } else { "beqz" };
            branch(
                body,
                function,
                test,
                regs.of(*src),
                (*taken, *untaken),
                next,
                reach,
            );
        }
        MTerm::Tb {
            nonzero,
            src,
            bit,
            taken,
            untaken,
            ..
        } => {
            let src = regs.of(*src);
            if *bit < 11 {
                body.op(format_args!("andi t0, {src}, {}", 1_u64 << bit));
            } else {
                body.op(format_args!("srli t0, {src}, {bit}"));
                body.op("andi t0, t0, 1");
            }
            let test = if *nonzero { "bnez" } else { "beqz" };
            branch(body, function, test, "t0", (*taken, *untaken), next, reach);
        }
        MTerm::Ret { .. } => emit_epilogue(body, frame),
        // `ebreak` has no reason field, so the reason stays in `t0`
        // (design Section 3.12).
        MTerm::Brk { imm } => {
            materialize(body, "t0", u64::from(*imm));
            body.op("ebreak");
        }
        // The target is a block address that `Adr` took; the edge bindings
        // were resolved before allocation.
        MTerm::Indirect { target, .. } => {
            body.op(format_args!("jalr zero, 0({})", regs.of(*target)))
        }
        // The template may jump to a label; control that does not reaches the
        // fallthrough block.
        MTerm::AsmGoto {
            body: assembly,
            labels,
            fallthrough,
            ..
        } => {
            let names: Vec<String> = labels
                .iter()
                .map(|(block, _)| block_label(function, *block))
                .collect();
            super::atomics::assembly(body, assembly, regs, &names);
            if next != Some(*fallthrough) {
                jump(body, &block_label(function, *fallthrough), reach);
            }
        }
    }
}

/// Zero the upper half of a W result in place.
pub(super) fn zero_upper(body: &mut Body, reg: &str) {
    body.op(format_args!("slli {reg}, {reg}, 32"));
    body.op(format_args!("srli {reg}, {reg}, 32"));
}
