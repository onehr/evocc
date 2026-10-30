//! The LP64D boundary and the M1 scope of RISC-V64 lowering
//! (`docs/design/riscv64-linux.md`, Sections 3.3 and 6).
//!
//! Integer pieces take `a0` to `a7` in order and then 8-byte stack slots. A
//! `bits<128>` takes the next two positions with no even-register rounding, so
//! it can split across `a7` and the first slot; once `a0` to `a7` are used, it
//! starts at a 16-byte-aligned slot. Inside a function a 32-bit value keeps
//! zero upper bits, as the shared EvoMIR does. LP64D "first widens a narrow
//! integer according to its type to 32 bits, then sign-extends to XLEN", and a
//! result obeys the same rule. Every entry argument, call argument, call result
//! and returned value is therefore a `gpr64` register.

use crate::isa::riscv64::abi::LINUX;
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
    /// A `bits<128>` wholly on the stack starts at an even word.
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
    let mut args = Vec::new();
    let mut prologue = Vec::new();
    let mut positions = Positions::default();
    for arg in block
        .args
        .iter()
        .filter(|arg| is_register_type(&arg.value.ty))
    {
        if is_pair(&arg.value.ty) {
            // The filler is a real position that nothing reads, so that the
            // positional pinning of allocation gives the halves their slots.
            if entry && positions.pair_filler() {
                args.push(lowerer.fresh(RegClass::Gpr64));
                positions.take(1);
            }
            let (low, high) = lowerer.fresh_pair();
            lowerer.bind_pair(&arg.value, low, high);
            args.extend([low, high]);
            positions.take(2);
            continue;
        }
        let class = class_of(&arg.value.ty).map_err(|(code, _)| code.to_owned())?;
        let reg = if entry && class == RegClass::Gpr32 {
            // The caller sign-extended the word; inside, its upper half is zero.
            let wide = lowerer.fresh(RegClass::Gpr64);
            let word = lowerer.fresh(RegClass::Gpr32);
            prologue.push(MInst::Mov {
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
        args.push(reg);
        positions.take(1);
    }
    Ok((args, prologue, false))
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
            let args = pass_arguments(lowerer, insts, args, &marks)?;
            let (results, after) = receive_results(lowerer, results)?;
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
            let args = pass_arguments(lowerer, insts, args, &marks)?;
            let (results, after) = receive_results(lowerer, results)?;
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

/// The registers a call passes. A narrow integer is extended by its mark, a
/// word by its sign, and a filler of zero precedes a pair that would start at
/// an odd stack word. Every callee is treated as one another compiler built.
fn pass_arguments(
    lowerer: &mut Lowerer,
    insts: &mut Vec<MInst>,
    args: &[Value],
    marks: &[ParamMark],
) -> Result<Vec<VReg>, String> {
    let marked = marked_types(&arg_types(args), marks);
    let ordinary = args.iter().filter(|value| is_register_type(&value.ty));
    let mut registers = Vec::new();
    let mut positions = Positions::default();
    for (value, (_, mark)) in ordinary.zip(&marked) {
        if is_pair(&value.ty) {
            if positions.pair_filler() {
                // Zero rather than undefined, so that two lowerings of one
                // unit agree byte for byte.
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
            EvoIRType::Bits(bits) if bits <= 32 => lowerer.sign_extend(insts, reg, bits, Width::X),
            _ => reg,
        });
        positions.take(1);
    }
    Ok(registers)
}

/// The registers a call defines, and the moves that take each word from the
/// low half of its sign-extended result.
fn receive_results(
    lowerer: &mut Lowerer,
    results: &[Value],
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
    if outputs.len() > general_results() {
        return Err(format!(
            "a call with {} result registers; LP64D has a0 and a1",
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

/// A form outside M1 and where the design admits it.
#[derive(Clone, Copy)]
struct Form(&'static str, &'static str);

const FLOATING: Form = Form("floating point", "design milestone M3");
const VARARGS: Form = Form("varargs", "design milestone M3");
const RECORDS: Form = Form("records passed by value", "design milestone M2");
const GLOBALS: Form = Form("global data", "design milestone M2");
const FUNCTION_ADDRESSES: Form = Form("function addresses", "design milestone M2");
const BLOCK_ADDRESSES: Form = Form(
    "block addresses and computed branches",
    "design milestone M2",
);
const TLS: Form = Form("thread-local storage", "design milestone M2");
const ATOMICS: Form = Form("atomics", "design milestone M2");
const VOLATILE: Form = Form("volatile accesses", "design milestone M2");
const COPIES: Form = Form("memory copies", "design milestone M2");
const DYNAMIC: Form = Form("dynamic stack allocation", "design milestone M2");
const FRAME_ADDRESSES: Form = Form("frame and return addresses", "design milestone M2");
const PROTECTOR: Form = Form("the stack protector", "design milestone M2");
const ASSEMBLY: Form = Form("inline assembly", "design milestone M4");
const MODULE_ASSEMBLY: Form = Form("file-scope assembly", "design milestone M4");
const VECTORS: Form = Form("vectors", "outside R07");
const PATCHABLE: Form = Form("a patchable function entry", "");
const SECTIONS: Form = Form("an explicit section", "");
const ALIASES: Form = Form("symbol aliases", "");
const LIFECYCLE: Form = Form("constructors and destructors", "");

/// The refusal detail of a form outside M1.
pub(crate) fn outside(subject: &str, admitted: &str) -> String {
    if admitted.is_empty() {
        format!("outside RISC-V64 M1: {subject}")
    } else {
        format!("outside RISC-V64 M1: {subject} ({admitted})")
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

/// Refuse every form outside RISC-V64 M1 by name, before lowering. The shared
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
        (
            !module.globals.is_empty() || !module.extern_objects.is_empty(),
            GLOBALS,
        ),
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
                format!("{subject} {registers} result registers; LP64D has a0 and a1"),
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
                function
                    .param_marks
                    .iter()
                    .any(|mark| mark.shape().is_some()),
                RECORDS,
            ),
            (function.stack_protect, PROTECTOR),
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
            Inst::Atomic(_) => ATOMICS,
            Inst::TlsAddr(_) => TLS,
            Inst::VaAccess(_) => VARARGS,
            Inst::Asm(_) | Inst::AsmGoto { .. } => ASSEMBLY,
            Inst::GlobalAddr { .. } => GLOBALS,
            Inst::FuncAddr { .. } => FUNCTION_ADDRESSES,
            Inst::BlockAddr { .. } | Inst::IndirectBr { .. } => BLOCK_ADDRESSES,
            Inst::ReturnAddress { .. } | Inst::FrameAddress { .. } => FRAME_ADDRESSES,
            Inst::DynamicAlloca { .. } => DYNAMIC,
            Inst::Copy { .. } => COPIES,
            Inst::Load { volatile: true, .. } | Inst::Store { volatile: true, .. } => VOLATILE,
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
        if marks.any(|mark| mark.shape().is_some()) {
            self.refuse(E4009, block, index, RECORDS);
        }
        let types: Vec<EvoIRType> = results.iter().map(|value| value.ty.clone()).collect();
        self.results(block, index, subject, &types);
    }
}
