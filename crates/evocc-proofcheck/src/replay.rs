//! The EvoIR language of the generic replay in `evocc-replay`.
//!
//! The replay engine rebuilds the partition from the recorded events, matches each rewrite
//! against a rule, and checks the extraction. This file supplies what only EvoIR knows: the nodes
//! that the witness instructions define, the operator table of Section 11.3, the reviewed
//! registry, and the conversion of a replacement back into values of the module.

use std::collections::HashMap;

use evocc_evoir::{inst_results, CmpOp, EvoIRType, Inst, Module, Value};
use evocc_proof::{EvpEffectClass, EvpNode, EvpNodeSource, EvpRegion};
use evocc_replay::{
    replay_regions, Before, Choice, Found, Language, Manifest, Reject, Replacement, Rule, State,
};

use crate::eligibility::EligibleRegion;
use crate::registry::Registry;
use crate::seed_facts::SeedFacts;

#[derive(Debug, Clone)]
pub(crate) struct RegionReplacement {
    pub(crate) function: String,
    pub(crate) block: String,
    pub(crate) instruction: usize,
    pub(crate) root_value: u32,
    pub(crate) selections: Vec<Selection>,
    pub(crate) root_class: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct Selection {
    pub(crate) class: u32,
    pub(crate) choice: Selected,
}

#[derive(Debug, Clone)]
pub(crate) enum Selected {
    Existing(Value),
    Node(EvpNode),
}

/// The module, the seed facts and the registry that one certificate is checked against.
pub(crate) struct EvoIr<'a> {
    pub(crate) module: &'a Module,
    pub(crate) seed_facts: &'a SeedFacts,
    pub(crate) registry: Registry,
}

impl Language for EvoIr<'_> {
    fn before(&self, manifest: &Manifest) -> Result<Before, Reject> {
        let mut classes = HashMap::new();
        for (index, seed) in manifest.seeds.iter().enumerate() {
            let value = find_value(self.module, &manifest.id.function, seed.value).ok_or(())?;
            if seed.class != u32::try_from(index).map_err(|_| ())?
                || bits_width(&seed.sort).is_none()
                || packed_type(&value.ty) != seed.sort
            {
                return Err(Reject("evoir: a seed does not match its value"));
            }
            classes.insert(seed.value, seed.class);
        }
        let mut nodes = Vec::new();
        let mut root = None;
        for (index, witness) in manifest.witnesses.iter().enumerate() {
            let instruction = find_instruction(self.module, witness).ok_or(())?;
            let result = inst_results(instruction).first().copied().ok_or(())?;
            let owner = u32::try_from(manifest.seeds.len() + index).map_err(|_| ())?;
            let node = u32::try_from(index).map_err(|_| ())?;
            nodes.push(expected_node(instruction, node, owner, &classes)?);
            classes.insert(result.id, owner);
            if result.id == manifest.root_value {
                root = Some(index);
            }
        }
        Ok(Before {
            nodes,
            root: root.ok_or(())?,
        })
    }

    fn node(&self, state: &State<'_>, node: &EvpNode) -> Result<(), Reject> {
        validate_node_shape(node, state)?;
        // A guard operator is the root of a g0 region and nothing else.
        if guard_operation(&node.operation)
            && (self.registry != Registry::Guards || node.source != EvpNodeSource::Before)
        {
            return Err(Reject("evoir: a guard operator outside a g0 witness"));
        }
        Ok(())
    }

    fn rule(&self, name: &str) -> Option<&Rule> {
        self.registry.rule(name)
    }

    fn semantic(&self, state: &State<'_>, found: &Found<'_>) -> Result<(), Reject> {
        Ok(self.check(state, found)?)
    }

    /// Section 8.10: two values that disagree on a bit both know cannot be equal, so the union is
    /// invalid. The check is performed here as well as by the producer, which is what makes it
    /// worth performing.
    fn merged(&self, state: &State<'_>) -> Result<(), Reject> {
        self.class_facts(state)?;
        Ok(())
    }
}

/// Replay every region of a certificate and convert the replacements for reassembly.
pub(crate) fn replay_all(
    module: &Module,
    regions: &[EvpRegion],
    eligible: &[EligibleRegion],
    seed_facts: &SeedFacts,
    registry: Registry,
) -> Result<Vec<RegionReplacement>, ()> {
    let language = EvoIr {
        module,
        seed_facts,
        registry,
    };
    let replacements = replay_regions(&language, eligible, regions).map_err(|_| ())?;
    regions
        .iter()
        .zip(replacements)
        .map(|(region, replacement)| plan(module, region, replacement, registry))
        .collect()
}

/// Resolve the seeds and the reused witnesses of a replacement to values of the module.
fn plan(
    module: &Module,
    region: &EvpRegion,
    replacement: Replacement,
    registry: Registry,
) -> Result<RegionReplacement, ()> {
    let mut selections = Vec::new();
    for selection in replacement.selections {
        let choice = match selection.choice {
            Choice::Seed(index) => {
                let seed = region.seeds.get(index as usize).ok_or(())?;
                Selected::Existing(
                    find_value(module, &region.id.function, seed.value)
                        .ok_or(())?
                        .clone(),
                )
            }
            Choice::Reuse(witness) => {
                let id = region.witnesses.get(witness as usize).ok_or(())?;
                let instruction = find_instruction(module, id).ok_or(())?;
                Selected::Existing((*inst_results(instruction).first().ok_or(())?).clone())
            }
            Choice::Fresh(node) => Selected::Node(node),
        };
        selections.push(Selection {
            class: selection.class,
            choice,
        });
    }
    if registry == Registry::Guards {
        // g0 permits exactly a direct, canonical true constant. In particular, reusing a seed is
        // not the approved root splice.
        let [Selection {
            choice: Selected::Node(node),
            ..
        }] = selections.as_slice()
        else {
            return Err(());
        };
        if node.operation != "const"
            || node.sort != "bits<1>"
            || node.attributes.as_slice() != [("value".to_owned(), 1)]
            || !node.children.is_empty()
        {
            return Err(());
        }
    }
    Ok(RegionReplacement {
        function: region.id.function.clone(),
        block: region.id.block.clone(),
        instruction: usize::try_from(region.id.instruction).map_err(|_| ())?,
        root_value: region.root_value,
        selections,
        root_class: replacement.root_class,
    })
}

pub(crate) fn guard_operation(op: &str) -> bool {
    matches!(
        op,
        "divisor_nonzero"
            | "signed_div_rem_no_overflow"
            | "signed_add_defined"
            | "signed_sub_defined"
            | "signed_mul_defined"
            | "shift_count_defined.unsigned"
            | "shift_count_defined.signed"
    )
}

pub(crate) fn attribute_value(node: &EvpNode) -> Result<u64, ()> {
    match node.attributes.as_slice() {
        [(name, value)] if name == "value" => Ok(*value),
        _ => Err(()),
    }
}

/// Section 11.3's operator table: the arity, sort and attributes that each operator allows.
fn validate_node_shape(node: &EvpNode, state: &State<'_>) -> Result<(), ()> {
    let sort_of = |class: u32| state.sort(state.find(class));
    let width = bits_width(&node.sort).ok_or(())?;
    match node.operation.as_str() {
        "const" => {
            let raw = attribute_value(node)?;
            if !node.children.is_empty() || raw & !mask(width) != 0 {
                return Err(());
            }
        }
        "add" | "sub" | "mul" | "and" | "or" | "xor" => {
            if !node.attributes.is_empty() || node.children.len() != 2 {
                return Err(());
            }
            for child in &node.children {
                if sort_of(*child) != node.sort {
                    return Err(());
                }
            }
        }
        "icmp.eq" | "icmp.ne" | "icmp.slt" | "icmp.sle" | "icmp.ult" | "icmp.ule" => {
            if node.sort != "bits<1>" || !node.attributes.is_empty() || node.children.len() != 2 {
                return Err(());
            }
            let left = sort_of(node.children[0]);
            let right = sort_of(node.children[1]);
            if left != right || bits_width(left).is_none() {
                return Err(());
            }
        }
        // A shift's shifted operand is its own sort and its amount is any `bits<M>`; a width
        // change consumes one sort and produces another, both within the bound (Section 8.5,
        // revision 1.9.44).
        "shl" | "lshr" | "ashr" => {
            if !node.attributes.is_empty() || node.children.len() != 2 {
                return Err(());
            }
            if sort_of(node.children[0]) != node.sort
                || bits_width(sort_of(node.children[1])).is_none()
            {
                return Err(());
            }
        }
        "zext" | "sext" => {
            if !node.attributes.is_empty() || node.children.len() != 1 {
                return Err(());
            }
            let source = bits_width(sort_of(node.children[0])).ok_or(())?;
            if source > width {
                return Err(());
            }
        }
        "divisor_nonzero" => {
            if node.sort != "bits<1>"
                || !node.attributes.is_empty()
                || node.children.len() != 1
                || bits_width(sort_of(node.children[0])).is_none()
            {
                return Err(());
            }
        }
        "signed_div_rem_no_overflow"
        | "signed_add_defined"
        | "signed_sub_defined"
        | "signed_mul_defined"
        | "shift_count_defined.unsigned"
        | "shift_count_defined.signed" => {
            if node.sort != "bits<1>" || !node.attributes.is_empty() || node.children.len() != 2 {
                return Err(());
            }
            let a = sort_of(node.children[0]);
            let b = sort_of(node.children[1]);
            if bits_width(a).is_none()
                || bits_width(b).is_none()
                || (!node.operation.starts_with("shift_count_defined.") && a != b)
            {
                return Err(());
            }
        }
        "trunc" => {
            if !node.attributes.is_empty() || node.children.len() != 1 {
                return Err(());
            }
            let source = bits_width(sort_of(node.children[0])).ok_or(())?;
            if width > source {
                return Err(());
            }
        }
        _ => return Err(()),
    }
    Ok(())
}

fn expected_node(
    instruction: &Inst,
    node: u32,
    owner: u32,
    values: &HashMap<u32, u32>,
) -> Result<EvpNode, ()> {
    let result = inst_results(instruction).first().copied().ok_or(())?;
    let (operation, operands, attributes) = match instruction {
        Inst::Const(_, raw) => ("const", Vec::new(), vec![("value".to_owned(), *raw)]),
        Inst::Add(_, left, right) => ("add", vec![left, right], Vec::new()),
        Inst::Sub(_, left, right) => ("sub", vec![left, right], Vec::new()),
        Inst::Mul(_, left, right) => ("mul", vec![left, right], Vec::new()),
        Inst::And(_, left, right) => ("and", vec![left, right], Vec::new()),
        Inst::Or(_, left, right) => ("or", vec![left, right], Vec::new()),
        Inst::Xor(_, left, right) => ("xor", vec![left, right], Vec::new()),
        Inst::ICmp(_, comparison, left, right) => (
            match comparison {
                CmpOp::Eq => "icmp.eq",
                CmpOp::Ne => "icmp.ne",
                CmpOp::SLt => "icmp.slt",
                CmpOp::SLe => "icmp.sle",
                CmpOp::ULt => "icmp.ult",
                CmpOp::ULe => "icmp.ule",
            },
            vec![left, right],
            Vec::new(),
        ),
        Inst::Shl(_, shifted, amount) => ("shl", vec![shifted, amount], Vec::new()),
        Inst::LShr(_, shifted, amount) => ("lshr", vec![shifted, amount], Vec::new()),
        Inst::AShr(_, shifted, amount) => ("ashr", vec![shifted, amount], Vec::new()),
        Inst::ZExt(_, source, _) => ("zext", vec![source], Vec::new()),
        Inst::SExt(_, source, _) => ("sext", vec![source], Vec::new()),
        Inst::Trunc(_, source, _) => ("trunc", vec![source], Vec::new()),
        Inst::DivisorNonZero(_, a) => ("divisor_nonzero", vec![a], Vec::new()),
        Inst::SignedDivRemNoOverflow(_, a, b) => {
            ("signed_div_rem_no_overflow", vec![a, b], Vec::new())
        }
        Inst::SignedAddDefined(_, a, b) => ("signed_add_defined", vec![a, b], Vec::new()),
        Inst::SignedSubDefined(_, a, b) => ("signed_sub_defined", vec![a, b], Vec::new()),
        Inst::SignedMulDefined(_, a, b) => ("signed_mul_defined", vec![a, b], Vec::new()),
        Inst::ShiftCountDefined {
            shifted,
            amount,
            amount_signed,
            ..
        } => (
            if *amount_signed {
                "shift_count_defined.signed"
            } else {
                "shift_count_defined.unsigned"
            },
            vec![shifted, amount],
            Vec::new(),
        ),
        _ => return Err(()),
    };
    Ok(EvpNode {
        node,
        owner,
        source: EvpNodeSource::Before,
        operation: operation.to_owned(),
        sort: packed_type(&result.ty),
        effect: EvpEffectClass::Pure,
        attributes,
        children: operands
            .into_iter()
            .map(|operand| values.get(&operand.id).copied().ok_or(()))
            .collect::<Result<_, _>>()?,
    })
}

fn find_instruction<'a>(module: &'a Module, id: &evocc_proof::EvpRegionId) -> Option<&'a Inst> {
    let function = module
        .functions
        .iter()
        .find(|function| function.name == id.function)?;
    let block = if id.block == "entry" {
        function.blocks.first()?
    } else {
        let block_id = id.block.strip_prefix('b')?.parse().ok()?;
        function.blocks.iter().find(|block| block.id == block_id)?
    };
    block.insts.get(id.instruction as usize)
}

fn find_value<'a>(module: &'a Module, function_name: &str, id: u32) -> Option<&'a Value> {
    let function = module
        .functions
        .iter()
        .find(|function| function.name == function_name)?;
    for block in &function.blocks {
        if let Some(value) = block
            .args
            .iter()
            .map(|argument| &argument.value)
            .find(|value| value.id == id)
        {
            return Some(value);
        }
        for instruction in &block.insts {
            if let Some(value) = inst_results(instruction)
                .into_iter()
                .find(|value| value.id == id)
            {
                return Some(value);
            }
        }
    }
    None
}

pub(crate) fn bits_width(sort: &str) -> Option<u16> {
    let width = sort
        .strip_prefix("bits<")?
        .strip_suffix('>')?
        .parse()
        .ok()?;
    (1..=64).contains(&width).then_some(width)
}

pub(crate) fn mask(width: u16) -> u64 {
    if width == 64 {
        u64::MAX
    } else {
        (1_u64 << width) - 1
    }
}

pub(crate) fn signed(raw: u64, width: u16) -> i128 {
    let sign = 1_u64 << (width - 1);
    if raw & sign == 0 {
        i128::from(raw)
    } else {
        i128::from(raw) - (1_i128 << width)
    }
}

fn packed_type(ty: &EvoIRType) -> String {
    match ty {
        EvoIRType::Bits(width) => format!("bits<{width}>"),
        _ => format!("{ty:?}"),
    }
}

#[cfg(test)]
mod tests;
