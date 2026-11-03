//! The memory forms of M2 (`docs/design/riscv64-linux.md`, Section 4.8):
//! symbol and block addresses, accesses at any alignment, pairs, copies,
//! dynamic stack storage and frame addresses.
//!
//! An access that is not aligned to its width moves in the widest units its
//! alignment admits and never reads or writes outside the object. A volatile
//! access is always one instruction per unit; the admission refuses a volatile
//! access that would need more.

use super::constants::{fits_i12, materialize};
use super::emit::{address_label, memory_access, zero_upper, Body, FrameFacts, Regs};
use crate::{FramePlace, LoadKind, MInst, RegClass, StoreKind, SymbolKind};

/// The expansion of one memory form.
pub(super) fn emit(body: &mut Body, inst: &MInst, regs: &Regs<'_>, frame: &FrameFacts) {
    match inst {
        MInst::Load {
            dst,
            base,
            offset,
            kind,
            align,
            ..
        } => load(
            body,
            (regs.of(*dst), dst.class),
            (regs.of(*base), *offset),
            (*kind, *align),
        ),
        MInst::Store {
            src,
            base,
            offset,
            kind,
            align,
            ..
        } => store(
            body,
            regs.of(*src),
            (regs.of(*base), *offset),
            (*kind, *align),
        ),
        MInst::Adrp { .. } | MInst::IndirectResult => {}
        // The pair is written whole at the second half, which names the
        // symbol too. Nothing reads the register of the first half.
        MInst::AddPageOff {
            dst, symbol, kind, ..
        } => symbol_address(body, frame, regs.of(*dst), (symbol, *kind), false),
        MInst::Adr { dst, block } => block_address(body, regs.of(*dst), *block),
        MInst::Ldp {
            rt1,
            rt2,
            base,
            offset,
            volatile,
            ..
        }
        | MInst::Stp {
            rt1,
            rt2,
            base,
            offset,
            volatile,
            ..
        } => pair(
            body,
            (matches!(inst, MInst::Ldp { .. }), *volatile),
            [regs.of(*rt1), regs.of(*rt2)],
            regs.of(*base),
            *offset,
        ),
        MInst::MemCopy {
            dst,
            src,
            size,
            align,
            ..
        } => copy(body, regs.of(*dst), regs.of(*src), *size, *align),
        MInst::StackAlloc {
            dst, size, align, ..
        } => stack_alloc(body, frame, regs.of(*dst), regs.of(*size), *align),
        MInst::StackRelease { address } => stack_release(body, frame, regs.of(*address)),
        MInst::FrameAddress { dst, place } => {
            frame_address(body, regs.of(*dst), *place, frame.bias());
        }
        other => unreachable!("{other:?} is no memory form"),
    }
}

/// The address of `symbol` in `dst`: a PC-relative pair, or a GOT load when
/// the linker may bind the symbol elsewhere. The `%pcrel_lo` operand names
/// the label of its `auipc`, not the symbol (design Section 3.7). The pair
/// writes `dst` alone.
pub(super) fn symbol_address(
    body: &mut Body,
    frame: &FrameFacts,
    dst: &str,
    (symbol, kind): (&str, SymbolKind),
    got: bool,
) {
    if dst == "zero" {
        return;
    }
    let anchor = body.local();
    if kind == SymbolKind::ThreadLocal {
        // General dynamic in every link mode: the pair forms the address of the
        // TLS entry that `__tls_get_addr` takes (RISC-V psABI, TLS).
        body.label(&anchor);
        body.op(format_args!("auipc {dst}, %tls_gd_pcrel_hi({symbol})"));
        body.op(format_args!("addi {dst}, {dst}, %pcrel_lo({anchor})"));
        return;
    }
    let got = got || frame.indirect.contains(&(kind, symbol.to_owned()));
    body.label(&anchor);
    if got {
        body.op(format_args!("auipc {dst}, %got_pcrel_hi({symbol})"));
        body.op(format_args!("ld {dst}, %pcrel_lo({anchor})({dst})"));
    } else {
        body.op(format_args!("auipc {dst}, %pcrel_hi({symbol})"));
        body.op(format_args!("addi {dst}, {dst}, %pcrel_lo({anchor})"));
    }
}

/// The address of a block of the function in `dst`. A block is always in
/// range of its own function's `auipc` (2 GiB).
pub(super) fn block_address(body: &mut Body, dst: &str, block: u32) {
    if dst == "zero" {
        return;
    }
    let label = address_label(body.function(), block);
    let anchor = body.local();
    body.label(&anchor);
    body.op(format_args!("auipc {dst}, %pcrel_hi({label})"));
    body.op(format_args!("addi {dst}, {dst}, %pcrel_lo({anchor})"));
}

/// The bytes an access of `size` bytes at `align` moves in one instruction:
/// 8, 4, 2 or 1. Zero is the natural alignment.
pub(super) fn unit(size: u64, align: u32) -> u64 {
    let natural = if align == 0 { size } else { u64::from(align) };
    [8, 4, 2, 1]
        .into_iter()
        .find(|unit| *unit <= size && *unit <= natural)
        .unwrap_or(1)
}

/// Whether an access of `size` bytes at `align` is one instruction.
pub(super) fn aligned(size: u64, align: u32) -> bool {
    align == 0 || u64::from(align) >= size
}

fn load_unit(unit: u64) -> &'static str {
    match unit {
        1 => "lbu",
        2 => "lhu",
        4 => "lwu",
        _ => "ld",
    }
}

fn store_unit(unit: u64) -> &'static str {
    match unit {
        1 => "sb",
        2 => "sh",
        4 => "sw",
        _ => "sd",
    }
}

/// An access of `[offset, offset + size)` from `base` that every piece
/// reaches with a 12-bit offset, or else the address in `t1`.
fn near(body: &mut Body, base: &str, offset: i64, size: u64) -> (String, i64) {
    if fits_i12(offset) && fits_i12(offset + size as i64) {
        return (base.to_owned(), offset);
    }
    materialize(body, "t1", offset as u64);
    body.op(format_args!("add t1, t1, {base}"));
    ("t1".to_owned(), 0)
}

/// `dst := *(base + offset)` for any kind and alignment.
pub(super) fn load(
    body: &mut Body,
    (d, class): (&str, RegClass),
    (base, offset): (&str, i64),
    (kind, align): (LoadKind, u32),
) {
    let size = kind.size_bytes();
    if aligned(size, align) {
        return load_aligned(body, (d, class), (base, offset), kind);
    }
    // The value of a load that nothing reads is not computed.
    if d == "zero" || (class.is_simd() && d == "ft10") {
        return;
    }
    let unit = unit(size, align);
    let pieces = (size / unit) as i64;
    let (base, offset) = near(body, base, offset, size);
    // The far form used `t1` for the address, so the destination holds a
    // piece: it is written only after the address is read. A floating-point
    // destination cannot hold one, and `ra` is free inside an expansion.
    let piece = if class.is_simd() {
        "ra"
    } else if base == "t1" {
        d
    } else {
        "t1"
    };
    let step = unit as i64;
    body.op(format_args!(
        "{} t0, {}({base})",
        load_unit(unit),
        offset + (pieces - 1) * step
    ));
    for index in (0..pieces - 1).rev() {
        body.op(format_args!("slli t0, t0, {}", unit * 8));
        body.op(format_args!(
            "{} {piece}, {}({base})",
            load_unit(unit),
            offset + index * step
        ));
        body.op(format_args!("or t0, t0, {piece}"));
    }
    let bits = 64 - 8 * size;
    match kind {
        LoadKind::S => body.op(format_args!("fmv.w.x {d}, t0")),
        LoadKind::D => body.op(format_args!("fmv.d.x {d}, t0")),
        LoadKind::Sw if class != RegClass::Gpr32 => body.op(format_args!("addiw {d}, t0, 0")),
        LoadKind::Sb | LoadKind::Sh => {
            body.op(format_args!("slli {d}, t0, {bits}"));
            body.op(format_args!("srai {d}, {d}, {bits}"));
            if class == RegClass::Gpr32 {
                zero_upper(body, d);
            }
        }
        _ => body.op(format_args!("mv {d}, t0")),
    }
}

/// An aligned load of any integer or pointer kind.
pub(super) fn load_aligned(
    body: &mut Body,
    (d, class): (&str, RegClass),
    (base, offset): (&str, i64),
    kind: LoadKind,
) {
    let word = class == RegClass::Gpr32;
    let (op, upper) = match kind {
        LoadKind::B => ("lbu", false),
        LoadKind::H => ("lhu", false),
        LoadKind::W => ("lwu", false),
        // A sign-extending load into a W register keeps its low 32 bits.
        LoadKind::Sw if word => ("lwu", false),
        LoadKind::Sw => ("lw", false),
        LoadKind::Sb => ("lb", word),
        LoadKind::Sh => ("lh", word),
        LoadKind::X | LoadKind::P | LoadKind::Pf => ("ld", word),
        LoadKind::S => ("flw", false),
        LoadKind::D => ("fld", false),
        _ => unreachable!("RISC-V64 refuses a wide or half load before emission"),
    };
    memory_access(body, op, d, base, offset);
    if upper {
        zero_upper(body, d);
    }
}

/// `*(base + offset) := src` for any kind and alignment.
pub(super) fn store(
    body: &mut Body,
    src: &str,
    (base, offset): (&str, i64),
    (kind, align): (StoreKind, u32),
) {
    let size = kind.size_bytes();
    let unit = unit(size, align);
    if aligned(size, align) {
        let op = match kind {
            StoreKind::S => "fsw",
            StoreKind::D => "fsd",
            _ => store_unit(size),
        };
        return memory_access(body, op, src, base, offset);
    }
    // A floating-point value moves in pieces of its bits, held in `ra`.
    let src = match kind {
        StoreKind::S => {
            body.op(format_args!("fmv.x.w ra, {src}"));
            "ra"
        }
        StoreKind::D => {
            body.op(format_args!("fmv.x.d ra, {src}"));
            "ra"
        }
        _ => src,
    };
    let pieces = (size / unit) as i64;
    let (base, offset) = near(body, base, offset, size);
    for index in 0..pieces {
        let value = if index == 0 {
            src
        } else {
            body.op(format_args!("srli t0, {src}, {}", index as u64 * unit * 8));
            "t0"
        };
        body.op(format_args!(
            "{} {value}, {}({base})",
            store_unit(unit),
            offset + index * unit as i64
        ));
    }
}

/// `ldp` and `stp` as two accesses at `offset` and `offset + 8`. A pair that
/// loads over its own base reads that half last. A volatile pair accesses the
/// low half first, as GCC 14 does and Clang 19 does not; a volatile load over
/// its own base reads the low half into `t1` and moves it after the second
/// access.
pub(super) fn pair(
    body: &mut Body,
    (load, volatile): (bool, bool),
    [a, b]: [&str; 2],
    base: &str,
    offset: i64,
) {
    if load && volatile && a == base {
        memory_access(body, "ld", "t1", base, offset);
        memory_access(body, "ld", b, base, offset + 8);
        body.op(format_args!("mv {a}, t1"));
    } else if load {
        let order = if a == base {
            [(b, 8), (a, 0)]
        } else {
            [(a, 0), (b, 8)]
        };
        for (reg, at) in order {
            memory_access(body, "ld", reg, base, offset + at);
        }
    } else {
        memory_access(body, "sd", a, base, offset);
        memory_access(body, "sd", b, base, offset + 8);
    }
}

/// Copy `[from, to)` of one object to another in units of at most `widest`
/// bytes, with offsets that every unit reaches with an immediate.
fn straight(body: &mut Body, (dst, src): (&str, &str), (from, to): (u64, u64), widest: u64) {
    let mut offset = from;
    while offset < to {
        let step = [8, 4, 2, 1]
            .into_iter()
            .find(|step| *step <= widest && *step <= to - offset)
            .unwrap_or(1);
        body.op(format_args!("{} t0, {offset}({src})", load_unit(step)));
        body.op(format_args!("{} t0, {offset}({dst})", store_unit(step)));
        offset += step;
    }
}

/// How many units a copy may write without a loop.
const UNROLLED_UNITS: u64 = 16;

/// `size` bytes from `src` to `dst`, in the widest units that `align` admits.
/// A short copy is unrolled. A longer one runs a loop with a byte counter
/// that counts down in units, so it reads both addresses without changing
/// them, and then copies the tail. `t0` carries each unit, `t1` the counter
/// and `ra` the address of the store; `ra` holds nothing between calls.
pub(super) fn copy(body: &mut Body, dst: &str, src: &str, size: u64, align: u32) {
    let widest = unit(size.max(1), align.max(1));
    if size <= UNROLLED_UNITS * widest {
        return straight(body, (dst, src), (0, size), widest);
    }
    let main = size - size % widest;
    let again = body.local();
    materialize(body, "t1", main);
    body.label(&again);
    body.op(format_args!("addi t1, t1, -{widest}"));
    body.op(format_args!("add t0, {src}, t1"));
    body.op(format_args!("{} t0, 0(t0)", load_unit(widest)));
    body.op(format_args!("add ra, {dst}, t1"));
    body.op(format_args!("{} t0, 0(ra)", store_unit(widest)));
    body.op(format_args!("bnez t1, {again}"));
    if main == size {
        return;
    }
    if fits_i12(size as i64) {
        straight(body, (dst, src), (main, size), widest);
    } else {
        materialize(body, "ra", main);
        body.op(format_args!("add t1, {src}, ra"));
        body.op(format_args!("add ra, {dst}, ra"));
        straight(body, ("ra", "t1"), (0, size - main), widest);
    }
}

fn align_up(value: u64, alignment: u64) -> u64 {
    value.div_ceil(alignment) * alignment
}

/// The bytes between the allocated object and `sp` after `StackAlloc`: the
/// 16-byte header that holds the previous `sp`, and a fresh outgoing area.
fn gap(frame: &FrameFacts) -> u64 {
    align_up(frame.layout.outgoing, 16) + 16
}

/// Lower `sp` by `bytes` from `from`, in steps that fit an immediate.
fn lower_sp(body: &mut Body, mut from: &str, mut bytes: u64) {
    while bytes > 0 {
        let step = bytes.min(2048);
        body.op(format_args!("addi sp, {from}, -{step}"));
        from = "sp";
        bytes -= step;
    }
}

/// Subtract aligned, runtime-sized storage and keep the previous `sp` in a
/// header below it, as the AArch64 form does. `sp` moves before the header is
/// written, so a signal frame cannot overwrite the header.
pub(super) fn stack_alloc(body: &mut Body, frame: &FrameFacts, d: &str, size: &str, align: u32) {
    let align = u64::from(align).max(16);
    body.op("mv t0, sp");
    body.op(format_args!("sub t1, sp, {size}"));
    body.op(format_args!("andi t1, t1, -{align}"));
    lower_sp(body, "t1", gap(frame));
    body.op("sd t0, -16(t1)");
    if d != "zero" {
        body.op(format_args!("mv {d}, t1"));
    }
}

/// End a dynamic object's lifetime. `sp` returns to the header's value only
/// when the object is the top allocation.
pub(super) fn stack_release(body: &mut Body, frame: &FrameFacts, address: &str) {
    let done = body.local();
    body.op(format_args!("sub t0, {address}, sp"));
    let gap = gap(frame);
    if fits_i12(-(gap as i64)) {
        body.op(format_args!("addi t0, t0, -{gap}"));
    } else {
        materialize(body, "t1", gap);
        body.op("sub t0, t0, t1");
    }
    body.op(format_args!("bnez t0, {done}"));
    body.op(format_args!("ld t0, -16({address})"));
    body.op("mv sp, t0");
    body.label(&done);
}

/// A place in the frame that only the frame layout names.
pub(super) fn frame_address(body: &mut Body, d: &str, place: FramePlace, bias: u64) {
    if d == "zero" {
        return;
    }
    match place {
        // The saved pair sits below `s0`: the return address at `s0 - 8`.
        FramePlace::SavedLinkRegister => body.op(format_args!("ld {d}, -8(s0)")),
        FramePlace::FramePointer => body.op(format_args!("mv {d}, s0")),
        FramePlace::IncomingStack => {
            let offset = super::abi::LINUX.incoming_argument_offset(0) + bias;
            body.op(format_args!("addi {d}, s0, {offset}"));
        }
        // The caller's `s0` is saved at `s0 - 16`.
        FramePlace::AncestorFrame(depth) if depth.get() <= 4 => {
            body.op(format_args!("mv {d}, s0"));
            for _ in 0..depth.get() {
                body.op(format_args!("ld {d}, -16({d})"));
            }
        }
        FramePlace::AncestorFrame(depth) => {
            let again = body.local();
            body.op(format_args!("mv {d}, s0"));
            materialize(body, "t0", u64::from(depth.get()));
            body.label(&again);
            body.op(format_args!("ld {d}, -16({d})"));
            body.op("addi t0, t0, -1");
            body.op(format_args!("bnez t0, {again}"));
        }
        FramePlace::RegisterSaveTop => {
            unreachable!("RISC-V64 refuses a variadic callee before emission")
        }
    }
}
