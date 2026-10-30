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

use crate::isa::riscv64::abi::{LINUX, LINUX_RECORD_REGISTER_BYTES};
use crate::lower::*;

fn riscv64(target: Target) -> bool {
    target.isa() == crate::Isa::Riscv64
}

fn general_arguments() -> usize {
    LINUX.argument_banks[general_bank()].count()
}

fn general_results() -> usize {
    LINUX.result_banks[general_bank()].count()
}

/// The registers and stack words an argument list has used so far.
#[derive(Default)]
struct Positions {
    registers: usize,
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
fn hidden_destination(mark: ParamMark) -> bool {
    matches!(mark, ParamMark::Sret(shape) if shape.size > LINUX_RECORD_REGISTER_BYTES)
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
        let class = class_of(&arg.value.ty).map_err(|(code, _)| code.to_owned())?;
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
    Ok((state.args, state.prologue, false))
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
            let (args, returned) = pass_arguments(lowerer, insts, args, &marks)?;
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
            let marks = match &callee.ty {
                EvoIRType::FnPtr { marks, .. } => marks.clone(),
                _ => Vec::new(),
            };
            let marks = call_argument_marks(&marks, arg_marks, args.len());
            let pointer = lowerer.reg(callee)?;
            let (args, returned) = pass_arguments(lowerer, insts, args, &marks)?;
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
    marks: &[ParamMark],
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
    for (value, (_, mark)) in ordinary.zip(&marked) {
        match *mark {
            ParamMark::Sret(shape) if !hidden_destination(*mark) => {
                returned = Some((shape, lowerer.reg(value)?));
            }
            ParamMark::Sret(_) => {}
            ParamMark::ByVal(shape) => {
                let base = lowerer.reg(value)?;
                let Some(chunks) = chunks_of(shape) else {
                    registers.push(base);
                    positions.take(1);
                    continue;
                };
                if aligned_pair(shape, &chunks) && positions.pair_filler() {
                    registers.push(lowerer.word(insts, 0));
                    positions.take(1);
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
                    if positions.pair_filler() {
                        // Zero rather than undefined, so that two lowerings of
                        // one unit agree byte for byte.
                        registers.push(lowerer.word(insts, 0));
                        positions.take(1);
                    }
                    registers.extend(lowerer.registers(value)?);
                    positions.take(2);
                    continue;
                }
                let reg = lowerer.reg(value)?;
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
        let class = class_of(&value.ty).map_err(|(code, _)| code.to_owned())?;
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
    after.extend(call_record_result(lowerer, &mut outputs, returned));
    if outputs.len() > general_results() {
        return Err(format!(
            "a call with {} result registers; the backend returns at most eight, in a0 to a7",
            outputs.len()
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

const FLOATING: Form = Form("floating point", "design milestone M3");
const VARARGS: Form = Form("varargs", "design milestone M3");
const FLOATING_RECORDS: Form = Form(
    "records with floating-point or vector members",
    "design milestone M3",
);
const TLS: Form = Form("thread-local storage", "design milestone M2");
const MODULE_ASSEMBLY: Form = Form("file-scope assembly", "design milestone M4");
const VECTORS: Form = Form("vectors", "outside R07");
const PATCHABLE: Form = Form("a patchable function entry", "");
const SECTIONS: Form = Form("an explicit section", "");
const ALIASES: Form = Form("symbol aliases", "");
const LIFECYCLE: Form = Form("constructors and destructors", "");

/// The refusal detail of a form outside the admitted scope, M2.
pub(crate) fn outside(subject: &str, admitted: &str) -> String {
    if admitted.is_empty() {
        format!("outside RISC-V64 M2: {subject}")
    } else {
        format!("outside RISC-V64 M2: {subject} ({admitted})")
    }
}

/// The result registers that `types` take: two for a pair, one otherwise.
fn result_registers<'a>(types: impl IntoIterator<Item = &'a EvoIRType>) -> (usize, usize) {
    types
        .into_iter()
        .filter(|ty| is_register_type(ty))
        .fold((0, 0), |(values, registers), ty| {
            (values + 1, registers + 1 + usize::from(is_pair(ty)))
        })
}

/// Refuse every form outside RISC-V64 M2 by name, before lowering. The shared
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
        (!module.tls.is_empty(), TLS),
        (!module.aliases.is_empty(), ALIASES),
        (!module.lifecycle.is_empty(), LIFECYCLE),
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
        let (values, registers) = result_registers(types);
        if values <= general_results() && registers > general_results() {
            self.push(
                E4013,
                block,
                index,
                format!("{subject} {registers} result registers; the backend returns at most eight, in a0 to a7"),
            );
        }
    }

    fn types(&mut self, block: u32, index: usize, ty: &EvoIRType) {
        if evocc_evoir::floating_kind(ty).is_some() {
            self.refuse(E4009, block, index, FLOATING);
        }
        if matches!(ty, EvoIRType::Vec(..)) {
            self.refuse(E4002, block, index, VECTORS);
        }
    }

    fn function(&mut self, module: &Module, function: &Function) {
        self.function = function.name.clone();
        self.seen.clear();
        let entry = function.blocks.first().map_or(0, |block| block.id);
        for (present, form) in [
            (function.variadic, VARARGS),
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
            Inst::Floating(_) | Inst::StrictFloating(_) => FLOATING,
            Inst::Vector(_) => return self.refuse(E4002, block, index, VECTORS),
            Inst::TlsAddr(_) => TLS,
            Inst::VaAccess(_) => VARARGS,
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
                let variadic =
                    functions.clone().any(|f| f.variadic) || declares.clone().any(|d| d.variadic);
                let marks = functions
                    .flat_map(|f| &f.param_marks)
                    .chain(declares.flat_map(|d| &d.param_marks))
                    .chain(arg_marks);
                return self.call(
                    block,
                    index,
                    (variadic, marks),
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
                let (variadic, marks) = match &callee.ty {
                    EvoIRType::FnPtr {
                        variadic, marks, ..
                    } => (*variadic, marks.as_slice()),
                    _ => (false, &[][..]),
                };
                let marks = marks.iter().chain(arg_marks);
                return self.call(
                    block,
                    index,
                    (variadic, marks),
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
        (variadic, mut marks): (bool, impl Iterator<Item = &'m ParamMark>),
        subject: String,
        results: &[Value],
    ) {
        if variadic {
            self.refuse(E4009, block, index, VARARGS);
        }
        if marks.any(floating_record) {
            self.refuse(E4009, block, index, FLOATING_RECORDS);
        }
        let types: Vec<EvoIRType> = results.iter().map(|value| value.ty.clone()).collect();
        self.results(block, index, subject, &types);
    }
}

/// Whether a record mark names a record that LP64D may pass in a floating
/// register or that is a vector aggregate. The marks carry no field list, so
/// the front end refuses a record with a floating member that is not an HFA
/// (E3049); the shapes below are the ones it labels.
fn floating_record(mark: &ParamMark) -> bool {
    mark.shape()
        .is_some_and(|shape| shape.floating.is_some() || shape.vector.is_some())
}
