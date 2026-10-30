//! The RISC-V64 native path of M1 (`docs/design/riscv64-linux.md`, Section 6):
//! named refusals of the options and machine forms outside M1, then the
//! shared lowering, SSA destruction, allocation, allocation verifier and
//! RV64GC emission.

use evocc_evoir::{GlobalVisibility, Module};

use super::expansions::{inst_expansion, term_expansion, Admission, Exit, Expansion};
use super::lower::outside;
use crate::emit::{CodegenOptions, FrameVariants, StackGuard};
use crate::generic::allocation::AllocationOptions;
use crate::lower::{Refusal, E4009};
use crate::{
    inst_defs, inst_uses, term_uses, LoadKind, MFunction, MInst, NativeStop, RelocationModel,
    StoreKind, Target, VReg,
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
    // before lowering, so that an unused header helper outside M1 is not
    // refused.
    let emitted = crate::linkage::emitted_functions_with_entries(module, entries);
    let mut reachable = module.clone();
    reachable
        .functions
        .retain(|function| emitted.contains(&function.name));
    let keep = |name: &str| keep(name) && emitted.contains(name);
    let lowered =
        crate::lower::lower_module_for_options(TARGET, &reachable, &|name| !keep(name), options)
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
    // Every M1 form is position-independent: calls go through `call`, and no
    // address of a symbol is taken. Both models emit the same text.
    let _ = relocation;
    Ok(format!(
        "# evocc-native-ub-checks={}\n{}",
        options.ub_checks.name(),
        super::emit::emit_module(&functions, &reachable)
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

/// The first machine form of `function` that M1 does not expand.
fn admit(function: &MFunction) -> Option<Refusal> {
    for block in &function.blocks {
        let at = |index, detail| Some(refusal(function.name.clone(), block.id, index, detail));
        if let Some(detail) = registers(block.args.iter().copied(), "a block argument") {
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

/// A floating-point or vector register, which M1 never allocates.
fn registers(mut regs: impl Iterator<Item = VReg>, place: &str) -> Option<String> {
    regs.any(|reg| reg.class.is_simd()).then(|| {
        outside(
            &format!("a floating-point register in {place}"),
            "design milestone M3",
        )
    })
}

fn form_refusal(expansion: &Expansion, regs: impl IntoIterator<Item = VReg>) -> Option<String> {
    match expansion.admission {
        Admission::Refused => Some(outside(
            &format!("the EvoMIR form {}", expansion.family),
            &milestone(expansion.exits[0]),
        )),
        Admission::General => registers(regs.into_iter(), expansion.family),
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
            transport,
            ..
        } => {
            let general = kind.is_integer() || matches!(kind, LoadKind::P | LoadKind::Pf);
            access(general, kind.size_bytes(), *align, *volatile, *transport)?
        }
        MInst::Store {
            kind,
            align,
            volatile,
            transport,
            ..
        } => {
            let general = matches!(
                kind,
                StoreKind::B | StoreKind::H | StoreKind::W | StoreKind::X | StoreKind::P
            );
            access(general, kind.size_bytes(), *align, *volatile, *transport)?
        }
        MInst::Bl {
            fp_mode: Some(_), ..
        } => ("a numeric helper call", "design milestone M3"),
        MInst::FrameSlot { align, .. } if *align > 16 => {
            ("an over-aligned frame slot", "design milestone M2")
        }
        _ => return None,
    };
    Some(outside(subject, admitted))
}

/// M1 admits an aligned, non-volatile general-register access. A masked
/// access is the same machine access, since emission drops the mask. An
/// alignment of zero is the natural one (Appendix A).
fn access(
    general: bool,
    size: u64,
    align: u32,
    volatile: bool,
    transport: bool,
) -> Option<(&'static str, &'static str)> {
    if !general {
        Some(("a floating-point access", "design milestone M3"))
    } else if volatile {
        Some(("volatile accesses", "design milestone M2"))
    } else if align != 0 && u64::from(align) < size {
        Some(("unaligned accesses", "design milestone M2"))
    } else if transport {
        Some(("record transport accesses", "design milestone M2"))
    } else {
        None
    }
}
