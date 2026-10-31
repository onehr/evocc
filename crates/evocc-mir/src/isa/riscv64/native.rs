//! The RISC-V64 native path (`docs/design/riscv64-linux.md`, Section 6):
//! named refusals of the options and machine forms outside the implemented
//! milestones, then the shared lowering, SSA destruction, allocation,
//! allocation verifier and RV64GC emission.

use evocc_evoir::{GlobalVisibility, Module};

use super::expansions::{inst_expansion, term_expansion, Admission, Exit, Expansion};
use super::lower::outside;
use super::memory::aligned;
use crate::emit::{CodegenOptions, FrameVariants, StackGuard};
use crate::generic::allocation::AllocationOptions;
use crate::lower::{Refusal, E4009};
use crate::{
    inst_defs, inst_uses, term_uses, FramePlace, LoadKind, MFunction, MInst, NativeStop, RegClass,
    RelocationModel, StoreKind, Target, VReg,
};

const TARGET: Target = Target::LinuxRiscv64;

/// Lower, admit, allocate, verify and emit every function `keep` names.
pub(crate) fn compile_module(
    module: &Module,
    keep: &dyn Fn(&str) -> bool,
    relocation: RelocationModel,
    options: &CodegenOptions,
    entries: &[&str],
) -> Result<String, NativeStop> {
    let refused = refused_options(options);
    if !refused.is_empty() {
        return Err(NativeStop::Lowering(refused));
    }
    // Section 8 drops an internal function that nothing references. Drop it
    // before lowering, so that an unused header helper outside the scope is not
    // refused.
    let emitted = crate::linkage::emitted_functions_with_entries(module, entries);
    let mut reachable = module.clone();
    reachable
        .functions
        .retain(|function| emitted.contains(&function.name));
    let keep = |name: &str| keep(name) && emitted.contains(name);
    // A record that moves through general registers is read and written in
    // pieces no wider than the alignment of their addresses, since an
    // unaligned access is not one instruction on RISC-V.
    let lowering = CodegenOptions {
        strict_alignment: true,
        ..options.clone()
    };
    let lowered =
        crate::lower::lower_module_for_options(TARGET, &reachable, &|name| !keep(name), &lowering)
            .map_err(NativeStop::Lowering)?;
    let refused: Vec<Refusal> = lowered.functions.iter().filter_map(admit).collect();
    if !refused.is_empty() {
        return Err(NativeStop::Lowering(refused));
    }
    crate::validate_module(&lowered)
        .map_err(|detail| NativeStop::Verification(format!("invalid lowered EvoMIR: {detail}")))?;
    let mut functions = Vec::new();
    for function in lowered
        .functions
        .iter()
        .filter(|function| keep(&function.name))
    {
        let name = &function.name;
        let destroyed =
            crate::regalloc::checked_out_of_ssa(function, !options.retain_dead_computations)
                .map_err(|detail| NativeStop::Verification(format!("@{name}: {detail}")))?;
        let mut allocated = crate::allocate_for(TARGET, &destroyed)
            .map_err(|detail| NativeStop::Allocation(format!("@{name}: {detail}")))?;
        allocated.internal = reachable
            .functions
            .iter()
            .any(|source| &source.name == name && source.visibility == GlobalVisibility::Internal);
        crate::verify_allocation_against(TARGET, &destroyed, &allocated).map_err(|refusal| {
            NativeStop::Verification(format!(
                "@{name}: {} {} in block {}: {}",
                refusal.code, refusal.name, refusal.block, refusal.detail
            ))
        })?;
        functions.push(allocated);
    }
    Ok(format!(
        "# evocc-native-ub-checks={}\n.option norvc\n{}.section .note.GNU-stack,\"\",@progbits\n",
        options.ub_checks.name(),
        crate::emit::emit_linked_module(TARGET, &functions, &reachable, relocation, options)
            .map_err(NativeStop::Assembly)?
    ))
}

fn refusal(function: String, block: u32, index: usize, detail: String) -> Refusal {
    Refusal {
        function,
        block,
        index,
        code: E4009.0,
        name: E4009.1,
        detail,
    }
}

fn aarch64(option: &str) -> String {
    format!("an AArch64 code-generation option (`{option}`)")
}

/// The options whose code M1 does not generate, by name.
fn refused_options(options: &CodegenOptions) -> Vec<Refusal> {
    let selection = options.compact_constants
        || options.local_selection
        || options.reuse_extensions
        || options.select_controls;
    let guard = matches!(options.stack_guard, StackGuard::SystemRegister { .. });
    [
        (options.function_sections, "function sections".to_owned()),
        (options.data_sections, "data sections".to_owned()),
        (options.unwind_tables, "unwind tables".to_owned()),
        (
            options.allocation != AllocationOptions::default(),
            "register allocation variants".to_owned(),
        ),
        (options.tiny_addresses, aarch64("-mcmodel=tiny")),
        (options.strict_alignment, aarch64("-mstrict-align")),
        (
            options.sign_returns || options.sign_leaf_returns,
            aarch64("-mbranch-protection"),
        ),
        (
            options.general_registers_only,
            aarch64("-mgeneral-regs-only"),
        ),
        (guard, aarch64("-mstack-protector-guard=sysreg")),
        (options.frame != FrameVariants::OFF, aarch64("--frame-opt")),
        (selection, aarch64("--isel")),
        (
            options.anonymous_on_stack,
            aarch64("the Apple variadic convention"),
        ),
    ]
    .into_iter()
    .filter(|(set, _)| *set)
    .map(|(_, subject)| refusal(String::new(), 0, 0, outside(&subject, "")))
    .collect()
}

/// The first machine form of `function` that the backend does not expand.
fn admit(function: &MFunction) -> Option<Refusal> {
    // A dynamic allocation moves `sp`, and an over-aligned frame needs `sp`
    // to find its objects, so one frame cannot have both.
    let over_aligned = function
        .blocks
        .iter()
        .flat_map(|block| &block.insts)
        .any(|inst| matches!(inst, MInst::FrameSlot { align, .. } if *align > 16));
    let dynamic = function
        .blocks
        .iter()
        .flat_map(|block| &block.insts)
        .any(|inst| matches!(inst, MInst::StackAlloc { .. }));
    if over_aligned && dynamic {
        let block = function.blocks.first().map_or(0, |block| block.id);
        return Some(refusal(
            function.name.clone(),
            block,
            0,
            outside(
                "dynamic stack allocation in a frame with an over-aligned object",
                "",
            ),
        ));
    }
    for block in &function.blocks {
        let at = |index, detail| Some(refusal(function.name.clone(), block.id, index, detail));
        if let Some(detail) = registers(block.args.iter().copied(), "a block argument", true) {
            return at(0, detail);
        }
        for (index, inst) in block.insts.iter().enumerate() {
            if let Some(detail) = inst_refusal(inst) {
                return at(index, detail);
            }
        }
        let expansion = term_expansion(&block.term);
        if let Some(detail) = form_refusal(expansion, term_uses(&block.term)) {
            return at(block.insts.len(), detail);
        }
    }
    None
}

fn milestone(exit: Exit) -> String {
    match exit {
        Exit::Outside => "outside R07".to_owned(),
        exit => format!("design milestone {exit:?}"),
    }
}

/// A register class that the form does not take. A general form takes
/// neither floating-point class, and a floating one takes `simd32` and
/// `simd64` and no 128-bit vector.
fn registers(mut regs: impl Iterator<Item = VReg>, place: &str, floating: bool) -> Option<String> {
    regs.any(|reg| {
        if floating {
            reg.class == RegClass::Simd128
        } else {
            reg.class.is_simd()
        }
    })
    .then(|| {
        outside(
            &format!("a floating-point or vector register in {place}"),
            "",
        )
    })
}

fn form_refusal(expansion: &Expansion, regs: impl IntoIterator<Item = VReg>) -> Option<String> {
    match expansion.admission {
        Admission::Refused => Some(outside(
            &format!("the EvoMIR form {}", expansion.family),
            &milestone(expansion.exits[0]),
        )),
        Admission::General => registers(regs.into_iter(), expansion.family, false),
        Admission::Floating => registers(regs.into_iter(), expansion.family, true),
    }
}

fn inst_refusal(inst: &MInst) -> Option<String> {
    let regs = inst_defs(inst).into_iter().chain(inst_uses(inst));
    if let Some(detail) = form_refusal(inst_expansion(inst), regs) {
        return Some(detail);
    }
    let (subject, admitted) = match inst {
        MInst::Load {
            kind,
            align,
            volatile,
            ..
        } => {
            let general = kind.is_integer()
                || matches!(kind, LoadKind::P | LoadKind::Pf | LoadKind::S | LoadKind::D);
            access(general, kind.size_bytes(), *align, *volatile)?
        }
        MInst::Store {
            kind,
            align,
            volatile,
            ..
        } => {
            let general = matches!(
                kind,
                StoreKind::B
                    | StoreKind::H
                    | StoreKind::W
                    | StoreKind::X
                    | StoreKind::P
                    | StoreKind::S
                    | StoreKind::D
            );
            access(general, kind.size_bytes(), *align, *volatile)?
        }
        MInst::MovImm { dst, imm } if dst.class.is_simd() && *imm != 0 => {
            ("a nonzero immediate in a floating-point register", "")
        }
        MInst::Ldp {
            writeback: true, ..
        }
        | MInst::Stp {
            writeback: true, ..
        } => ("a pair access with a base update", ""),
        MInst::Ldp { volatile: true, .. } | MInst::Stp { volatile: true, .. } => (
            "volatile pair accesses",
            "GCC 14 accesses the low half first and Clang 19 the high half",
        ),
        MInst::MemCopy {
            volatile,
            size,
            align,
            ..
        } if *volatile != evocc_memory::CopyVolatility::None
            && !(matches!(size, 1 | 2 | 4 | 8) && u64::from(*align) >= *size) =>
        {
            ("volatile memory copies of this shape", "")
        }
        MInst::StackAlloc { align, .. } if *align > 2048 => {
            ("a dynamic allocation aligned beyond 2048 bytes", "")
        }
        MInst::FrameAddress {
            place: FramePlace::RegisterSaveTop,
            ..
        } => ("the AArch64 variadic save area", ""),
        MInst::Atomic { kind, .. }
            if !kind.is_integer() && !matches!(kind, LoadKind::P | LoadKind::Pf) =>
        {
            ("a floating-point atomic access", "")
        }
        MInst::AtomicRmw { kind, .. } if !matches!(kind.size_bytes(), 4 | 8) => {
            ("atomic read-modify-write of fewer than four bytes", "")
        }
        MInst::AtomicRmw { kind, .. }
            if !kind.is_integer() && !matches!(kind, LoadKind::P | LoadKind::Pf) =>
        {
            ("a floating-point atomic access", "")
        }
        MInst::Asm(body) => (
            super::atomics::unsupported_assembly(body)?,
            "not implemented",
        ),
        _ => return None,
    };
    Some(outside(subject, admitted))
}

/// An integer or pointer access is admitted at any alignment. A volatile
/// access is one instruction, so an unaligned one is refused: splitting it
/// would change the observable accesses (design Section 4.8). An alignment of
/// zero is the natural one.
fn access(
    general: bool,
    size: u64,
    align: u32,
    volatile: bool,
) -> Option<(&'static str, &'static str)> {
    if !general {
        Some(("a half-precision or 128-bit vector access", ""))
    } else if volatile && !aligned(size, align) {
        Some(("unaligned volatile accesses", ""))
    } else {
        None
    }
}
