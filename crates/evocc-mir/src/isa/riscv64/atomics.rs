//! Atomic accesses and the barriers of M2 (`docs/design/riscv64-linux.md`,
//! Sections 3.9 and 4.8).
//!
//! The orders follow the mapping of the unprivileged manual, which GCC 14
//! writes (`target/riscv64-scratch/atom` against `riscv64-linux-gnu-gcc-14
//! -O1`): a sequentially consistent load is `fence rw,rw`, the load and
//! `fence r,rw`; a release store is `fence rw,w` and the store; a
//! sequentially consistent store adds `fence rw,rw` after it. A read-modify-
//! write is one AMO whose `aq` and `rl` bits follow the order, or an LR/SC
//! loop whose `lr` carries `aq` and whose `sc` carries `rl`. Only the 32- and
//! 64-bit forms are expanded; the admission refuses the others by name.

use evocc_memory::{AtomicOrder, AtomicRmwOp};

use super::emit::{memory_access, zero_upper, Body, Regs};
use super::memory;
use crate::{AsmBody, AsmClobber, AsmConstraint, AsmOperand, AsmValue, LoadKind, MInst, RegClass};

pub(super) fn emit(body: &mut Body, inst: &MInst, regs: &Regs<'_>) {
    match inst {
        MInst::Atomic {
            load,
            value,
            base,
            kind,
            order,
            ..
        } => access(
            body,
            *load,
            (regs.of(*value), value.class),
            regs.of(*base),
            (*kind, *order),
        ),
        MInst::AtomicRmw {
            dst,
            base,
            value,
            expected,
            operation,
            kind,
            order,
            ..
        } => read_modify_write(
            body,
            (regs.of(*dst), dst.class),
            Operands {
                base: regs.of(*base),
                value: regs.of(*value),
                expected: expected.map(|expected| regs.of(expected)),
            },
            (*operation, kind.size_bytes(), *order),
        ),
        MInst::Asm(inst) => assembly(body, inst, regs),
        other => unreachable!("{other:?} is no atomic form"),
    }
}

fn access(
    body: &mut Body,
    load: bool,
    (value, class): (&str, RegClass),
    base: &str,
    (kind, order): (LoadKind, AtomicOrder),
) {
    if load {
        if order == AtomicOrder::SeqCst {
            body.op("fence rw,rw");
        }
        memory::load_aligned(body, (value, class), (base, 0), kind);
        if order != AtomicOrder::Relaxed {
            body.op("fence r,rw");
        }
        return;
    }
    let release = matches!(order, AtomicOrder::Release | AtomicOrder::SeqCst);
    if release {
        body.op("fence rw,w");
    }
    let op = match kind.size_bytes() {
        1 => "sb",
        2 => "sh",
        4 => "sw",
        _ => "sd",
    };
    memory_access(body, op, value, base, 0);
    if order == AtomicOrder::SeqCst {
        body.op("fence rw,rw");
    }
}

/// The registers of a read-modify-write: the address, the operand and, for a
/// compare-exchange, the expected value.
struct Operands<'a> {
    base: &'a str,
    value: &'a str,
    expected: Option<&'a str>,
}

/// The bits of an AMO: `.aq` and `.rl` follow the order, and a sequentially
/// consistent operation takes both.
fn amo_bits(order: AtomicOrder) -> &'static str {
    match order {
        AtomicOrder::Relaxed => "",
        AtomicOrder::Consume | AtomicOrder::Acquire => ".aq",
        AtomicOrder::Release => ".rl",
        AtomicOrder::AcqRel | AtomicOrder::SeqCst => ".aqrl",
    }
}

/// The bits of an LR/SC pair: the `lr` carries the acquire side and the `sc`
/// the release side. A sequentially consistent `lr` carries both bits.
fn pair_bits(order: AtomicOrder) -> (&'static str, &'static str) {
    match order {
        AtomicOrder::Relaxed => ("", ""),
        AtomicOrder::Consume | AtomicOrder::Acquire => (".aq", ""),
        AtomicOrder::Release => ("", ".rl"),
        AtomicOrder::AcqRel => (".aq", ".rl"),
        AtomicOrder::SeqCst => (".aqrl", ".rl"),
    }
}

fn read_modify_write(
    body: &mut Body,
    (d, class): (&str, RegClass),
    operands: Operands<'_>,
    (operation, size, order): (AtomicRmwOp, u64, AtomicOrder),
) {
    let Operands {
        base,
        value,
        expected,
    } = operands;
    let word = size == 4;
    let width = if word { "w" } else { "d" };
    let (acquire, release) = pair_bits(order);
    // The old value, sign-extended by the instruction, then zero-extended
    // again when the destination is a word register.
    let finish = |body: &mut Body, old: &str| {
        if d == "zero" {
            return;
        }
        if old != d {
            body.op(format_args!("mv {d}, {old}"));
        }
        if word && class == RegClass::Gpr32 {
            zero_upper(body, d);
        }
    };
    let amo = match operation {
        AtomicRmwOp::Add | AtomicRmwOp::Sub => Some("amoadd"),
        AtomicRmwOp::And => Some("amoand"),
        AtomicRmwOp::Or => Some("amoor"),
        AtomicRmwOp::Xor => Some("amoxor"),
        AtomicRmwOp::Exchange => Some("amoswap"),
        AtomicRmwOp::Nand | AtomicRmwOp::CompareExchange => None,
    };
    if let Some(amo) = amo {
        let operand = if operation == AtomicRmwOp::Sub {
            body.op(format_args!("neg t0, {value}"));
            "t0"
        } else {
            value
        };
        // An AMO with a zero destination still performs the operation.
        body.op(format_args!(
            "{amo}.{width}{} {d}, {operand}, ({base})",
            amo_bits(order)
        ));
        if word && class == RegClass::Gpr32 && d != "zero" {
            zero_upper(body, d);
        }
        return;
    }
    let again = body.local();
    body.label(&again);
    body.op(format_args!("lr.{width}{acquire} t0, ({base})"));
    if let Some(expected) = expected {
        let failed = body.local();
        if word {
            // `lr.w` sign-extends, and a word register has zero upper bits:
            // only the low 32 bits compare.
            body.op(format_args!("xor t1, t0, {expected}"));
            body.op("slli t1, t1, 32");
            body.op(format_args!("bnez t1, {failed}"));
        } else {
            body.op(format_args!("bne t0, {expected}, {failed}"));
        }
        body.op(format_args!("sc.{width}{release} t1, {value}, ({base})"));
        body.op(format_args!("bnez t1, {again}"));
        body.label(&failed);
    } else {
        body.op(format_args!("and t1, t0, {value}"));
        body.op("not t1, t1");
        body.op(format_args!("sc.{width}{release} t1, t1, ({base})"));
        body.op(format_args!("bnez t1, {again}"));
    }
    finish(body, "t0");
}

/// The template of an `asm` with every operand reference replaced (EvoIR
/// Section 3.11): `%0` to `%9` and `%[name]` by the register, the immediate or
/// the symbol of the operand, a `Q` operand by `0(reg)`, and `%%` by one
/// percent. The text of the template is copied as it stands, one instruction
/// to a line.
fn assembly(body: &mut Body, assembly: &AsmBody, regs: &Regs<'_>) {
    let operands = assembly.numbered();
    let render = |operand: &AsmOperand| match &operand.value {
        AsmValue::Imm(value) => value.to_string(),
        AsmValue::Symbol { name, addend: 0 } => name.clone(),
        AsmValue::Symbol { name, addend } => format!("{name}{addend:+}"),
        AsmValue::Zero(_) => "zero".to_owned(),
        AsmValue::Reg(reg) if matches!(operand.constraint, AsmConstraint::Memory { .. }) => {
            format!("0({})", regs.of(*reg))
        }
        AsmValue::Reg(reg) => regs.of(*reg).to_owned(),
    };
    let template: Vec<char> = assembly.template.chars().collect();
    let mut text = String::new();
    let mut at = 0;
    while at < template.len() {
        let character = template[at];
        at += 1;
        if character != '%' {
            text.push(character);
        } else if template.get(at) == Some(&'%') {
            text.push('%');
            at += 1;
        } else if let Some(digit) = template.get(at).and_then(|c| c.to_digit(10)) {
            text.push_str(
                &operands
                    .get(digit as usize)
                    .map_or_else(String::new, |o| render(o)),
            );
            at += 1;
        } else if template.get(at) == Some(&'[') {
            let close = template[at..]
                .iter()
                .position(|c| *c == ']')
                .map(|k| at + k);
            let name: String =
                close.map_or_else(String::new, |k| template[at + 1..k].iter().collect());
            let operand = operands
                .iter()
                .find(|o| o.name.as_deref() == Some(name.as_str()));
            text.push_str(&operand.map_or_else(String::new, |o| render(o)));
            at = close.map_or(template.len(), |k| k + 1);
        } else {
            text.push('%');
        }
    }
    for line in text.lines().map(str::trim) {
        if !line.is_empty() {
            body.op(line);
        }
    }
}

/// Why `assembly` is outside the backend, or `None` when it is inside: the
/// backend takes general-register, immediate and memory operands, and it
/// refuses a register clobber and a register variable by name; the generic
/// admission refuses a floating-point operand.
#[must_use]
pub fn unsupported_assembly(assembly: &AsmBody) -> Option<&'static str> {
    if assembly
        .clobbers
        .iter()
        .any(|clobber| !matches!(clobber, AsmClobber::Memory | AsmClobber::Flags))
    {
        Some("inline assembly that clobbers a register")
    } else if assembly
        .numbered()
        .iter()
        .any(|operand| operand.fixed_register.is_some())
    {
        Some("inline assembly with a register variable")
    } else {
        None
    }
}
