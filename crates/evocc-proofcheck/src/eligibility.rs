//! Independent P0 eligibility, witness and seed derivation.
//!
//! This deliberately does not depend on `evocc-eqopt`. A common producer and
//! checker defect here would fail dangerous by admitting the same bad region.

use std::collections::{HashMap, HashSet};

use evocc_evoir::{inst_results, BlockId, CmpOp, EvoIRType, Function, Inst, Module, Value};
use evocc_proof::{EvpRegionId, EvpSeed, EvpSeedOrigin};

/// A region that a certificate may claim: the identity, witnesses and seeds that Section 8.7 derives.
pub(crate) use evocc_replay::Manifest as EligibleRegion;

#[derive(Clone, Copy)]
struct Definition {
    block_index: usize,
    instruction_index: usize,
}

#[cfg(test)]
pub(crate) fn derive_eligible_regions(module: &Module) -> Vec<EligibleRegion> {
    let mut regions = Vec::new();
    for function in &module.functions {
        derive_function(function, &mut regions, false, None);
    }
    regions
}

/// Omitted regions make no claim. Recompute only the named roots, but keep
/// module order and independently derive every witness, seed and exclusion.
/// Filtering cannot make an unknown root eligible or reorder two claims.
pub(crate) fn derive_requested_regions(
    module: &Module,
    requested: &HashSet<EvpRegionId>,
    guards: bool,
) -> Vec<EligibleRegion> {
    let mut regions = Vec::new();
    for function in &module.functions {
        if requested.iter().any(|id| id.function == function.name) {
            derive_function(function, &mut regions, guards, Some(requested));
        }
    }
    regions
}

fn guard_root(inst: &Inst) -> bool {
    let Some(result) = inst_results(inst).first().copied() else {
        return false;
    };
    if result.ty != EvoIRType::Bits(1) {
        return false;
    }
    let same = |a: &Value, b: &Value| eligible_bits(&a.ty) && a.ty == b.ty;
    match inst {
        Inst::DivisorNonZero(_, a) => eligible_bits(&a.ty),
        Inst::SignedDivRemNoOverflow(_, a, b)
        | Inst::SignedAddDefined(_, a, b)
        | Inst::SignedSubDefined(_, a, b)
        | Inst::SignedMulDefined(_, a, b) => same(a, b),
        Inst::ShiftCountDefined {
            shifted, amount, ..
        } => eligible_bits(&shifted.ty) && eligible_bits(&amount.ty),
        _ => false,
    }
}

fn derive_function(
    function: &Function,
    regions: &mut Vec<EligibleRegion>,
    guards: bool,
    requested: Option<&HashSet<EvpRegionId>>,
) {
    let definitions = definitions(function);
    let block_arguments = function
        .blocks
        .iter()
        .flat_map(|block| block.args.iter().map(|argument| argument.value.id))
        .collect::<HashSet<_>>();
    let tainted = tainted_values(function);
    let excluded = excluded_values(function);

    for (block_index, block) in function.blocks.iter().enumerate() {
        for (instruction_index, instruction) in block.insts.iter().enumerate() {
            if requested.is_some_and(|ids| {
                !ids.contains(&region_id(function, block_index, instruction_index))
            }) {
                continue;
            }
            if !(if guards {
                guard_root(instruction)
            } else {
                allowlisted(instruction)
            }) {
                continue;
            }
            let mut closure = HashSet::new();
            collect_witness_closure(
                function,
                &definitions,
                block_index,
                instruction_index,
                &mut closure,
            );
            join_structural_duplicates(
                function,
                &definitions,
                block_index,
                instruction_index,
                &mut closure,
            );
            let witnesses = (0..block.insts.len())
                .filter(|index| closure.contains(index))
                .collect::<Vec<_>>();
            let mut seed_ids = Vec::new();
            let mut seen_seeds = HashSet::new();
            for witness in &witnesses {
                for operand in inst_operands(&block.insts[*witness]) {
                    let defined_in_closure =
                        definitions.get(&operand.id).is_some_and(|definition| {
                            definition.block_index == block_index
                                && closure.contains(&definition.instruction_index)
                        });
                    if !defined_in_closure && seen_seeds.insert(operand.id) {
                        seed_ids.push(operand.clone());
                    }
                }
            }
            let witness_values = witnesses.iter().flat_map(|index| {
                inst_results(&block.insts[*index])
                    .into_iter()
                    .map(|value| value.id)
            });
            let root_id = inst_results(instruction)[0].id;
            if witness_values
                .chain(seed_ids.iter().map(|value| value.id))
                .any(|value| {
                    tainted.contains(&value)
                        || (excluded.contains(&value) && !(guards && value == root_id))
                })
            {
                continue;
            }
            let Some(root) = inst_results(instruction).first().copied() else {
                continue;
            };
            regions.push(EligibleRegion {
                id: region_id(function, block_index, instruction_index),
                root_value: root.id,
                witnesses: witnesses
                    .into_iter()
                    .map(|index| region_id(function, block_index, index))
                    .collect(),
                seeds: seed_ids
                    .into_iter()
                    .enumerate()
                    .map(|(index, value)| EvpSeed {
                        value: value.id,
                        sort: packed_type(&value.ty),
                        origin: if block_arguments.contains(&value.id) {
                            EvpSeedOrigin::Input
                        } else {
                            EvpSeedOrigin::Definition
                        },
                        class: u32::try_from(index).expect("validated module seed count fits u32"),
                    })
                    .collect(),
            });
        }
    }
}

fn definitions(function: &Function) -> HashMap<u32, Definition> {
    function
        .blocks
        .iter()
        .enumerate()
        .flat_map(|(block_index, block)| {
            block
                .insts
                .iter()
                .enumerate()
                .flat_map(move |(instruction_index, instruction)| {
                    inst_results(instruction).into_iter().map(move |value| {
                        (
                            value.id,
                            Definition {
                                block_index,
                                instruction_index,
                            },
                        )
                    })
                })
        })
        .collect()
}

fn collect_witness_closure(
    function: &Function,
    definitions: &HashMap<u32, Definition>,
    root_block: usize,
    instruction_index: usize,
    closure: &mut HashSet<usize>,
) {
    // Depth is controlled by the input program, not the process stack.
    let mut pending = vec![instruction_index];
    while let Some(index) = pending.pop() {
        if !closure.insert(index) {
            continue;
        }
        for operand in inst_operands(&function.blocks[root_block].insts[index]) {
            let Some(definition) = definitions.get(&operand.id) else {
                continue;
            };
            if definition.block_index == root_block
                && definition.instruction_index < index
                && allowlisted(&function.blocks[root_block].insts[definition.instruction_index])
            {
                pending.push(definition.instruction_index);
            }
        }
    }
}

/// Section 8.5 as revised at 1.9.44: every allowlisted instruction of the
/// block, earlier than the root, that is a structural duplicate of one already
/// in the closure joins it, each with its own operand cone, to a fixed point.
fn join_structural_duplicates(
    function: &Function,
    definitions: &HashMap<u32, Definition>,
    root_block: usize,
    root: usize,
    closure: &mut HashSet<usize>,
) {
    let instructions = &function.blocks[root_block].insts;
    loop {
        let shapes = closure
            .iter()
            .filter_map(|index| structural_shape(&instructions[*index]))
            .collect::<Vec<_>>();
        let joining = (0..root)
            .filter(|index| !closure.contains(index))
            .filter(|index| {
                structural_shape(&instructions[*index]).is_some_and(|shape| shapes.contains(&shape))
            })
            .collect::<Vec<_>>();
        if joining.is_empty() {
            return;
        }
        for index in joining {
            collect_witness_closure(function, definitions, root_block, index, closure);
        }
    }
}

/// What makes two instructions the same node: the operation, the sort it
/// produces, the attributes, and the operand values in order.
fn structural_shape(instruction: &Inst) -> Option<(&'static str, EvoIRType, u64, Vec<u32>)> {
    if !allowlisted(instruction) {
        return None;
    }
    let (name, payload) = match instruction {
        Inst::Const(_, raw) => ("const", *raw),
        Inst::Add(..) => ("add", 0),
        Inst::Sub(..) => ("sub", 0),
        Inst::Mul(..) => ("mul", 0),
        Inst::And(..) => ("and", 0),
        Inst::Or(..) => ("or", 0),
        Inst::Xor(..) => ("xor", 0),
        Inst::ICmp(_, CmpOp::Eq, ..) => ("icmp.eq", 0),
        Inst::ICmp(_, CmpOp::Ne, ..) => ("icmp.ne", 0),
        Inst::ICmp(_, CmpOp::SLt, ..) => ("icmp.slt", 0),
        Inst::ICmp(_, CmpOp::SLe, ..) => ("icmp.sle", 0),
        Inst::ICmp(_, CmpOp::ULt, ..) => ("icmp.ult", 0),
        Inst::ICmp(_, CmpOp::ULe, ..) => ("icmp.ule", 0),
        Inst::Shl(..) => ("shl", 0),
        Inst::LShr(..) => ("lshr", 0),
        Inst::AShr(..) => ("ashr", 0),
        Inst::ZExt(..) => ("zext", 0),
        Inst::SExt(..) => ("sext", 0),
        Inst::Trunc(..) => ("trunc", 0),
        _ => return None,
    };
    let result = inst_results(instruction).first().copied()?;
    Some((
        name,
        result.ty.clone(),
        payload,
        inst_operands(instruction)
            .into_iter()
            .map(|operand| operand.id)
            .collect(),
    ))
}

/// The values Section 8.5 lets a region name: neither tainted nor excluded.
///
/// Section 8.10 sends every other value to top, so the seed fixed point asks
/// this the same question region formation does, from the same two fixed
/// points.
pub(crate) fn admitted_values(function: &Function) -> HashSet<u32> {
    let tainted = tainted_values(function);
    let excluded = excluded_values(function);
    let mut admitted = HashSet::new();
    for block in &function.blocks {
        for value in block
            .args
            .iter()
            .map(|argument| &argument.value)
            .chain(block.insts.iter().flat_map(|i| inst_results(i)))
        {
            if !tainted.contains(&value.id) && !excluded.contains(&value.id) {
                admitted.insert(value.id);
            }
        }
    }
    admitted
}

fn tainted_values(function: &Function) -> HashSet<u32> {
    fixed_point(function, |instruction| {
        matches!(instruction, Inst::Uninitialized(_))
    })
}

fn excluded_values(function: &Function) -> HashSet<u32> {
    let mut excluded = function
        .blocks
        .iter()
        .flat_map(|block| &block.args)
        .filter(|argument| !eligible_bits(&argument.value.ty))
        .map(|argument| argument.value.id)
        .collect::<HashSet<_>>();
    for block in &function.blocks {
        for instruction in block.insts.iter().chain([&block.terminator]) {
            if !allowlisted(instruction) {
                excluded.extend(inst_results(instruction).into_iter().map(|value| value.id));
            }
        }
    }
    propagate(function, &mut excluded);
    excluded
}

fn fixed_point(function: &Function, initial: impl Fn(&Inst) -> bool) -> HashSet<u32> {
    let mut values = HashSet::new();
    for block in &function.blocks {
        for instruction in block.insts.iter().chain([&block.terminator]) {
            if initial(instruction) {
                values.extend(inst_results(instruction).into_iter().map(|value| value.id));
            }
        }
    }
    propagate(function, &mut values);
    values
}

fn propagate(function: &Function, values: &mut HashSet<u32>) {
    loop {
        let before = values.len();
        for block in &function.blocks {
            for instruction in block.insts.iter().chain([&block.terminator]) {
                if inst_operands(instruction)
                    .iter()
                    .any(|operand| values.contains(&operand.id))
                {
                    values.extend(inst_results(instruction).into_iter().map(|value| value.id));
                }
            }
            propagate_edges(function, &block.terminator, values);
        }
        if values.len() == before {
            break;
        }
    }
}

fn propagate_edges(function: &Function, terminator: &Inst, values: &mut HashSet<u32>) {
    match terminator {
        Inst::IndirectBr { edges, .. } => {
            for edge in edges {
                propagate_edge(function, edge.target, &edge.arguments, values);
            }
        }
        Inst::AsmGoto {
            labels,
            fallthrough,
            ..
        } => {
            for edge in labels.iter().map(|label| &label.edge).chain([fallthrough]) {
                propagate_edge(function, edge.target, &edge.arguments, values);
            }
        }
        Inst::Br(target, arguments) => propagate_edge(function, *target, arguments, values),
        Inst::CondBr(_, true_target, true_arguments, false_target, false_arguments) => {
            propagate_edge(function, *true_target, true_arguments, values);
            propagate_edge(function, *false_target, false_arguments, values);
        }
        _ => {}
    }
}

fn propagate_edge(
    function: &Function,
    target: BlockId,
    arguments: &[Value],
    values: &mut HashSet<u32>,
) {
    let block = function
        .blocks
        .iter()
        .find(|block| block.id == target)
        .expect("validated branch target exists");
    for (argument, parameter) in arguments.iter().zip(&block.args) {
        if values.contains(&argument.id) {
            values.insert(parameter.value.id);
        }
    }
}

fn region_id(function: &Function, block_index: usize, instruction: usize) -> EvpRegionId {
    EvpRegionId {
        function: function.name.clone(),
        block: if block_index == 0 {
            "entry".to_owned()
        } else {
            format!("b{}", function.blocks[block_index].id)
        },
        instruction: u64::try_from(instruction).expect("instruction index fits u64"),
    }
}

fn width_of(ty: &EvoIRType) -> u16 {
    match ty {
        EvoIRType::Bits(width) => *width,
        _ => 0,
    }
}

pub(crate) fn allowlisted(instruction: &Inst) -> bool {
    let shape_ok = match instruction {
        Inst::Const(result, _) => eligible_bits(&result.ty),
        Inst::Add(result, left, right)
        | Inst::Sub(result, left, right)
        | Inst::Mul(result, left, right)
        | Inst::And(result, left, right)
        | Inst::Or(result, left, right)
        | Inst::Xor(result, left, right) => {
            eligible_bits(&result.ty) && left.ty == result.ty && right.ty == result.ty
        }
        Inst::ICmp(result, _, left, right) => {
            result.ty == EvoIRType::Bits(1) && eligible_bits(&left.ty) && right.ty == left.ty
        }
        // Admitted at revision 1.9.44. A shift consumes its amount in any
        // `bits<M>`; a width change consumes one sort and produces another,
        // both within the bound. None may trap, and the shift's definedness
        // guard is a separate predicate that stays off this list.
        Inst::Shl(result, shifted, amount)
        | Inst::LShr(result, shifted, amount)
        | Inst::AShr(result, shifted, amount) => {
            eligible_bits(&result.ty) && shifted.ty == result.ty && eligible_bits(&amount.ty)
        }
        Inst::ZExt(result, source, ty) | Inst::SExt(result, source, ty) => {
            eligible_bits(&result.ty)
                && result.ty == *ty
                && eligible_bits(&source.ty)
                && width_of(&source.ty) <= width_of(&result.ty)
        }
        Inst::Trunc(result, source, ty) => {
            eligible_bits(&result.ty)
                && result.ty == *ty
                && eligible_bits(&source.ty)
                && width_of(&result.ty) <= width_of(&source.ty)
        }
        _ => false,
    };
    shape_ok && inst_results(instruction).len() == 1
}

fn eligible_bits(ty: &EvoIRType) -> bool {
    matches!(ty, EvoIRType::Bits(1..=64))
}

fn packed_type(ty: &EvoIRType) -> String {
    match ty {
        EvoIRType::Bits(width) => format!("bits<{width}>"),
        _ => unreachable!("eligible seed has an integer bit-vector type"),
    }
}

#[allow(clippy::too_many_lines)]
fn inst_operands(instruction: &Inst) -> Vec<&Value> {
    match instruction {
        Inst::Vector(operation) => operation.arguments.iter().collect(),
        Inst::Floating(operation) => operation.arguments.iter().collect(),
        Inst::StrictFloating(operation) => operation.operands(),
        Inst::VaAccess(access) => vec![&access.list, &access.mem_in, &access.world_in],
        Inst::Atomic(access) => access.operands(),
        Inst::TlsAddr(access) => access.operands(),
        Inst::IndirectBr { target, edges } => std::iter::once(target)
            .chain(edges.iter().flat_map(|edge| &edge.arguments))
            .collect(),
        Inst::PointerCast { operand, .. } => vec![operand],
        Inst::BitOperation { operand, .. } => vec![operand],
        Inst::Asm(assembly) | Inst::AsmGoto { assembly, .. } => assembly.operands(),
        Inst::Const(..)
        | Inst::Uninitialized(..)
        | Inst::Trap(..)
        | Inst::PtrNull(..)
        | Inst::GlobalAddr { .. }
        | Inst::FuncAddr { .. }
        | Inst::BlockAddr { .. }
        | Inst::ReturnAddress { .. }
        | Inst::FrameAddress { .. } => Vec::new(),
        Inst::Add(_, left, right)
        | Inst::Sub(_, left, right)
        | Inst::Mul(_, left, right)
        | Inst::SRem(_, left, right)
        | Inst::URem(_, left, right)
        | Inst::Shl(_, left, right)
        | Inst::AShr(_, left, right)
        | Inst::LShr(_, left, right)
        | Inst::And(_, left, right)
        | Inst::Or(_, left, right)
        | Inst::Xor(_, left, right)
        | Inst::SignedAddDefined(_, left, right)
        | Inst::SignedSubDefined(_, left, right)
        | Inst::SignedMulDefined(_, left, right)
        | Inst::SignedDivRemNoOverflow(_, left, right)
        | Inst::SDiv(_, left, right)
        | Inst::UDiv(_, left, right)
        | Inst::ICmp(_, _, left, right) => vec![left, right],
        Inst::DivisorNonZero(_, divisor) | Inst::UbAssume(divisor, _) => vec![divisor],
        Inst::ShiftCountDefined {
            shifted, amount, ..
        }
        | Inst::SignedShlDefined {
            shifted, amount, ..
        } => vec![shifted, amount],
        Inst::SExt(_, source, _) | Inst::ZExt(_, source, _) | Inst::Trunc(_, source, _) => {
            vec![source]
        }
        Inst::Br(_, arguments) | Inst::Ret(arguments) => arguments.iter().collect(),
        Inst::CondBr(condition, _, true_arguments, _, false_arguments) => {
            let mut values = vec![condition];
            values.extend(true_arguments);
            values.extend(false_arguments);
            values
        }
        Inst::PtrOffset { base, index, .. } => vec![base, index],
        Inst::Alloca {
            mem_in, world_in, ..
        } => vec![mem_in, world_in],
        Inst::DynamicAlloca {
            mem_in,
            world_in,
            size,
            ..
        } => vec![mem_in, world_in, size],
        Inst::LifetimeEnd {
            mem_in,
            world_in,
            pointer,
            ..
        } => vec![mem_in, world_in, pointer],
        Inst::PointerValid {
            mem_in, pointer, ..
        }
        | Inst::AccessInBounds {
            mem_in, pointer, ..
        } => vec![mem_in, pointer],
        Inst::Load {
            address,
            mem_in,
            world_in,
            ..
        } => vec![address, mem_in, world_in],
        Inst::Store {
            address,
            value,
            mem_in,
            world_in,
            ..
        } => vec![address, value, mem_in, world_in],
        Inst::Copy {
            destination,
            source,
            mem_in,
            world_in,
            ..
        } => vec![destination, source, mem_in, world_in],
        Inst::Call {
            args,
            mem_in,
            world_in,
            ..
        } => {
            let mut values = args.iter().collect::<Vec<_>>();
            values.push(mem_in);
            values.push(world_in);
            values
        }
        Inst::IndirectCall {
            callee,
            args,
            mem_in,
            world_in,
            ..
        } => {
            let mut values = vec![callee];
            values.extend(args);
            values.push(mem_in);
            values.push(world_in);
            values
        }
    }
}

#[cfg(test)]
mod tests {
    use evocc_evoir::{Block, BlockArg, FunctionParam};

    use super::*;

    fn bits(id: u32) -> Value {
        Value {
            id,
            ty: EvoIRType::Bits(32),
        }
    }

    fn function(blocks: Vec<Block>) -> Function {
        Function {
            section: None,
            patchable_entry: None,
            stack_protect: false,
            alignment: 4,
            linkage: evocc_evoir::Linkage::Strong,
            visibility: evocc_evoir::GlobalVisibility::External,
            variadic: false,
            name: "f".to_owned(),
            params: vec![FunctionParam {
                name: "x".to_owned(),
                ty: EvoIRType::Bits(32),
            }],
            ret_tys: vec![EvoIRType::Bits(32)],
            effects: Default::default(),
            blocks,
            param_marks: Vec::new(),
        }
    }

    #[test]
    fn derives_witness_and_seed_order_without_producer_help() {
        let module = Module {
            reserved_registers: Vec::new(),
            tls: Vec::new(),
            lifecycle: Vec::new(),
            aliases: Vec::new(),
            assembly: Vec::new(),
            extern_objects: Vec::new(),
            declares: Vec::new(),
            globals: Vec::new(),
            functions: vec![function(vec![Block {
                id: 0,
                args: vec![BlockArg {
                    name: "x".to_owned(),
                    value: bits(7),
                }],
                insts: vec![
                    Inst::Const(bits(8), 0),
                    Inst::Add(bits(9), bits(7), bits(8)),
                ],
                terminator: Inst::Ret(vec![bits(9)]),
            }])],
        };
        let regions = derive_eligible_regions(&module);
        let root = regions
            .iter()
            .find(|region| region.root_value == 9)
            .expect("add region");
        assert_eq!(root.witnesses.len(), 2);
        assert_eq!(root.witnesses[0].instruction, 0);
        assert_eq!(root.witnesses[1].instruction, 1);
        assert_eq!(root.seeds.len(), 1);
        assert_eq!(root.seeds[0].value, 7);
        assert_eq!(root.seeds[0].origin, EvpSeedOrigin::Input);
        // Selected derivation has exactly the full derivation's contents and
        // order. An unrecognized root must not enter the checker manifest.
        let mut requested = HashSet::from([root.id.clone()]);
        assert_eq!(
            derive_requested_regions(&module, &requested, false),
            vec![root.clone()]
        );
        requested.insert(EvpRegionId {
            instruction: u64::MAX,
            ..root.id.clone()
        });
        assert_eq!(
            derive_requested_regions(&module, &requested, false),
            vec![root.clone()]
        );
        requested.extend(regions.iter().rev().map(|region| region.id.clone()));
        assert_eq!(
            derive_requested_regions(&module, &requested, false),
            regions
        );
    }

    #[test]
    fn every_branch_edge_keeps_poison_out_of_eligible_roots() {
        // Test both outgoing edges, including asm.goto's distinct fallthrough.
        // The clean control must still expose both add roots. Validation comes
        // first: an invalid CFG is not evidence about checker eligibility.
        for branch in ["conditional", "indirect", "assembly"] {
            for poison_edge in [None, Some(0), Some(1)] {
                let first = if poison_edge == Some(0) { "%v3" } else { "%v4" };
                let second = if poison_edge == Some(1) { "%v3" } else { "%v4" };
                let terminator = match branch {
                    "conditional" => format!("cond_br %v0, ^b1({first}, %v1, %v2), ^b2({second}, %v1, %v2)"),
                    "indirect" => format!("br.indirect %v5 [^b1({first}, %v1, %v2), ^b2({second}, %v1, %v2)]"),
                    _ => format!("(%v7, %v8) = asm.goto \"\" %v1, %v2 outputs [] inputs [] clobbers [] labels [(\"taken\", ^b1({first}, %v7, %v8))] fallthrough ^b2({second}, %v7, %v8)"),
                };
                let effects = if branch == "assembly" {
                    "reads={all}, writes={all}, volatile=true, atomic=false, io=true, fenv=true, may_trap=true, may_unwind=false"
                } else if branch == "indirect" {
                    "reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=true, may_unwind=false"
                } else {
                    "reads={}, writes={}, volatile=false, atomic=false, io=false, fenv=false, may_trap=false, may_unwind=false"
                };
                let text = format!(
                    r#"func @f(%arg0: bits<1>, %arg1: mem<all>, %arg2: world) -> (bits<32>, mem<all>, world) cc = target_default
    effects {{ {effects} }}
{{
^entry(%v0: bits<1>, %v1: mem<all>, %v2: world):
    %v3 = uninitialized.bits<32>
    %v4 = const.bits<32> 7
    %v5 = block_addr ^b1 : ptr<generic>
    %v6 = block_addr ^b2 : ptr<generic>
    {terminator}

^b1(%v20: bits<32>, %v21: mem<all>, %v22: world):
    %v23 = const.bits<32> 0
    %v24 = add.bits<32> %v20, %v23
    ret %v24, %v21, %v22

^b2(%v30: bits<32>, %v31: mem<all>, %v32: world):
    %v33 = const.bits<32> 0
    %v34 = add.bits<32> %v30, %v33
    ret %v34, %v31, %v32
}}
"#
                );
                let module = evocc_evoir::parse_section9_module(text.as_bytes()).unwrap();
                evocc_evoir::validate_module(&module).unwrap();
                let roots: HashSet<_> = derive_eligible_regions(&module)
                    .iter()
                    .map(|region| region.root_value)
                    .collect();
                for (edge, root) in [(0, 24), (1, 34)] {
                    assert_eq!(
                        roots.contains(&root),
                        poison_edge != Some(edge),
                        "{branch} poison={poison_edge:?} root={root}"
                    );
                }
            }
        }
    }

    #[test]
    fn poison_is_not_laundered_through_a_block_argument() {
        let module = Module {
            reserved_registers: Vec::new(),
            tls: Vec::new(),
            lifecycle: Vec::new(),
            aliases: Vec::new(),
            assembly: Vec::new(),
            extern_objects: Vec::new(),
            declares: Vec::new(),
            globals: Vec::new(),
            functions: vec![function(vec![
                Block {
                    id: 0,
                    args: vec![BlockArg {
                        name: "x".to_owned(),
                        value: bits(0),
                    }],
                    insts: vec![Inst::Uninitialized(bits(1))],
                    terminator: Inst::Br(1, vec![bits(1)]),
                },
                Block {
                    id: 1,
                    args: vec![BlockArg {
                        name: "p".to_owned(),
                        value: bits(2),
                    }],
                    insts: vec![
                        Inst::Const(bits(3), 0),
                        Inst::Add(bits(4), bits(2), bits(3)),
                    ],
                    terminator: Inst::Ret(vec![bits(4)]),
                },
            ])],
        };
        assert!(
            derive_eligible_regions(&module)
                .iter()
                .all(|region| region.root_value != 4),
            "tainted edge argument must make the downstream add ineligible"
        );
    }

    #[test]
    fn a_non_allowlisted_scalar_result_remains_excluded_from_total_arithmetic() {
        // Division is what the allowlist still leaves out; revision 1.9.44
        // admitted the width changes this case used to be written with.
        let divisor = Value {
            id: 1,
            ty: EvoIRType::Bits(32),
        };
        let quotient = bits(2);
        let module = Module {
            reserved_registers: Vec::new(),
            tls: Vec::new(),
            lifecycle: Vec::new(),
            aliases: Vec::new(),
            assembly: Vec::new(),
            extern_objects: Vec::new(),
            declares: Vec::new(),
            globals: Vec::new(),
            functions: vec![function(vec![Block {
                id: 0,
                args: vec![BlockArg {
                    name: "n".to_owned(),
                    value: divisor.clone(),
                }],
                insts: vec![
                    Inst::SDiv(quotient.clone(), divisor.clone(), divisor),
                    Inst::Const(bits(3), 0),
                    Inst::Add(bits(4), quotient, bits(3)),
                ],
                terminator: Inst::Ret(vec![bits(4)]),
            }])],
        };
        assert!(derive_eligible_regions(&module)
            .iter()
            .all(|region| region.root_value != 4));
    }
}
