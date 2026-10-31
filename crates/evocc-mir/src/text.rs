//! The canonical textual form of Appendix A: the renderer.
//!
//! Revision 0.2 carries a grammar. It fixes `func @name {`, block labels at
//! column zero with a parenthesised argument list, `%vN:class` on a definition
//! and `%vN` on a use, `.w`/`.x` width suffixes on the two-width forms,
//! `#imm` immediates, `[%vN, #off]` addresses, the `frame.slot` and `mem.copy`
//! attribute spellings, `bl @f(args) -> results`, two-successor conditionals,
//! `ret rs...`, the four symbol relocation names, the ` volatile` marker, and
//! the EvoIR Section 9.4 byte rules (four-space indent, `", "` between
//! operands, one blank line between blocks and between functions, one final
//! newline).
//!
//! The grammar writes a conditional terminator without naming the condition
//! register (`b.eq, ^t(...), ^e(...)`), so the flags value a terminator reads
//! is positional; Section 2's adjacency rule makes the producer unambiguous
//! and the parser recovers it from the instruction that precedes the
//! terminator.

use std::fmt::Write as _;

use evocc_evoir::GlobalObject;

use crate::{
    AsmBody, AsmConstraint, AsmOperand, AsmValue, MBlock, MFunction, MInst, MModule, MTerm,
    SymbolKind, VReg,
};

/// Render one module to its canonical bytes.
#[must_use]
pub fn render_module(module: &MModule) -> String {
    let mut text = String::new();
    let mut globals: Vec<&GlobalObject> = module.globals.iter().collect();
    globals.sort_by_key(|global| global.origin);
    for global in globals {
        render_global(&mut text, global);
    }
    if !module.globals.is_empty() && !module.functions.is_empty() {
        text.push('\n');
    }
    for (index, function) in module.functions.iter().enumerate() {
        if index != 0 {
            text.push('\n');
        }
        render_function(&mut text, function);
    }
    text
}

/// The Section 8 data line, in the EvoIR Section 9 spelling: "globals as data
/// ... with their EvoIR initial bytes".
fn render_global(text: &mut String, global: &GlobalObject) {
    text.push_str(&evocc_evoir::render_global(global));
}

fn render_function(text: &mut String, function: &MFunction) {
    let _ = writeln!(text, "func @{} {{", function.name);
    for (index, block) in function.blocks.iter().enumerate() {
        if index != 0 {
            text.push('\n');
        }
        render_block(text, function, index == 0, block);
    }
    text.push_str("}\n");
}

/// The label of a block: the first block of a function is `^entry`, every
/// other block is `^b` followed by its identifier (EvoIR Section 9.2).
fn label(function: &MFunction, id: u32) -> String {
    if function.blocks.first().is_some_and(|block| block.id == id) {
        "^entry".to_owned()
    } else {
        format!("^b{id}")
    }
}

fn render_block(text: &mut String, function: &MFunction, entry: bool, block: &MBlock) {
    let name = if entry {
        "^entry".to_owned()
    } else {
        format!("^b{}", block.id)
    };
    let _ = writeln!(text, "{name}({}):", definitions(&block.args));
    for inst in &block.insts {
        let _ = writeln!(text, "    {}", render_inst(inst));
    }
    let _ = writeln!(text, "    {}", render_term(function, &block.term));
}

/// A definition or block argument carries its class; a use does not, so that
/// one module has one rendering.
fn definitions(regs: &[VReg]) -> String {
    regs.iter()
        .map(VReg::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn uses(regs: &[VReg]) -> String {
    regs.iter()
        .map(|reg| use_of(*reg))
        .collect::<Vec<_>>()
        .join(", ")
}

fn use_of(reg: VReg) -> String {
    format!("%v{}", reg.id)
}

fn defined(reg: VReg) -> String {
    format!("{reg} = ")
}

/// A call's result list: definitions, so each carries its class.
fn results(regs: &[VReg]) -> String {
    if regs.is_empty() {
        String::new()
    } else {
        format!(" -> {}", definitions(regs))
    }
}

/// Which symbol table an `adrp`/`add` pair names.
///
/// Section 5 lowers both `global_addr` and `func_addr` to the same pair and
/// Section 8 gives both symbols the same platform prefix, so the printed pair
/// alone cannot say which table to resolve. EvoIR keeps globals and functions
/// in two tables and forbids a duplicate only within each, so the two can
/// collide; the relocation name carries the distinction rather than leaving
/// the resolution order to decide it. Revision 0.1 names no spelling: recorded
/// gap.
pub(crate) fn page_prefix(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Global => "",
        SymbolKind::Function => "FUNC",
        SymbolKind::ThreadLocal => "TLS",
    }
}

/// The ` [align=N]` suffix of a load or store; natural alignment has none.
fn align_suffix(align: u32) -> String {
    if align == 0 {
        String::new()
    } else {
        format!(" [align={align}]")
    }
}

/// The ` [mask=M]` suffix of a masked integer load or store (Section 4.1).
fn mask_suffix(mask: Option<u64>) -> String {
    mask.map_or_else(String::new, |mask| format!(" [mask={mask}]"))
}

/// The ` [transport]` suffix of a load or store that moves record bytes
/// through a general register (Section 4.1).
fn transport_suffix(transport: bool) -> &'static str {
    if transport {
        " [transport]"
    } else {
        ""
    }
}

fn volatile_marker(volatile: bool) -> &'static str {
    if volatile {
        " volatile"
    } else {
        ""
    }
}

/// Render one `asm` body: the template, then the three operand lists.
///
/// Appendix A gives no production for an `asm`, so this mirrors the spelling of
/// the EvoIR instruction it carries (EvoIR Section 3.11) as closely as a form
/// without `mem` and `world` tokens can: the constraint string in quotes, an
/// optional `%[name]` name in parentheses, and, for an input, the operand after
/// a colon. Recorded gap.
fn render_asm_body(body: &AsmBody) -> String {
    let operand = |operand: &AsmOperand, with_value: bool| -> String {
        let mut text = format!("\"{}\"", operand.spelling());
        if let Some(name) = &operand.name {
            let _ = write!(text, "({name})");
        }
        if with_value {
            let _ = write!(
                text,
                ": {}",
                match &operand.value {
                    AsmValue::Reg(reg) => use_of(*reg),
                    AsmValue::Imm(value) => format!("#{value}"),
                    AsmValue::Symbol { name, addend } => format!("@{name}{addend:+}"),
                    AsmValue::Zero(class) => format!("#zero:{}", class.mnemonic()),
                }
            );
        }
        text
    };
    let list = |operands: &[AsmOperand], with_value: bool| -> String {
        operands
            .iter()
            // A register output's value is already the result the instruction
            // names, as EvoIR Section 3.11 has it; a memory output's address
            // register is not, so it is written here.
            .map(|one| {
                operand(
                    one,
                    with_value || matches!(one.constraint, AsmConstraint::Memory { .. }),
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let clobbers = body
        .clobbers
        .iter()
        .map(|clobber| format!("\"{}\"", clobber.spelling()))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{} \"{}\" outputs [{}] inputs [{}] clobbers [{}]",
        if body.volatile { ".volatile" } else { "" },
        escape_template(&body.template),
        list(&body.outputs, false),
        list(&body.inputs, true),
        clobbers
    )
}

/// The template is copied verbatim, so the only characters the one-line form
/// cannot carry are the quote, the backslash and the newline.
#[must_use]
pub fn escape_template(template: &str) -> String {
    let mut text = String::new();
    for character in template.chars() {
        match character {
            '\\' => text.push_str("\\\\"),
            '"' => text.push_str("\\\""),
            '\n' => text.push_str("\\n"),
            '\t' => text.push_str("\\t"),
            other => text.push(other),
        }
    }
    text
}

/// Render one instruction without its indent.
#[must_use]
pub fn render_inst(inst: &MInst) -> String {
    match inst {
        MInst::Floating {
            strict,
            integer_bits,
            dst,
            op,
            kind,
            args,
        } => format!(
            "{}fp.{}{}{}.{} ({})",
            defined(*dst),
            if *strict { "strict." } else { "" },
            op.mnemonic(),
            if *integer_bits != 0 {
                format!(".i{integer_bits}")
            } else {
                String::new()
            },
            match kind {
                evocc_types::FloatKind::F16 => "f16",
                evocc_types::FloatKind::BF16 => "bf16",
                evocc_types::FloatKind::F32 => "f32",
                _ => "f64",
            },
            args.iter()
                .map(|reg| use_of(*reg))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        MInst::Asm(body) => format!("{}asm{}", asm_definitions(body), render_asm_body(body)),
        MInst::Mov { dst, src } => format!("{}mov {}", defined(*dst), use_of(*src)),
        MInst::Aes { dst, op, args } => format!(
            "{}crypto.{} ({})",
            defined(*dst),
            op.mnemonic(),
            args.iter()
                .map(|reg| use_of(*reg))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        MInst::Vector {
            dst,
            extract,
            lane_bits,
            bytes,
            args,
        } => format!(
            "{}vec.{}.{lane_bits}.{bytes} ({})",
            defined(*dst),
            if *extract { "extract" } else { "pack" },
            args.iter()
                .map(|reg| use_of(*reg))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        MInst::MovImm { dst, imm } => format!("{}mov #{imm}", defined(*dst)),
        MInst::Adrp { dst, symbol, kind } => {
            format!("{}adrp @{symbol}@{}PAGE", defined(*dst), page_prefix(*kind))
        }
        // An instruction is rendered without its function, so the block is
        // always spelled by its identifier; only a terminator, which is
        // rendered with the function, can tell the entry block by name.
        MInst::Adr { dst, block } => format!("{}adr ^b{block}", defined(*dst)),
        MInst::AddPageOff {
            dst,
            src,
            symbol,
            kind,
        } => format!(
            "{}add {}, @{symbol}@{}PAGEOFF",
            defined(*dst),
            use_of(*src),
            page_prefix(*kind)
        ),
        MInst::AtomicRmw {
            dst,
            base,
            value,
            expected,
            operation,
            kind,
            order,
            volatile,
        } => format!(
            "{}atomic.rmw.{}.{} {}{} {}, [{}]{}",
            defined(*dst),
            operation.mnemonic(),
            kind.atomic_suffix(),
            order.mnemonic(),
            volatile_marker(*volatile),
            use_of(*value),
            use_of(*base),
            expected.map_or(String::new(), |expected| format!(", {}", use_of(expected)))
        ),
        MInst::Atomic {
            load,
            value,
            base,
            kind,
            order,
            volatile,
        } => {
            let instruction = format!(
                "atomic.{}.{} {}{}",
                if *load { "load" } else { "store" },
                kind.atomic_suffix(),
                order.mnemonic(),
                volatile_marker(*volatile)
            );
            if *load {
                format!("{}{instruction} [{}]", defined(*value), use_of(*base))
            } else {
                format!("{instruction} {}, [{}]", use_of(*value), use_of(*base))
            }
        }
        MInst::Load {
            align,
            dst,
            base,
            offset,
            kind,
            volatile,
            mask,
            transport,
        } => format!(
            "{}{}{} [{}, #{offset}]{}{}{}",
            defined(*dst),
            kind.mnemonic(),
            volatile_marker(*volatile),
            use_of(*base),
            align_suffix(*align),
            mask_suffix(*mask),
            transport_suffix(*transport)
        ),
        MInst::Store {
            align,
            src,
            base,
            offset,
            kind,
            volatile,
            mask,
            transport,
        } => format!(
            "{}{} {}, [{}, #{offset}]{}{}{}",
            kind.mnemonic(),
            volatile_marker(*volatile),
            use_of(*src),
            use_of(*base),
            align_suffix(*align),
            mask_suffix(*mask),
            transport_suffix(*transport)
        ),
        MInst::Binary {
            op,
            dst,
            lhs,
            rhs,
            width,
        } => format!(
            "{}{}.{} {}, {}",
            defined(*dst),
            op.mnemonic(),
            width.mnemonic(),
            use_of(*lhs),
            use_of(*rhs)
        ),
        MInst::BinaryImm {
            op,
            dst,
            lhs,
            imm,
            width,
        } => format!(
            "{}{}.{} {}, #{imm}",
            defined(*dst),
            op.mnemonic(),
            width.mnemonic(),
            use_of(*lhs)
        ),
        MInst::Msub {
            dst,
            n,
            m,
            a,
            width,
        } => format!(
            "{}msub.{} {}, {}, {}",
            defined(*dst),
            width.mnemonic(),
            use_of(*n),
            use_of(*m),
            use_of(*a)
        ),
        MInst::Madd {
            dst,
            n,
            m,
            a,
            width,
        } => format!(
            "{}madd.{} {}, {}, {}",
            defined(*dst),
            width.mnemonic(),
            use_of(*n),
            use_of(*m),
            use_of(*a)
        ),
        MInst::CarryBinary {
            op,
            dst,
            flags,
            lhs,
            rhs,
            width,
        } => format!(
            "{}{}.{} {}, {}, {}",
            defined(*dst),
            op.mnemonic(),
            width.mnemonic(),
            use_of(*flags),
            use_of(*lhs),
            use_of(*rhs)
        ),
        MInst::AddCarryFlags {
            dst,
            flags_in,
            lhs,
            rhs,
            width,
        }
        | MInst::SubCarryFlags {
            dst,
            flags_in,
            lhs,
            rhs,
            width,
        } => format!(
            "{}{}.{} {}, {}, {}",
            defined(*dst),
            if matches!(inst, MInst::AddCarryFlags { .. }) {
                "adcs"
            } else {
                "sbcs"
            },
            width.mnemonic(),
            use_of(*flags_in),
            use_of(*lhs),
            use_of(*rhs)
        ),
        MInst::TstImm {
            dst,
            lhs,
            imm,
            width,
        } => format!(
            "{}tst.{} {}, #{imm}",
            defined(*dst),
            width.mnemonic(),
            use_of(*lhs)
        ),
        MInst::Extend { op, dst, src } => {
            format!("{}{} {}", defined(*dst), op.mnemonic(), use_of(*src))
        }
        MInst::Unary {
            op,
            dst,
            src,
            width,
        } => format!(
            "{}{}.{} {}",
            defined(*dst),
            op.mnemonic(),
            width.mnemonic(),
            use_of(*src)
        ),
        MInst::Bfx {
            signed,
            dst,
            src,
            lsb,
            bits,
            width,
        } => format!(
            "{}{}.{} {}, #{lsb}, #{bits}",
            defined(*dst),
            if *signed { "sbfx" } else { "ubfx" },
            width.mnemonic(),
            use_of(*src)
        ),
        MInst::Cmp {
            dst,
            lhs,
            rhs,
            width,
        } => format!(
            "{}cmp.{} {}, {}",
            defined(*dst),
            width.mnemonic(),
            use_of(*lhs),
            use_of(*rhs)
        ),
        MInst::CmpImm {
            dst,
            lhs,
            imm,
            width,
        } => format!(
            "{}cmp.{} {}, #{imm}",
            defined(*dst),
            width.mnemonic(),
            use_of(*lhs)
        ),
        MInst::Cset { dst, flags, cond } => format!(
            "{}cset {}, {}",
            defined(*dst),
            use_of(*flags),
            cond.mnemonic()
        ),
        MInst::Csel {
            dst,
            flags,
            lhs,
            rhs,
            cond,
            width,
        } => format!(
            "{}csel.{} {}, {}, {}, {}",
            defined(*dst),
            width.mnemonic(),
            use_of(*flags),
            use_of(*lhs),
            use_of(*rhs),
            cond.mnemonic()
        ),
        MInst::Bl {
            symbol,
            args,
            results: outputs,
            fp_mode,
            returns_twice,
        } => format!(
            "{} @{symbol}({}){}",
            match (fp_mode, returns_twice) {
                (Some(crate::FpCallMode::Strict), _) => "bl.strict_fp",
                (Some(crate::FpCallMode::Fixed), _) => "bl.fixed_fp",
                (None, true) => "bl.returns_twice",
                (None, false) => "bl",
            },
            uses(args),
            results(outputs)
        ),
        MInst::Blr {
            target,
            args,
            results: outputs,
        } => format!(
            "blr {}({}){}",
            use_of(*target),
            uses(args),
            results(outputs)
        ),
        MInst::MemCopy {
            dst,
            src,
            size,
            align,
            volatile,
        } => format!(
            "mem.copy{} [{}], [{}], #{size}, #{align}",
            volatile.suffix(),
            use_of(*dst),
            use_of(*src)
        ),
        MInst::FlagBinary {
            op,
            dst,
            flags,
            lhs,
            rhs,
            width,
        } => format!(
            "{dst}, {flags} = {}.{} {}, {}",
            op.mnemonic(),
            width.mnemonic(),
            use_of(*lhs),
            use_of(*rhs)
        ),
        MInst::WideMultiply { op, dst, lhs, rhs } => format!(
            "{}{} {}, {}",
            defined(*dst),
            op.mnemonic(),
            use_of(*lhs),
            use_of(*rhs)
        ),
        MInst::Ldp {
            rt1,
            rt2,
            base,
            offset,
            writeback,
            volatile,
        }
        | MInst::Stp {
            rt1,
            rt2,
            base,
            offset,
            writeback,
            volatile,
        } => {
            let mnemonic = if matches!(inst, MInst::Ldp { .. }) {
                "ldp"
            } else {
                "stp"
            };
            let marker = if *volatile { "volatile " } else { "" };
            let bang = if *writeback { "!" } else { "" };
            let head = if matches!(inst, MInst::Ldp { .. }) {
                format!("{}, {} = ", *rt1, *rt2)
            } else {
                String::new()
            };
            let operands = if matches!(inst, MInst::Ldp { .. }) {
                String::new()
            } else {
                format!("{}, {}, ", use_of(*rt1), use_of(*rt2))
            };
            format!(
                "{head}{mnemonic} {marker}{operands}[{}, #{offset}]{bang}",
                use_of(*base)
            )
        }
        MInst::SpillStore { .. }
        | MInst::SpillReload { .. }
        | MInst::IncomingArg { .. }
        | MInst::OutgoingArg { .. }
        | MInst::IndirectResult
        | MInst::ArgPlacement { .. }
        | MInst::IncomingAddress { .. }
        | MInst::OutgoingCopy { .. } => render_boundary(inst),
        MInst::FpEnvCheck { strict } => if *strict {
            "fp.env.check.strict"
        } else {
            "fp.env.check"
        }
        .to_owned(),
        MInst::FrameSlot {
            dst,
            origin,
            size,
            align,
        } => format!(
            "{}frame.slot [origin={origin}, size={size}, align={align}]",
            defined(*dst)
        ),
        MInst::StackRelease { address } => format!("stack.release {}", use_of(*address)),
        MInst::StackAlloc {
            dst,
            size,
            origin,
            align,
        } => format!(
            "{}stack.alloc {}, [origin={origin}, align={align}]",
            defined(*dst),
            use_of(*size),
        ),
        MInst::FrameAddress { dst, place } => {
            format!("{}frame.address [{}]", defined(*dst), place.mnemonic())
        }
        MInst::VaSaveArea { named } => format!("va.save [named={named}]"),
    }
}

fn edge(function: &MFunction, target: u32, args: &[VReg]) -> String {
    format!("{}({})", label(function, target), uses(args))
}

fn asm_definitions(body: &AsmBody) -> String {
    let results = body
        .defined()
        .into_iter()
        .map(|reg| reg.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    if results.is_empty() {
        String::new()
    } else {
        format!("{results} = ")
    }
}

/// Render one terminator without its indent.
#[must_use]
pub fn render_term(function: &MFunction, term: &MTerm) -> String {
    match term {
        MTerm::AsmGoto {
            body,
            labels,
            fallthrough,
            fallthrough_args,
        } => {
            let targets = labels
                .iter()
                .map(|(target, args)| edge(function, *target, args))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{}asm.goto{} labels [{targets}] fallthrough {}",
                asm_definitions(body),
                render_asm_body(body),
                edge(function, *fallthrough, fallthrough_args)
            )
        }
        MTerm::Indirect { target, edges } => format!(
            "br {} [{}]",
            use_of(*target),
            edges
                .iter()
                .map(|(target, args)| edge(function, *target, args))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        MTerm::B { target, args } => format!("b {}", edge(function, *target, args)),
        MTerm::BCond {
            cond,
            taken,
            taken_args,
            untaken,
            untaken_args,
            ..
        } => format!(
            "b.{}, {}, {}",
            cond.mnemonic(),
            edge(function, *taken, taken_args),
            edge(function, *untaken, untaken_args)
        ),
        MTerm::Cb {
            nonzero,
            src,
            taken,
            taken_args,
            untaken,
            untaken_args,
        } => format!(
            "{} {}, {}, {}",
            if *nonzero { "cbnz" } else { "cbz" },
            use_of(*src),
            edge(function, *taken, taken_args),
            edge(function, *untaken, untaken_args)
        ),
        MTerm::Tb {
            nonzero,
            src,
            bit,
            taken,
            taken_args,
            untaken,
            untaken_args,
        } => format!(
            "{} {}, #{bit}, {}, {}",
            if *nonzero { "tbnz" } else { "tbz" },
            use_of(*src),
            edge(function, *taken, taken_args),
            edge(function, *untaken, untaken_args)
        ),
        MTerm::Ret { values } if values.is_empty() => "ret".to_owned(),
        MTerm::Ret { values } => format!("ret {}", uses(values)),
        MTerm::Brk { imm } => format!("brk #{imm}"),
    }
}

fn render_boundary(inst: &MInst) -> String {
    match inst {
        MInst::SpillStore { src, slot } => {
            format!("spill.store {}, [slot #{slot}]", use_of(*src))
        }
        MInst::SpillReload { dst, slot } => {
            format!("{}spill.reload [slot #{slot}]", defined(*dst))
        }
        MInst::IndirectResult => "indirect.result".to_owned(),
        MInst::ArgPlacement { arguments } => format!(
            "arg.placement [{}]",
            arguments
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        MInst::IncomingAddress { dst, slot } => {
            format!("{}arg.incoming.address [slot #{slot}]", defined(*dst))
        }
        MInst::OutgoingCopy { src, slot, size } => format!(
            "arg.outgoing.copy [slot #{slot}], [{}], #{size}",
            use_of(*src)
        ),
        MInst::IncomingArg { dst, slot } => {
            format!("{}arg.incoming [slot #{slot}]", defined(*dst))
        }
        MInst::OutgoingArg { src, slot } => {
            format!("arg.outgoing {}, [slot #{slot}]", use_of(*src))
        }
        _ => unreachable!("not a boundary instruction"),
    }
}

/// Read one double-quoted string, undoing the escapes `text.rs` writes.
pub(crate) fn take_quoted(text: &str) -> Result<(String, &str), String> {
    let mut characters = text.chars();
    if characters.next() != Some('"') {
        return Err(format!("expected a quoted string at '{text}'"));
    }
    let mut value = String::new();
    let mut consumed = 1;
    let mut escaped = false;
    for character in characters {
        consumed += character.len_utf8();
        if escaped {
            value.push(match character {
                'n' => '\n',
                't' => '\t',
                other => other,
            });
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == '"' {
            return Ok((value, &text[consumed..]));
        } else {
            value.push(character);
        }
    }
    Err(format!("unterminated string at '{text}'"))
}
