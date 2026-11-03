//! The LP64D boundary of RISC-V64 lowering (`docs/design/riscv64-linux.md`,
//! Sections 3.3 and 6).
//!
//! Integer pieces take `a0` to `a7` in order and then 8-byte stack slots. A
//! `bits<128>` takes the next two positions with no even-register rounding, so
//! it can split across `a7` and the first slot; once `a0` to `a7` are used, it
//! starts at a 16-byte-aligned slot. A record of at most 16 bytes travels as
//! one or two 8-byte chunks in the same positions, and a record that is
//! aligned to 16 bytes follows the rule of a `bits<128>`. A larger record is
//! the pointer to the caller's copy. A record result of more than 16 bytes
//! goes through a hidden pointer that is the first integer argument and moves
//! every other argument up one position. Inside a function a 32-bit value
//! keeps zero upper bits, as the shared EvoMIR does. LP64D "first widens a
//! narrow integer according to its type to 32 bits, then sign-extends to
//! XLEN", and a result obeys the same rule. Every entry argument, call
//! argument, call result and returned value is therefore a `gpr64` register.
//!
//! A binary32 or binary64 argument takes the next of `fa0` to `fa7`. Once
//! those are used, its bits take the next integer position (a binary32 value
//! sign-extended), and the callee moves them back. The floating-point and the
//! integer registers count apart; the stack words belong to the integer side.
//!
//! An anonymous argument of a variadic call takes the integer convention
//! whatever its type is: a float travels in an integer register, and a
//! 16-byte-aligned pair or record starts at an even register, or on the stack
//! once the odd register is passed. A variadic callee saves the registers that
//! its named parameters leave; `emit.rs` places them below the stack
//! arguments, so that one pointer walks registers and stack.
//!
//! A record that carries `lp64d` pieces travels as one or two registers of
//! the bank of each piece when both banks have room for them, and otherwise
//! takes the integer convention of the other records. The result of such a
//! record comes back in `fa0`, `fa1`, `a0` and `a1` in the same way, whatever
//! its size.

use crate::isa::riscv64::abi::{LINUX, LINUX_RECORD_REGISTER_BYTES};
use crate::lower::*;
use evocc_types::{Lp64dPiece, Lp64dPieces};

fn riscv64(target: Target) -> bool {
    target.isa() == crate::Isa::Riscv64
}

fn general_arguments() -> usize {
    LINUX.argument_banks[general_bank()].count()
}

fn general_results() -> usize {
    LINUX.result_banks[general_bank()].count()
}

/// The floating-point bank follows the general one in the ABI table.
const FLOAT_BANK: usize = 1;

fn float_arguments() -> usize {
    LINUX.argument_banks[FLOAT_BANK].count()
}

fn float_results() -> usize {
    LINUX.result_banks[FLOAT_BANK].count()
}

/// The registers and stack words an argument list has used so far.
#[derive(Default)]
struct Positions {
    registers: usize,
    floats: usize,
    words: usize,
}

impl Positions {
    /// A two-word value aligned to 16 bytes that lies wholly on the stack
    /// starts at an even word.
    fn pair_filler(&self) -> bool {
        self.registers >= general_arguments() && self.words % 2 == 1
    }

    fn take(&mut self, count: usize) {
        for _ in 0..count {
            if self.registers < general_arguments() {
                self.registers += 1;
            } else {
                self.words += 1;
            }
        }
    }

    /// An anonymous two-word value aligned to 16 bytes starts at an even
    /// register; an odd one is passed over (GCC 14, `riscv_get_arg_info`).
    fn parity_filler(&self) -> bool {
        self.registers < general_arguments() && self.registers % 2 == 1
    }

    /// Take the next floating-point register, if one is left.
    fn take_float(&mut self) -> bool {
        let left = self.floats < float_arguments();
        self.floats += usize::from(left);
        left
    }
}

/// How a `byval` record crosses the boundary: the sizes of its 8-byte chunks
/// when it travels in registers, or `None` for the pointer to the copy.
fn chunks_of(shape: RecordShape) -> Option<Vec<u64>> {
    (shape.size <= LINUX_RECORD_REGISTER_BYTES).then(|| record_chunks(shape.size))
}

/// Whether a record travels as two words that are aligned to 16 bytes.
fn aligned_pair(shape: RecordShape, chunks: &[u64]) -> bool {
    chunks.len() == 2 && shape.align >= 16
}

/// The result destination of a record above two words: the hidden pointer.
/// A record that LP64D returns in registers by its pieces has none.
fn hidden_destination(mark: ParamMark) -> bool {
    matches!(mark, ParamMark::Sret(shape)
        if shape.size > LINUX_RECORD_REGISTER_BYTES && shape.lp64d.is_none())
}

/// The pieces of `shape` when the registers they need are left. A record with
/// a float and a second piece needs a register of each bank (GCC 14,
/// `riscv_pass_aggregate_in_fpr_and_gpr_p`); two floats need two floating-point
/// registers.
fn pieces_of(shape: RecordShape, positions: &Positions) -> Option<Lp64dPieces> {
    let pieces = shape.lp64d?;
    let floats = pieces.iter().filter(|piece| piece.float).count();
    let general = pieces.iter().count() - floats;
    (positions.floats + floats <= float_arguments()
        && positions.registers + general <= general_arguments())
    .then_some(pieces)
}

/// The register class of a floating-point piece.
fn piece_class(piece: Lp64dPiece) -> RegClass {
    if piece.bits <= 32 {
        RegClass::Simd32
    } else {
        RegClass::Simd64
    }
}

/// The floating-point register that holds `piece`, whose bits were loaded
/// into `wide`. A half is NaN-boxed, as `fmv.w.x` boxes a word whose upper half
/// is ones.
fn piece_value(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    wide: VReg,
    piece: Lp64dPiece,
) -> VReg {
    if piece.bits == 16 {
        let half = lowerer.fresh(RegClass::Gpr32);
        insts.push(MInst::Mov {
            dst: half,
            src: wide,
        });
        return super::half::boxed(lowerer, insts, half);
    }
    let value = lowerer.fresh(piece_class(piece));
    float_from_bits(lowerer, insts, wide, value);
    value
}

/// The entry registers and the prologue of one function being lowered.
struct Entry {
    args: Vec<VReg>,
    prologue: Vec<MInst>,
    positions: Positions,
}

impl Entry {
    /// A record that arrives in registers is stored into a frame slot that
    /// becomes the parameter's place (`store_chunk`), and a larger one is the
    /// pointer itself.
    fn record(&mut self, lowerer: &mut Lowerer, arg: &evocc_evoir::BlockArg, shape: RecordShape) {
        if let Some(pieces) = pieces_of(shape, &self.positions) {
            return self.pieces(lowerer, arg, shape, pieces);
        }
        let Some(chunks) = chunks_of(shape) else {
            let reg = lowerer.fresh(RegClass::Gpr64);
            lowerer.bind(&arg.value, reg);
            self.args.push(reg);
            self.positions.take(1);
            return;
        };
        if aligned_pair(shape, &chunks) && self.positions.pair_filler() {
            self.args.push(lowerer.fresh(RegClass::Gpr64));
            self.positions.take(1);
        }
        let align = lowerer.record_slot_alignment(shape);
        let slot = self.frame_slot(lowerer, shape, align);
        let mut offset = 0;
        for size in chunks {
            let chunk = lowerer.fresh(RegClass::Gpr64);
            self.args.push(chunk);
            self.positions.take(1);
            store_chunk(
                lowerer,
                &mut self.prologue,
                chunk,
                slot,
                u64::from(align),
                offset,
                size,
            );
            offset += size;
        }
        lowerer.bind(&arg.value, slot);
    }

    /// Each piece arrives in a register of its bank and is stored at its
    /// offset in the frame slot that becomes the parameter's place.
    fn pieces(
        &mut self,
        lowerer: &mut Lowerer,
        arg: &evocc_evoir::BlockArg,
        shape: RecordShape,
        pieces: Lp64dPieces,
    ) {
        let align = lowerer.record_slot_alignment(shape);
        let slot = self.frame_slot(lowerer, shape, align);
        for piece in pieces.iter() {
            let stored = if piece.float {
                let value = lowerer.fresh(piece_class(piece));
                self.positions.take_float();
                self.args.push(value);
                float_to_wide(lowerer, &mut self.prologue, value)
            } else {
                let chunk = lowerer.fresh(RegClass::Gpr64);
                self.positions.take(1);
                self.args.push(chunk);
                chunk
            };
            let offset = u64::from(piece.offset);
            let align = u64::from(align);
            let bytes = Lp64dPieces::inside(piece, shape.size);
            store_chunk(
                lowerer,
                &mut self.prologue,
                stored,
                slot,
                align,
                offset,
                bytes,
            );
        }
        lowerer.bind(&arg.value, slot);
    }

    fn frame_slot(&mut self, lowerer: &mut Lowerer, shape: RecordShape, align: u32) -> VReg {
        let slot = lowerer.fresh(RegClass::Gpr64);
        self.prologue.push(MInst::FrameSlot {
            dst: slot,
            origin: RECORD_ORIGIN_BASE + lowerer.record_origins,
            size: shape.size,
            align,
        });
        lowerer.record_origins += 1;
        slot
    }

    /// The destination of a record result of at most two words is a slot of
    /// the callee's own, which `ret` reads into `a0` and `a1`.
    fn destination(
        &mut self,
        lowerer: &mut Lowerer,
        arg: &evocc_evoir::BlockArg,
        shape: RecordShape,
    ) {
        let align = lowerer.record_slot_alignment(shape);
        let slot = self.frame_slot(lowerer, shape, align);
        lowerer.bind(&arg.value, slot);
        lowerer.destination = Some((shape, slot));
    }

    /// A half arrives NaN-boxed in the next floating-point register, or in an
    /// integer position once those are used; the function reads its 16 bits.
    fn half(&mut self, lowerer: &mut Lowerer, arg: &evocc_evoir::BlockArg) {
        if self.positions.take_float() {
            let transport = lowerer.fresh(RegClass::Simd32);
            self.args.push(transport);
            let half = half_from_transport(lowerer, &mut self.prologue, transport);
            lowerer.bind(&arg.value, half);
        } else {
            let wide = lowerer.fresh(RegClass::Gpr64);
            let half = lowerer.fresh(RegClass::Gpr32);
            self.args.push(wide);
            self.positions.take(1);
            self.prologue.push(MInst::Mov {
                dst: half,
                src: wide,
            });
            lowerer.bind(&arg.value, half);
        }
    }

    fn scalar(
        &mut self,
        lowerer: &mut Lowerer,
        arg: &evocc_evoir::BlockArg,
        entry: bool,
    ) -> Result<(), String> {
        if is_pair(&arg.value.ty) {
            // The filler is a real position that nothing reads, so that the
            // positional pinning of allocation gives the halves their slots.
            if entry && self.positions.pair_filler() {
                self.args.push(lowerer.fresh(RegClass::Gpr64));
                self.positions.take(1);
            }
            let (low, high) = lowerer.fresh_pair();
            lowerer.bind_pair(&arg.value, low, high);
            self.args.extend([low, high]);
            self.positions.take(2);
            return Ok(());
        }
        if entry && evocc_evoir::is_half_type(&arg.value.ty) {
            self.half(lowerer, arg);
            return Ok(());
        }
        let class = class_of(&arg.value.ty).map_err(|(code, _)| code.to_owned())?;
        if class.is_simd() {
            let reg = lowerer.fresh(class);
            lowerer.bind(&arg.value, reg);
            if !entry || self.positions.take_float() {
                self.args.push(reg);
            } else {
                // The bits arrive in an integer position and are moved back.
                let wide = lowerer.fresh(RegClass::Gpr64);
                self.args.push(wide);
                self.positions.take(1);
                float_from_bits(lowerer, &mut self.prologue, wide, reg);
            }
            return Ok(());
        }
        let reg = if entry && class == RegClass::Gpr32 {
            // The caller sign-extended the word; inside, its upper half is zero.
            let wide = lowerer.fresh(RegClass::Gpr64);
            let word = lowerer.fresh(RegClass::Gpr32);
            self.prologue.push(MInst::Mov {
                dst: word,
                src: wide,
            });
            lowerer.bind(&arg.value, word);
            wide
        } else {
            let reg = lowerer.fresh(class);
            lowerer.bind(&arg.value, reg);
            reg
        };
        self.args.push(reg);
        self.positions.take(1);
        Ok(())
    }
}

/// `dst := the floating-point value whose bits are in the low half or all of
/// `wide``.
fn float_from_bits(lowerer: &mut Lowerer, insts: &mut Vec<MInst>, wide: VReg, dst: VReg) {
    let (kind, bits) = if dst.class == RegClass::Simd32 {
        let narrow = lowerer.fresh(RegClass::Gpr32);
        insts.push(MInst::Mov {
            dst: narrow,
            src: wide,
        });
        (evocc_types::FloatKind::F32, narrow)
    } else {
        (evocc_types::FloatKind::F64, wide)
    };
    insts.push(MInst::Floating {
        strict: false,
        integer_bits: 0,
        dst,
        op: evocc_evoir::FloatingOp::FromBits,
        kind,
        args: vec![bits],
    });
}

/// The bits of a floating-point value in a `gpr32` or `gpr64` register.
fn float_bits(lowerer: &mut Lowerer, insts: &mut Vec<MInst>, value: VReg) -> VReg {
    let (kind, class) = if value.class == RegClass::Simd32 {
        (evocc_types::FloatKind::F32, RegClass::Gpr32)
    } else {
        (evocc_types::FloatKind::F64, RegClass::Gpr64)
    };
    let bits = lowerer.fresh(class);
    insts.push(MInst::Floating {
        strict: false,
        integer_bits: 0,
        dst: bits,
        op: evocc_evoir::FloatingOp::ToBits,
        kind,
        args: vec![value],
    });
    bits
}

/// The bits of a floating-point value as an argument register: a binary32
/// value sign-extended, as `fmv.x.w` leaves it.
fn float_to_bits(lowerer: &mut Lowerer, insts: &mut Vec<MInst>, value: VReg) -> VReg {
    let bits = float_bits(lowerer, insts, value);
    if bits.class == RegClass::Gpr32 {
        lowerer.sign_extend(insts, bits, 32, Width::X)
    } else {
        bits
    }
}

/// The bits of a floating-point value in a `gpr64` register, a binary32 value
/// with zero upper bits.
fn float_to_wide(lowerer: &mut Lowerer, insts: &mut Vec<MInst>, value: VReg) -> VReg {
    let bits = float_bits(lowerer, insts, value);
    if bits.class == RegClass::Gpr32 {
        let wide = lowerer.fresh(RegClass::Gpr64);
        insts.push(MInst::Mov {
            dst: wide,
            src: bits,
        });
        wide
    } else {
        bits
    }
}

/// The registers that hold a record result which LP64D returns by its pieces,
/// loaded out of the destination at `base` before `ret`.
pub(crate) fn return_pieces(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    base: VReg,
    shape: RecordShape,
) -> Option<Vec<VReg>> {
    let pieces = shape.lp64d?;
    let align = u64::from(lowerer.record_slot_alignment(shape));
    let mut values = Vec::new();
    for piece in pieces.iter() {
        let offset = u64::from(piece.offset);
        let bits = load_chunk(
            lowerer,
            insts,
            base,
            align,
            offset,
            Lp64dPieces::inside(piece, shape.size),
        );
        values.push(if piece.float {
            piece_value(lowerer, insts, bits, piece)
        } else {
            bits
        });
    }
    Some(values)
}

/// The registers a call defines for a record result that comes back by its
/// pieces, and the stores that put them in the destination.
fn piece_results(
    lowerer: &mut Lowerer,
    outputs: &mut Vec<VReg>,
    (shape, destination): (RecordShape, VReg),
) -> Vec<MInst> {
    let mut after = Vec::new();
    for piece in shape.lp64d.into_iter().flat_map(Lp64dPieces::iter) {
        let stored = if piece.float {
            let value = lowerer.fresh(piece_class(piece));
            outputs.push(value);
            float_to_wide(lowerer, &mut after, value)
        } else {
            let chunk = lowerer.fresh(RegClass::Gpr64);
            outputs.push(chunk);
            chunk
        };
        let align = u64::from(shape.align);
        let offset = u64::from(piece.offset);
        store_chunk(
            lowerer,
            &mut after,
            stored,
            destination,
            align,
            offset,
            Lp64dPieces::inside(piece, shape.size),
        );
    }
    after
}

/// The machine arguments of `block`; the shared rule for other targets.
pub(crate) fn block_arguments(
    target: Target,
    lowerer: &mut Lowerer,
    function: &Function,
    block: &Block,
    entry: bool,
) -> Result<(Vec<VReg>, Vec<MInst>, bool), String> {
    if !riscv64(target) {
        return arguments::lower_arguments(target, lowerer, function, block, entry);
    }
    let mut state = Entry {
        args: Vec::new(),
        prologue: Vec::new(),
        positions: Positions::default(),
    };
    // The marks of the entry block are the function's; a later block has none.
    let mark = |index: usize| {
        if entry {
            param_mark(&function.param_marks, index)
        } else {
            ParamMark::None
        }
    };
    let registers = || {
        block
            .args
            .iter()
            .enumerate()
            .filter(|(_, arg)| is_register_type(&arg.value.ty))
    };
    if let Some((_, arg)) = registers().find(|(index, _)| hidden_destination(mark(*index))) {
        let reg = lowerer.fresh(RegClass::Gpr64);
        lowerer.bind(&arg.value, reg);
        state.args.push(reg);
        state.positions.take(1);
    }
    for (index, arg) in registers() {
        match mark(index) {
            ParamMark::ByVal(shape) => state.record(lowerer, arg, shape),
            ParamMark::Sret(shape) if !hidden_destination(ParamMark::Sret(shape)) => {
                state.destination(lowerer, arg, shape);
            }
            ParamMark::Sret(_) => {}
            ParamMark::None | ParamMark::SignExtend => state.scalar(lowerer, arg, entry)?,
        }
    }
    if entry && function.variadic {
        let Positions {
            registers, words, ..
        } = state.positions;
        lowerer.named_arguments = Some((registers as u8, 0, words as u64 * 8));
    }
    Ok((state.args, state.prologue, false))
}

/// The named-argument facts of the shared lowering. RISC-V64 learns them from
/// the placement of the entry block (`block_arguments`).
pub(crate) fn named_arguments(target: Target, function: &Function, apple: bool) -> (u8, u8, u64) {
    // x86-64 learns them from its own plan at the entry block.
    if riscv64(target) || target.isa() == crate::Isa::X86_64 {
        (0, 0, 0)
    } else {
        named_argument_extent(target, function, apple)
    }
}

/// Lower a direct or indirect call for RISC-V64. `Ok(false)` leaves the
/// instruction to the shared rule.
pub(crate) fn lower_call(
    target: Target,
    signatures: &Signatures<'_>,
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    inst: &Inst,
) -> Result<bool, String> {
    if !riscv64(target) {
        return Ok(false);
    }
    match inst {
        Inst::Call {
            results,
            callee,
            args,
            arg_marks,
            returns_twice,
            ..
        } => {
            let marks = call_argument_marks(signatures.marks(callee), arg_marks, args.len());
            let anonymous = signatures.anonymous_start(callee);
            let (args, returned) = pass_arguments(lowerer, insts, args, (&marks, anonymous))?;
            let (results, after) = receive_results(lowerer, results, returned)?;
            insts.push(MInst::Bl {
                symbol: callee.clone(),
                args,
                results,
                fp_mode: None,
                returns_twice: *returns_twice,
            });
            insts.extend(after);
        }
        Inst::IndirectCall {
            results,
            callee,
            args,
            arg_marks,
            ..
        } => {
            let (marks, anonymous) = match &callee.ty {
                EvoIRType::FnPtr {
                    marks,
                    params,
                    variadic,
                    ..
                } => (marks.clone(), anonymous_start(*variadic, params)),
                _ => (Vec::new(), None),
            };
            let marks = call_argument_marks(&marks, arg_marks, args.len());
            let pointer = lowerer.reg(callee)?;
            let (args, returned) = pass_arguments(lowerer, insts, args, (&marks, anonymous))?;
            let (results, after) = receive_results(lowerer, results, returned)?;
            insts.push(MInst::Blr {
                target: pointer,
                args,
                results,
            });
            insts.extend(after);
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// The record result of at most two words that a call stores into its
/// destination after the call, with the destination's address.
type Returned = Option<(RecordShape, VReg)>;

/// The unread registers that put a two-word value aligned to 16 bytes where
/// its convention starts it: an anonymous one at an even register, and any
/// one that lies wholly on the stack at an even stack word. A filler is zero
/// rather than undefined, so that two lowerings of one unit agree byte for
/// byte, and it is a real position, so that the positional pinning of
/// allocation gives the halves their slots.
fn pair_fillers(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    registers: &mut Vec<VReg>,
    positions: &mut Positions,
    anonymous: bool,
) {
    if anonymous && positions.parity_filler() {
        registers.push(lowerer.word(insts, 0));
        positions.take(1);
    }
    if positions.pair_filler() {
        registers.push(lowerer.word(insts, 0));
        positions.take(1);
    }
}

/// The registers a call passes. A narrow integer is extended by its mark, a
/// word by its sign, and a filler of zero precedes a two-word value that would
/// start at an odd stack word. A record travels as its chunks or as the
/// pointer to its copy, and the destination of a record result above two words
/// is the first register. Every callee is treated as one another compiler
/// built.
fn pass_arguments(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    args: &[Value],
    (marks, anonymous): (&[ParamMark], Option<usize>),
) -> Result<(Vec<VReg>, Returned), String> {
    let marked = marked_types(&arg_types(args), marks);
    let ordinary = args.iter().filter(|value| is_register_type(&value.ty));
    let mut registers = Vec::new();
    let mut positions = Positions::default();
    let mut returned = None;
    for (value, (_, mark)) in ordinary.clone().zip(&marked) {
        if hidden_destination(*mark) {
            registers.push(lowerer.reg(value)?);
            positions.take(1);
        }
    }
    for (position, (value, (_, mark))) in ordinary.zip(&marked).enumerate() {
        let anonymous = anonymous.is_some_and(|start| position >= start);
        match *mark {
            ParamMark::Sret(shape) if !hidden_destination(*mark) => {
                returned = Some((shape, lowerer.reg(value)?));
            }
            ParamMark::Sret(_) => {}
            ParamMark::ByVal(shape) => {
                let base = lowerer.reg(value)?;
                if let Some(pieces) = pieces_of(shape, &positions).filter(|_| !anonymous) {
                    for piece in pieces.iter() {
                        let (align, offset) = (u64::from(shape.align), u64::from(piece.offset));
                        let bytes = Lp64dPieces::inside(piece, shape.size);
                        let bits = load_chunk(lowerer, insts, base, align, offset, bytes);
                        if piece.float {
                            let float = piece_value(lowerer, insts, bits, piece);
                            positions.take_float();
                            registers.push(float);
                        } else {
                            positions.take(1);
                            registers.push(bits);
                        }
                    }
                    continue;
                }
                let Some(chunks) = chunks_of(shape) else {
                    registers.push(base);
                    positions.take(1);
                    continue;
                };
                if aligned_pair(shape, &chunks) {
                    pair_fillers(lowerer, insts, &mut registers, &mut positions, anonymous);
                }
                let mut offset = 0;
                for size in chunks {
                    let align = u64::from(shape.align);
                    registers.push(load_chunk(lowerer, insts, base, align, offset, size));
                    positions.take(1);
                    offset += size;
                }
            }
            ParamMark::None | ParamMark::SignExtend => {
                if is_pair(&value.ty) {
                    pair_fillers(lowerer, insts, &mut registers, &mut positions, anonymous);
                    registers.extend(lowerer.registers(value)?);
                    positions.take(2);
                    continue;
                }
                let reg = lowerer.reg(value)?;
                if evocc_evoir::is_half_type(&value.ty) {
                    // A half takes the next floating-point register, NaN-boxed.
                    // Without one, or in an anonymous position, its 16 bits take
                    // an integer position: sign-extended for an anonymous half
                    // and zero-extended for a named one, as GCC 14 does.
                    if !anonymous && positions.take_float() {
                        registers.push(half_to_transport(lowerer, insts, reg));
                    } else {
                        registers.push(if anonymous {
                            lowerer.sign_extend(insts, reg, 16, Width::X)
                        } else {
                            lowerer.zero_extend(insts, reg, 16, Width::X)
                        });
                        positions.take(1);
                    }
                    continue;
                }
                if reg.class.is_simd() {
                    if !anonymous && positions.take_float() {
                        registers.push(reg);
                    } else {
                        registers.push(float_to_bits(lowerer, insts, reg));
                        positions.take(1);
                    }
                    continue;
                }
                registers.push(match value.ty {
                    EvoIRType::Bits(bits) if bits < 32 && *mark != ParamMark::SignExtend => {
                        lowerer.zero_extend(insts, reg, bits, Width::X)
                    }
                    EvoIRType::Bits(bits) if bits <= 32 => {
                        lowerer.sign_extend(insts, reg, bits, Width::X)
                    }
                    _ => reg,
                });
                positions.take(1);
            }
        }
    }
    Ok((registers, returned))
}

/// The registers a call defines, and the moves that take each word from the
/// low half of its sign-extended result. A record result of at most two words
/// comes back in `a0` and `a1` and is stored into its destination.
fn receive_results(
    lowerer: &mut Lowerer,
    results: &[Value],
    returned: Returned,
) -> Result<(Vec<VReg>, Vec<MInst>), String> {
    let mut outputs = Vec::new();
    let mut after = Vec::new();
    for value in results.iter().filter(|value| is_register_type(&value.ty)) {
        if is_pair(&value.ty) {
            let (low, high) = lowerer.fresh_pair();
            lowerer.bind_pair(value, low, high);
            outputs.extend([low, high]);
            continue;
        }
        if evocc_evoir::is_half_type(&value.ty) {
            let transport = lowerer.fresh(RegClass::Simd32);
            outputs.push(transport);
            let half = half_from_transport(lowerer, &mut after, transport);
            lowerer.bind(value, half);
            continue;
        }
        let class = class_of(&value.ty).map_err(|(code, _)| code.to_owned())?;
        if class.is_simd() {
            let reg = lowerer.fresh(class);
            outputs.push(reg);
            lowerer.bind(value, reg);
            continue;
        }
        let wide = lowerer.fresh(RegClass::Gpr64);
        outputs.push(wide);
        if class == RegClass::Gpr32 {
            let word = lowerer.fresh(RegClass::Gpr32);
            after.push(MInst::Mov {
                dst: word,
                src: wide,
            });
            lowerer.bind(value, word);
        } else {
            lowerer.bind(value, wide);
        }
    }
    after.extend(match returned {
        Some((shape, destination)) if shape.lp64d.is_some() => {
            piece_results(lowerer, &mut outputs, (shape, destination))
        }
        _ => call_record_result(lowerer, &mut outputs, returned),
    });
    let floats = outputs.iter().filter(|reg| reg.class.is_simd()).count();
    if outputs.len() - floats > general_results() || floats > float_results() {
        return Err(format!(
            "a call with {} general and {floats} floating-point result registers; the backend returns at most eight, in a0 to a7, and two, in fa0 and fa1",
            outputs.len() - floats
        ));
    }
    Ok((outputs, after))
}

/// Sign-extend every returned word to 64 bits, as LP64D returns it.
pub(crate) fn widen_results(target: Target, lowerer: &mut Lowerer) {
    if !riscv64(target) {
        return;
    }
    let mut next = lowerer.next_vreg;
    for block in &mut lowerer.blocks {
        let MTerm::Ret { values } = &mut block.term else {
            continue;
        };
        for value in values
            .iter_mut()
            .filter(|value| value.class == RegClass::Gpr32)
        {
            let wide = VReg::new(next, RegClass::Gpr64);
            next += 1;
            block.insts.push(MInst::Extend {
                op: ExtOp::Sxtw,
                dst: wide,
                src: *value,
            });
            *value = wide;
        }
    }
    lowerer.next_vreg = next;
}

/// A form outside the implemented milestones and where the design admits it.
#[derive(Clone, Copy)]
struct Form(&'static str, &'static str);

const BFLOAT: Form = Form(
    "bfloat16 floating point",
    "GCC 14 has no bfloat16 type without Zfbfmin",
);
const FLOATING_RECORDS: Form = Form(
    "records with floating-point or vector members",
    "RISC-V64 marks them by lp64d pieces, not by hfa or hva",
);
const MODULE_ASSEMBLY: Form = Form("file-scope assembly", "not implemented");
const AES: Form = Form("vector registers", "outside R07");
const PATCHABLE: Form = Form("a patchable function entry", "");
const SECTIONS: Form = Form("an explicit section", "");
const ALIASES: Form = Form("symbol aliases", "");

/// The refusal detail of a form outside the RISC-V64 scope.
pub(crate) fn outside(subject: &str, admitted: &str) -> String {
    if admitted.is_empty() {
        format!("outside the RISC-V64 scope: {subject}")
    } else {
        format!("outside the RISC-V64 scope: {subject} ({admitted})")
    }
}

/// The values of `types` and the registers they take: two general ones for a
/// pair, one general or one floating-point register otherwise.
fn result_registers<'a>(types: impl IntoIterator<Item = &'a EvoIRType>) -> (usize, usize, usize) {
    types.into_iter().filter(|ty| is_register_type(ty)).fold(
        (0, 0, 0),
        |(values, general, floats), ty| {
            if evocc_evoir::is_half_type(ty) || class_of(ty).is_ok_and(|class| class.is_simd()) {
                (values + 1, general, floats + 1)
            } else {
                (values + 1, general + 1 + usize::from(is_pair(ty)), floats)
            }
        },
    )
}

/// Refuse every form outside the RISC-V64 scope by name, before lowering. The shared
/// scan already refuses more than two result values (`E4013`); this one also
/// counts a pair as two registers.
pub(crate) fn scan_module(target: Target, module: &Module, refusals: &mut Vec<Refusal>) {
    if !riscv64(target) {
        return;
    }
    let mut scan = Scan {
        refusals,
        function: String::new(),
        seen: BTreeSet::new(),
    };
    for (present, form) in [
        (!module.aliases.is_empty(), ALIASES),
        (!module.assembly.is_empty(), MODULE_ASSEMBLY),
    ] {
        if present {
            scan.refuse(E4009, 0, 0, form);
        }
    }
    for function in &module.functions {
        scan.function(module, function);
    }
}

/// One report per form and function, at its first occurrence.
struct Scan<'a> {
    refusals: &'a mut Vec<Refusal>,
    function: String,
    seen: BTreeSet<&'static str>,
}

impl Scan<'_> {
    fn refuse(&mut self, code: (&'static str, &'static str), block: u32, index: usize, form: Form) {
        if self.seen.insert(form.0) {
            self.push(code, block, index, outside(form.0, form.1));
        }
    }

    fn push(
        &mut self,
        code: (&'static str, &'static str),
        block: u32,
        index: usize,
        detail: String,
    ) {
        self.refusals.push(Refusal {
            function: self.function.clone(),
            block,
            index,
            code: code.0,
            name: code.1,
            detail,
        });
    }

    fn results(&mut self, block: u32, index: usize, subject: String, types: &[EvoIRType]) {
        let (values, general, floats) = result_registers(types);
        if values <= general_results() && (general > general_results() || floats > float_results())
        {
            self.push(
                E4013,
                block,
                index,
                format!("{subject} {general} general and {floats} floating-point result registers; the backend returns at most eight, in a0 to a7, and two, in fa0 and fa1"),
            );
        }
    }

    fn types(&mut self, block: u32, index: usize, ty: &EvoIRType) {
        if evocc_evoir::floating_kind(ty) == Some(evocc_types::FloatKind::BF16) {
            self.refuse(E4009, block, index, BFLOAT);
        }
    }

    fn function(&mut self, module: &Module, function: &Function) {
        self.function = function.name.clone();
        self.seen.clear();
        let entry = function.blocks.first().map_or(0, |block| block.id);
        for (present, form) in [
            (
                function.param_marks.iter().any(floating_record),
                FLOATING_RECORDS,
            ),
            (
                function
                    .patchable_entry
                    .is_some_and(|(total, _)| total != 0),
                PATCHABLE,
            ),
            (function.section.is_some(), SECTIONS),
        ] {
            if present {
                self.refuse(E4009, entry, 0, form);
            }
        }
        let subject = format!("@{} returns", function.name);
        self.results(entry, 0, subject, &function.ret_tys);
        for ty in function
            .params
            .iter()
            .map(|param| &param.ty)
            .chain(&function.ret_tys)
        {
            self.types(entry, 0, ty);
        }
        for block in &function.blocks {
            for arg in &block.args {
                self.types(block.id, 0, &arg.value.ty);
            }
            let insts = block.insts.iter().chain(std::iter::once(&block.terminator));
            for (index, inst) in insts.enumerate() {
                self.inst(module, block.id, index, inst);
            }
        }
    }

    fn inst(&mut self, module: &Module, block: u32, index: usize, inst: &Inst) {
        for value in inst_results(inst).into_iter().chain(inst_uses(inst)) {
            self.types(block, index, &value.ty);
        }
        let form = match inst {
            Inst::Floating(_) | Inst::StrictFloating(_) => return,
            // A vector is its bits in general registers; only the AES forms of
            // Arm need a vector register.
            Inst::Vector(vector) if matches!(vector.op, evocc_evoir::VectorOp::Aes(_)) => {
                return self.refuse(E4002, block, index, AES)
            }
            Inst::Vector(_) => return,
            // An `asm goto` has no expansion: its edges need the allocator.
            Inst::AsmGoto { .. } => Form("asm goto", "outside R07"),
            Inst::Call {
                callee,
                arg_marks,
                results,
                ..
            } => {
                let target = module.symbol_target(callee);
                let functions = module.functions.iter().filter(|f| f.name == target);
                let declares = module.declares.iter().filter(|d| &d.name == callee);
                let marks = functions
                    .flat_map(|f| &f.param_marks)
                    .chain(declares.flat_map(|d| &d.param_marks))
                    .chain(arg_marks);
                return self.call(
                    block,
                    index,
                    marks,
                    format!("a call to @{callee} takes"),
                    results,
                );
            }
            Inst::IndirectCall {
                callee,
                arg_marks,
                results,
                ..
            } => {
                let marks = match &callee.ty {
                    EvoIRType::FnPtr { marks, .. } => marks.as_slice(),
                    _ => &[][..],
                };
                let marks = marks.iter().chain(arg_marks);
                return self.call(
                    block,
                    index,
                    marks,
                    "an indirect call takes".into(),
                    results,
                );
            }
            _ => return,
        };
        self.refuse(E4009, block, index, form);
    }

    fn call<'m>(
        &mut self,
        block: u32,
        index: usize,
        mut marks: impl Iterator<Item = &'m ParamMark>,
        subject: String,
        results: &[Value],
    ) {
        if marks.any(floating_record) {
            self.refuse(E4009, block, index, FLOATING_RECORDS);
        }
        let types: Vec<EvoIRType> = results.iter().map(|value| value.ty.clone()).collect();
        self.results(block, index, subject, &types);
    }
}

/// Whether a record mark names an AArch64 aggregate, which the RISC-V64 front
/// end never writes.
fn floating_record(mark: &ParamMark) -> bool {
    mark.shape()
        .is_some_and(|shape| shape.floating.is_some() || shape.vector.is_some())
}
