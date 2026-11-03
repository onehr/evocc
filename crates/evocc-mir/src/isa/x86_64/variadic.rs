//! The variable-argument forms of M3 (design Section 3.3, psABI 3.5.7).
//!
//! `va_list` is one `__va_list_tag`: `gp_offset` and `fp_offset` index the
//! register save area that the prologue fills (`emit/frame.rs`), and
//! `overflow_arg_area` points at the next argument on the caller's stack. An
//! argument comes from the save area while every register that it needs is
//! still there, and from the overflow area otherwise. A record needs all its
//! eightbytes in registers or none, as a call passes it.

use super::{
    abi::{VaListLayout, X86_64Abi},
    classification::{pieces, Piece},
};
use crate::lower::blocks::BlockCursor;
use crate::lower::*;

/// What one `va_arg` takes: the eightbytes of each bank that it needs from the
/// save area, and the bytes and the alignment that it takes from the overflow
/// area when the registers do not suffice.
struct Need {
    general: u64,
    vector: u64,
    slot: u64,
    alignment: u64,
    /// The pieces of a record that travels in registers.
    pieces: Vec<Piece>,
}

fn need(access: &evocc_evoir::VariadicAccess) -> Result<Need, String> {
    let (general, vector, slot, alignment, parts) = match &access.op {
        VariadicOp::Arg(result) => match &result.ty {
            EvoIRType::Bits(128) => (2, 0, 16, 16, Vec::new()),
            EvoIRType::F64 | EvoIRType::F16 => (0, 1, 8, 8, Vec::new()),
            // An x87 value is always in memory: 16 bytes, aligned to 16.
            EvoIRType::F80 => (0, 0, 16, 16, Vec::new()),
            EvoIRType::Ptr(_) | EvoIRType::FnPtr { .. } | EvoIRType::Bits(32 | 64) => {
                (1, 0, 8, 8, Vec::new())
            }
            // An integer vector of 1, 2 or 4 bytes is INTEGER, one of 8 bytes
            // SSE, and one of 16 bytes SSE and SSEUP: a whole save slot.
            vector @ EvoIRType::Vec(..) => match vector_bytes(vector) {
                Some(1 | 2 | 4) => (1, 0, 8, 8, Vec::new()),
                Some(8) => (0, 1, 8, 8, Vec::new()),
                _ => (0, 1, 16, 16, Vec::new()),
            },
            other => return Err(format!("a va_arg of {other:?} has no x86-64 procedure")),
        },
        VariadicOp::ArgRecord { shape, .. } => {
            let parts = pieces(*shape)?;
            let vector = parts.iter().filter(|piece| piece.sse).count() as u64;
            (
                parts.len() as u64 - vector,
                vector,
                shape.size.next_multiple_of(8),
                u64::from(shape.align).max(8),
                parts,
            )
        }
        VariadicOp::Start | VariadicOp::End => unreachable!("only an argument takes a slot"),
    };
    Ok(Need {
        general,
        vector,
        slot,
        alignment,
        pieces: parts,
    })
}

/// Lower `va_start`, `va_arg` and `va_end` for x86-64. `Ok(false)` leaves the
/// instruction to the shared rule.
pub(crate) fn lower_access(
    lowerer: &mut Lowerer,
    cursor: &mut BlockCursor,
    block: &Block,
    index: usize,
    inst: &Inst,
) -> Result<bool, String> {
    let Inst::VaAccess(access) = inst else {
        return Ok(false);
    };
    let LoweringAbi::X86_64(abi) = lowerer.abi else {
        return Ok(false);
    };
    match &access.op {
        VariadicOp::Start => start(lowerer, &mut cursor.insts, abi, &access.list)?,
        VariadicOp::End => {}
        _ => Selection::new(lowerer, abi, (access, block, index))?.lower(lowerer, cursor)?,
    }
    lowerer.address_preparation = AddressPreparation::default();
    Ok(true)
}

fn store(insts: &mut Vec<MInst>, (src, kind): (VReg, StoreKind), base: VReg, offset: i64) {
    insts.push(MInst::Store {
        align: 0,
        src,
        base,
        offset,
        kind,
        volatile: false,
        mask: None,
        transport: false,
    });
}

fn load(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    base: VReg,
    offset: i64,
    (class, kind): (RegClass, LoadKind),
) -> VReg {
    let dst = lowerer.fresh(class);
    insts.push(MInst::Load {
        align: 0,
        dst,
        base,
        offset,
        kind,
        volatile: false,
        mask: None,
        transport: false,
    });
    dst
}

/// `va_start`: the offsets that the named arguments leave, the first
/// anonymous argument on the stack and the save area of the prologue.
fn start(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    abi: &X86_64Abi,
    list: &Value,
) -> Result<(), String> {
    let (general, vector, stack_bytes) = lowerer
        .named_arguments
        .ok_or_else(|| "a va_start outside a variadic function".to_owned())?;
    let ap = lowerer.reg(list)?;
    let layout = abi.va_list;
    let general_bytes = abi.facts.variadic_save_area_bytes(0);
    for (offset, value) in [
        (layout.general_offset, 8 * u64::from(general)),
        (layout.vector_offset, general_bytes + 16 * u64::from(vector)),
    ] {
        let word = lowerer.fresh(RegClass::Gpr32);
        insts.push(MInst::MovImm {
            dst: word,
            imm: value,
        });
        store(insts, (word, StoreKind::W), ap, offset);
    }
    let incoming = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::FrameAddress {
        dst: incoming,
        place: FramePlace::IncomingStack,
    });
    let overflow = if stack_bytes == 0 {
        incoming
    } else {
        lowerer.binary_imm(insts, BinOp::Add, incoming, stack_bytes, Width::X)
    };
    store(
        insts,
        (overflow, StoreKind::P),
        ap,
        layout.overflow_arg_area,
    );
    let top = lowerer.fresh(RegClass::Gpr64);
    insts.push(MInst::FrameAddress {
        dst: top,
        place: FramePlace::RegisterSaveTop,
    });
    let saved = lowerer.binary_imm(insts, BinOp::Sub, top, general_bytes, Width::X);
    store(insts, (saved, StoreKind::P), ap, layout.reg_save_area);
    Ok(())
}

/// The blocks of one `va_arg`.
struct Selection<'a> {
    access: &'a evocc_evoir::VariadicAccess,
    layout: VaListLayout,
    /// The last offset of each save area from which the read still fits.
    limits: [u64; 2],
    need: Need,
    ap: VReg,
    /// The registers that the code after the instruction reads, and the
    /// destination of a record.
    carried: Vec<VReg>,
    destination: Option<usize>,
    in_registers: u32,
    check_vector: u32,
    in_stack: u32,
    merge: u32,
}

impl<'a> Selection<'a> {
    fn new(
        lowerer: &mut Lowerer,
        abi: &X86_64Abi,
        (access, block, index): (&'a evocc_evoir::VariadicAccess, &Block, usize),
    ) -> Result<Self, String> {
        let need = need(access)?;
        let mut carried = live_across(lowerer, block, index + 1);
        // The destination is an input of this instruction, so a last use still
        // has to cross the selection blocks.
        let destination = if let VariadicOp::ArgRecord { destination, .. } = &access.op {
            let destination = lowerer.reg(destination)?;
            Some(
                carried
                    .iter()
                    .position(|reg| *reg == destination)
                    .unwrap_or_else(|| {
                        carried.push(destination);
                        carried.len() - 1
                    }),
            )
        } else {
            None
        };
        let general_area = abi.facts.variadic_save_area_bytes(0);
        let total = general_area + abi.facts.variadic_save_area_bytes(1);
        Ok(Self {
            access,
            layout: abi.va_list,
            // `gp_offset <= 48 - 8n` and `fp_offset <= 176 - 16n`.
            limits: [
                general_area.saturating_sub(8 * need.general),
                total.saturating_sub(16 * need.vector),
            ],
            need,
            ap: lowerer.reg(&access.list)?,
            carried,
            destination,
            in_registers: lowerer.fresh_block(),
            check_vector: lowerer.fresh_block(),
            in_stack: lowerer.fresh_block(),
            merge: lowerer.fresh_block(),
        })
    }

    /// Fresh registers for the carried ones and the list.
    fn parameters(&self, lowerer: &mut Lowerer) -> Vec<VReg> {
        let mut shape = self.carried.clone();
        shape.push(self.ap);
        fresh_like(lowerer, &shape)
    }

    fn is_record(&self) -> bool {
        matches!(self.access.op, VariadicOp::ArgRecord { .. })
    }

    /// Compare the offset field `offset` of the list with `limit`.
    fn compare(
        lowerer: &mut Lowerer,
        insts: &mut Vec<MInst>,
        ap: VReg,
        (offset, limit): (i64, u64),
    ) -> VReg {
        let value = load(lowerer, insts, ap, offset, (RegClass::Gpr64, LoadKind::W));
        let flags = lowerer.fresh(RegClass::Flags);
        insts.push(MInst::CmpImm {
            dst: flags,
            lhs: value,
            imm: limit,
            width: Width::X,
        });
        flags
    }

    /// The branch of a block that ends in a test of an offset: registers when
    /// it fits, the stack when it does not.
    fn branch(flags: VReg, (taken, untaken): (u32, u32), arguments: &[VReg]) -> MTerm {
        MTerm::BCond {
            flags,
            cond: Cond::Ls,
            taken,
            taken_args: arguments.to_vec(),
            untaken,
            untaken_args: arguments.to_vec(),
        }
    }

    /// Copy a record from `source` into its destination, `destination` being
    /// the register that holds it in the block at hand.
    fn copy(
        &self,
        lowerer: &mut Lowerer,
        insts: &mut Vec<MInst>,
        (destination, source): (VReg, VReg),
        (size, offset): (u64, u64),
    ) {
        let VariadicOp::ArgRecord { shape, .. } = &self.access.op else {
            return;
        };
        let destination = if offset == 0 {
            destination
        } else {
            lowerer.binary_imm(insts, BinOp::Add, destination, offset, Width::X)
        };
        insts.push(MInst::MemCopy {
            dst: destination,
            src: source,
            size,
            align: shape.align.min(8),
            volatile: evocc_memory::CopyVolatility::None,
        });
    }

    /// The overflow area: the argument's address, aligned as the argument is,
    /// and the area moved past its slot.
    fn read_stack(&self, lowerer: &mut Lowerer, insts: &mut Vec<MInst>, ap: VReg) -> VReg {
        let raw = load(
            lowerer,
            insts,
            ap,
            self.layout.overflow_arg_area,
            (RegClass::Gpr64, LoadKind::P),
        );
        let address = if self.need.alignment == 16 {
            round_to_sixteen(lowerer, insts, raw)
        } else {
            raw
        };
        let bumped = lowerer.binary_imm(insts, BinOp::Add, address, self.need.slot, Width::X);
        store(
            insts,
            (bumped, StoreKind::P),
            ap,
            self.layout.overflow_arg_area,
        );
        address
    }

    /// The save area: the address of the first register that the argument
    /// takes in each bank, the offsets moved past it and the pieces of a
    /// record copied. Returns the address of a scalar.
    fn read_registers(
        &self,
        lowerer: &mut Lowerer,
        insts: &mut Vec<MInst>,
        params: &[VReg],
    ) -> VReg {
        let ap = params[self.carried.len()];
        let saved = load(
            lowerer,
            insts,
            ap,
            self.layout.reg_save_area,
            (RegClass::Gpr64, LoadKind::P),
        );
        let mut first = [None, None];
        for (bank, (field, count, step)) in [
            (self.layout.general_offset, self.need.general, 8),
            (self.layout.vector_offset, self.need.vector, 16),
        ]
        .into_iter()
        .enumerate()
        {
            if count == 0 {
                continue;
            }
            let offset = load(lowerer, insts, ap, field, (RegClass::Gpr64, LoadKind::W));
            first[bank] = Some(lowerer.binary(insts, BinOp::Add, saved, offset, Width::X));
            let next = lowerer.binary_imm(insts, BinOp::Add, offset, count * step, Width::X);
            store(insts, (next, StoreKind::W), ap, field);
        }
        let mut address = first[0]
            .or(first[1])
            .expect("a register read takes a register");
        if let Some(destination) = self.destination {
            let mut taken = [0_u64; 2];
            for piece in &self.need.pieces {
                let bank = usize::from(piece.sse);
                let base = first[bank].expect("a piece takes a register of its bank");
                let at = taken[bank] * if piece.sse { 16 } else { 8 };
                taken[bank] += 1;
                let source = if at == 0 {
                    base
                } else {
                    lowerer.binary_imm(insts, BinOp::Add, base, at, Width::X)
                };
                self.copy(
                    lowerer,
                    insts,
                    (params[destination], source),
                    (piece.size, piece.offset),
                );
            }
            address = saved;
        }
        address
    }

    fn lower(self, lowerer: &mut Lowerer, cursor: &mut BlockCursor) -> Result<(), String> {
        let width = self.carried.len();
        let record = self.is_record();
        let mut all = self.carried.clone();
        all.push(self.ap);
        // The merge block takes the address of a scalar as its last parameter.
        let merged_address = !record;
        if self.need.slot == 0 {
            // An empty record takes nothing.
            return Ok(());
        }
        if self.need.general == 0 && self.need.vector == 0 {
            // A record of class MEMORY, or an x87 value: the stack alone, with
            // no new block.
            let address = self.read_stack(lowerer, &mut cursor.insts, self.ap);
            if let VariadicOp::Arg(result) = &self.access.op {
                let class = class_of(&result.ty).map_err(|(code, _)| code.to_owned())?;
                let dst = load(
                    lowerer,
                    &mut cursor.insts,
                    address,
                    0,
                    (class, load_kind(&result.ty)?),
                );
                lowerer.bind(result, dst);
            }
            if let Some(destination) = self.destination {
                let VariadicOp::ArgRecord { shape, .. } = &self.access.op else {
                    unreachable!()
                };
                self.copy(
                    lowerer,
                    &mut cursor.insts,
                    (self.carried[destination], address),
                    (shape.size, 0),
                );
            }
            return Ok(());
        }
        // `if gp_offset <= limit`, then `if fp_offset <= limit` for a record
        // that needs both banks.
        let (field, limit) = if self.need.general == 0 {
            (self.layout.vector_offset, self.limits[1])
        } else {
            (self.layout.general_offset, self.limits[0])
        };
        let flags = Self::compare(lowerer, &mut cursor.insts, self.ap, (field, limit));
        let second = self.need.general > 0 && self.need.vector > 0;
        let next = if second {
            self.check_vector
        } else {
            self.in_registers
        };
        lowerer.blocks.push(MBlock {
            id: cursor.id,
            args: std::mem::take(&mut cursor.args),
            insts: std::mem::take(&mut cursor.insts),
            term: Self::branch(flags, (next, self.in_stack), &all),
        });
        if second {
            let params = self.parameters(lowerer);
            let mut body = Vec::new();
            let flags = Self::compare(
                lowerer,
                &mut body,
                params[width],
                (self.layout.vector_offset, self.limits[1]),
            );
            let term = Self::branch(flags, (self.in_registers, self.in_stack), &params);
            lowerer.blocks.push(MBlock {
                id: self.check_vector,
                args: params,
                insts: body,
                term,
            });
        }
        let params = self.parameters(lowerer);
        let mut body = Vec::new();
        let address = self.read_registers(lowerer, &mut body, &params);
        let mut onward = params[..width].to_vec();
        if merged_address {
            onward.push(address);
        }
        lowerer.blocks.push(MBlock {
            id: self.in_registers,
            args: params,
            insts: body,
            term: MTerm::B {
                target: self.merge,
                args: onward,
            },
        });
        let params = self.parameters(lowerer);
        let mut body = Vec::new();
        let address = self.read_stack(lowerer, &mut body, params[width]);
        if let (Some(destination), VariadicOp::ArgRecord { shape, .. }) =
            (self.destination, &self.access.op)
        {
            self.copy(
                lowerer,
                &mut body,
                (params[destination], address),
                (shape.size, 0),
            );
        }
        let mut onward = params[..width].to_vec();
        if merged_address {
            onward.push(address);
        }
        lowerer.blocks.push(MBlock {
            id: self.in_stack,
            args: params,
            insts: body,
            term: MTerm::B {
                target: self.merge,
                args: onward,
            },
        });
        self.merge(lowerer, cursor)
    }

    /// The block after the instruction: it loads a scalar from the address
    /// that the two paths agree on, and names the carried registers anew.
    fn merge(&self, lowerer: &mut Lowerer, cursor: &mut BlockCursor) -> Result<(), String> {
        let mut shape = self.carried.clone();
        if !self.is_record() {
            shape.push(VReg::new(0, RegClass::Gpr64));
        }
        let params = fresh_like(lowerer, &shape);
        let mut body = Vec::new();
        if let VariadicOp::Arg(result) = &self.access.op {
            let address = params[self.carried.len()];
            if is_pair(&result.ty) {
                let (low, high) = lowerer.fresh_pair();
                body.push(MInst::Ldp {
                    rt1: low,
                    rt2: high,
                    base: address,
                    offset: 0,
                    writeback: false,
                    volatile: false,
                });
                lowerer.bind_pair(result, low, high);
            } else {
                let kind = load_kind(&result.ty)?;
                let class = class_of(&result.ty).map_err(|(code, _)| code.to_owned())?;
                let dst = load(lowerer, &mut body, address, 0, (class, kind));
                lowerer.bind(result, dst);
            }
        }
        let rebind: HashMap<u32, VReg> = self
            .carried
            .iter()
            .zip(&params)
            .map(|(old, fresh)| (old.id, *fresh))
            .collect();
        for reg in lowerer.map.values_mut().chain(lowerer.high.values_mut()) {
            if let Some(fresh) = rebind.get(&reg.id) {
                *reg = *fresh;
            }
        }
        cursor.id = self.merge;
        cursor.args = params;
        cursor.insts = body;
        Ok(())
    }
}
