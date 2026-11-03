use evocc_evoir::{Block, BlockArg, Function, FunctionParam};
use evocc_proof::{EvpEvent, EvpExtraction, EvpExtractionChoice, EvpProofRef, EvpRewrite};

use super::*;
use crate::eligibility::derive_eligible_regions;
use crate::reassemble::reassemble;

/// One region through the generic replay, as the checker runs it.
fn replay_region(
    module: &Module,
    claimed: &EvpRegion,
    derived: &EligibleRegion,
    seed_facts: &SeedFacts,
    registry: Registry,
) -> Result<RegionReplacement, ()> {
    replay_all(
        module,
        std::slice::from_ref(claimed),
        std::slice::from_ref(derived),
        seed_facts,
        registry,
    )
    .map(|mut plans| plans.remove(0))
}

#[derive(Clone, Copy)]
enum Replacement {
    Alias(u32),
    Constant(u64),
}

fn bits(id: u32) -> Value {
    Value {
        id,
        ty: EvoIRType::Bits(32),
    }
}

fn bit(id: u32) -> Value {
    Value {
        id,
        ty: EvoIRType::Bits(1),
    }
}

fn module(insts: Vec<Inst>, root: Value, with_input: bool) -> Module {
    Module {
        reserved_registers: Vec::new(),
        tls: Vec::new(),
        lifecycle: Vec::new(),
        aliases: Vec::new(),
        assembly: Vec::new(),
        extern_objects: Vec::new(),
        declares: Vec::new(),
        globals: Vec::new(),
        functions: vec![Function {
            section: None,
            patchable_entry: None,
            stack_protect: false,
            alignment: 4,
            linkage: evocc_evoir::Linkage::Strong,
            visibility: evocc_evoir::GlobalVisibility::External,
            variadic: false,
            name: "main".to_owned(),
            params: if with_input {
                vec![FunctionParam {
                    name: "x".to_owned(),
                    ty: EvoIRType::Bits(32),
                }]
            } else {
                Vec::new()
            },
            ret_tys: vec![root.ty.clone()],
            effects: Default::default(),
            blocks: vec![Block {
                id: 0,
                args: if with_input {
                    vec![BlockArg {
                        name: "x".to_owned(),
                        value: bits(0),
                    }]
                } else {
                    Vec::new()
                },
                insts,
                terminator: Inst::Ret(vec![root]),
            }],
            param_marks: Vec::new(),
        }],
    }
}

fn certificate_region(
    module: &Module,
    root_value: u32,
    rule: &str,
    replacement: Replacement,
    bindings: &[(&str, u32)],
) -> (EvpRegion, EligibleRegion) {
    let derived = derive_eligible_regions(module)
        .into_iter()
        .find(|region| region.root_value == root_value)
        .expect("eligible test root");
    let mut value_classes = derived
        .seeds
        .iter()
        .map(|seed| (seed.value, seed.class))
        .collect::<HashMap<_, _>>();
    let mut nodes = Vec::new();
    for witness in &derived.witnesses {
        let instruction = find_instruction(module, witness).expect("witness instruction");
        let node_id = u32::try_from(nodes.len()).unwrap();
        let owner = u32::try_from(derived.seeds.len() + nodes.len()).unwrap();
        let node = expected_node(instruction, node_id, owner, &value_classes).unwrap();
        value_classes.insert(inst_results(instruction)[0].id, owner);
        nodes.push(node);
    }
    let root_node = derived
        .witnesses
        .iter()
        .position(|witness| *witness == derived.id)
        .unwrap() as u32;
    let lhs = nodes[root_node as usize].owner;
    let (rhs, rhs_ref, extraction) = match replacement {
        Replacement::Alias(value) => {
            let class = value_classes[&value];
            let extraction =
                if let Some(index) = derived.seeds.iter().position(|seed| seed.value == value) {
                    EvpExtractionChoice::Seed(index as u32)
                } else {
                    let node = nodes
                        .iter()
                        .find(|node| {
                            find_instruction(module, &derived.witnesses[node.node as usize])
                                .is_some_and(|instruction| inst_results(instruction)[0].id == value)
                        })
                        .unwrap();
                    EvpExtractionChoice::Node(node.node)
                };
            (class, EvpProofRef::Class(class), extraction)
        }
        Replacement::Constant(raw) => {
            let root_sort = nodes[root_node as usize].sort.clone();
            let existing = (!rule.starts_with("p0_1"))
                .then(|| {
                    nodes.iter().find(|node| {
                        node.operation == "const"
                            && node.sort == root_sort
                            && node.attributes == [("value".to_owned(), raw)]
                    })
                })
                .flatten();
            let node = if let Some(node) = existing {
                node.node
            } else {
                let node = u32::try_from(nodes.len()).unwrap();
                let owner = u32::try_from(derived.seeds.len() + nodes.len()).unwrap();
                nodes.push(EvpNode {
                    node,
                    owner,
                    source: EvpNodeSource::Derived,
                    operation: "const".to_owned(),
                    sort: root_sort,
                    effect: EvpEffectClass::Pure,
                    attributes: vec![("value".to_owned(), raw)],
                    children: Vec::new(),
                });
                node
            };
            let class = nodes[node as usize].owner;
            (
                class,
                EvpProofRef::Node(node),
                EvpExtractionChoice::Node(node),
            )
        }
    };
    let result = lhs.min(rhs);
    let mut events = nodes.into_iter().map(EvpEvent::Node).collect::<Vec<_>>();
    events.push(EvpEvent::Rewrite(EvpRewrite {
        rule: rule.to_owned(),
        lhs_pre: lhs,
        rhs_pre: rhs,
        result,
        lhs: EvpProofRef::Node(root_node),
        rhs: rhs_ref,
        bindings: bindings
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value_classes[value]))
            .collect(),
        premises: Vec::new(),
    }));
    (
        EvpRegion {
            id: derived.id.clone(),
            root_value: derived.root_value,
            witnesses: derived.witnesses.clone(),
            seeds: derived.seeds.clone(),
            events,
            extractions: vec![EvpExtraction {
                class: result,
                choice: extraction,
            }],
            root_class: result,
        },
        derived,
    )
}

fn check(
    module: Module,
    root: u32,
    rule: &str,
    replacement: Replacement,
    bindings: &[(&str, u32)],
) {
    let (region, derived) = certificate_region(&module, root, rule, replacement, bindings);
    let plan = replay_region(
        &module,
        &region,
        &derived,
        &SeedFacts::of(&module),
        Registry::Reviewed,
    )
    .unwrap_or_else(|()| panic!("reviewed rule {rule} must replay"));
    reassemble(&module, vec![plan])
        .unwrap_or_else(|()| panic!("reviewed rule {rule} must reassemble"));
}

#[test]
fn every_reviewed_identity_rule_replays() {
    let binary_cases = [
        (
            "p0_001_add_zero_rhs",
            "add",
            false,
            0,
            Replacement::Alias(0),
        ),
        ("p0_002_add_zero_lhs", "add", true, 0, Replacement::Alias(0)),
        ("p0_003_mul_one_rhs", "mul", false, 1, Replacement::Alias(0)),
        ("p0_004_mul_one_lhs", "mul", true, 1, Replacement::Alias(0)),
        (
            "p0_005_and_zero_rhs",
            "and",
            false,
            0,
            Replacement::Constant(0),
        ),
        (
            "p0_006_and_zero_lhs",
            "and",
            true,
            0,
            Replacement::Constant(0),
        ),
        ("p0_007_or_zero_rhs", "or", false, 0, Replacement::Alias(0)),
        ("p0_008_or_zero_lhs", "or", true, 0, Replacement::Alias(0)),
    ];
    for (rule, operation, constant_left, constant, replacement) in binary_cases {
        let constant_value = bits(1);
        let result = bits(2);
        let (left, right) = if constant_left {
            (constant_value.clone(), bits(0))
        } else {
            (bits(0), constant_value.clone())
        };
        let instruction = match operation {
            "add" => Inst::Add(result.clone(), left, right),
            "mul" => Inst::Mul(result.clone(), left, right),
            "and" => Inst::And(result.clone(), left, right),
            "or" => Inst::Or(result.clone(), left, right),
            _ => unreachable!(),
        };
        check(
            module(
                vec![Inst::Const(constant_value, constant), instruction],
                result,
                true,
            ),
            2,
            rule,
            replacement,
            &[("x", 0)],
        );
    }

    let zero = bits(1);
    let inner = bits(2);
    let outer = bits(3);
    check(
        module(
            vec![
                Inst::Const(zero.clone(), 0),
                Inst::Sub(inner.clone(), zero.clone(), bits(0)),
                Inst::Sub(outer.clone(), zero, inner),
            ],
            outer,
            true,
        ),
        3,
        "p0_009_double_neg",
        Replacement::Alias(0),
        &[("x", 0)],
    );

    let comparisons = [
        ("p0_010_icmp_eq_self", CmpOp::Eq, 1),
        ("p0_011_icmp_ne_self", CmpOp::Ne, 0),
        ("p0_012_icmp_slt_self", CmpOp::SLt, 0),
        ("p0_013_icmp_sle_self", CmpOp::SLe, 1),
        ("p0_014_icmp_ult_self", CmpOp::ULt, 0),
        ("p0_015_icmp_ule_self", CmpOp::ULe, 1),
    ];
    for (rule, comparison, result_raw) in comparisons {
        let result = bit(1);
        check(
            module(
                vec![Inst::ICmp(result.clone(), comparison, bits(0), bits(0))],
                result,
                true,
            ),
            1,
            rule,
            Replacement::Constant(result_raw),
            &[("x", 0)],
        );
    }
}

#[test]
fn every_reviewed_constant_fold_is_recomputed() {
    let cases = [
        ("p0_100_fold_add", "add", CmpOp::Eq, 12),
        ("p0_101_fold_sub", "sub", CmpOp::Eq, 2),
        ("p0_102_fold_mul", "mul", CmpOp::Eq, 35),
        ("p0_103_fold_and", "and", CmpOp::Eq, 5),
        ("p0_104_fold_or", "or", CmpOp::Eq, 7),
        ("p0_105_fold_xor", "xor", CmpOp::Eq, 2),
        ("p0_106_fold_icmp_eq", "icmp", CmpOp::Eq, 0),
        ("p0_107_fold_icmp_ne", "icmp", CmpOp::Ne, 1),
        ("p0_108_fold_icmp_slt", "icmp", CmpOp::SLt, 0),
        ("p0_109_fold_icmp_sle", "icmp", CmpOp::SLe, 0),
        ("p0_110_fold_icmp_ult", "icmp", CmpOp::ULt, 0),
        ("p0_111_fold_icmp_ule", "icmp", CmpOp::ULe, 0),
    ];
    for (rule, operation, comparison, expected) in cases {
        let left = bits(0);
        let right = bits(1);
        let result = if operation == "icmp" { bit(2) } else { bits(2) };
        let root = match operation {
            "add" => Inst::Add(result.clone(), left.clone(), right.clone()),
            "sub" => Inst::Sub(result.clone(), left.clone(), right.clone()),
            "mul" => Inst::Mul(result.clone(), left.clone(), right.clone()),
            "and" => Inst::And(result.clone(), left.clone(), right.clone()),
            "or" => Inst::Or(result.clone(), left.clone(), right.clone()),
            "xor" => Inst::Xor(result.clone(), left.clone(), right.clone()),
            "icmp" => Inst::ICmp(result.clone(), comparison, left.clone(), right.clone()),
            _ => unreachable!(),
        };
        check(
            module(
                vec![Inst::Const(left, 7), Inst::Const(right, 5), root],
                result,
                false,
            ),
            2,
            rule,
            Replacement::Constant(expected),
            &[("a", 0), ("b", 1)],
        );
    }
}

#[test]
fn fold_payload_registry_and_bindings_are_not_trusted() {
    let left = bits(0);
    let right = bits(1);
    let result = bits(2);
    let module = module(
        vec![
            Inst::Const(left.clone(), 7),
            Inst::Const(right.clone(), 5),
            Inst::Add(result.clone(), left, right),
        ],
        result,
        false,
    );
    let (valid, derived) = certificate_region(
        &module,
        2,
        "p0_100_fold_add",
        Replacement::Constant(12),
        &[("a", 0), ("b", 1)],
    );
    let mut bad_payload = valid.clone();
    let EvpEvent::Node(node) = &mut bad_payload.events[3] else {
        panic!()
    };
    node.attributes[0].1 = 13;
    assert!(replay_region(
        &module,
        &bad_payload,
        &derived,
        &SeedFacts::of(&module),
        Registry::Reviewed
    )
    .is_err());

    let mut unknown_rule = valid.clone();
    let EvpEvent::Rewrite(rewrite) = unknown_rule.events.last_mut().unwrap() else {
        panic!()
    };
    rewrite.rule = "producer_supplied_add".to_owned();
    assert!(replay_region(
        &module,
        &unknown_rule,
        &derived,
        &SeedFacts::of(&module),
        Registry::Reviewed
    )
    .is_err());

    let mut wrong_binding = valid;
    let EvpEvent::Rewrite(rewrite) = wrong_binding.events.last_mut().unwrap() else {
        panic!()
    };
    rewrite.bindings[0].1 = 1;
    assert!(replay_region(
        &module,
        &wrong_binding,
        &derived,
        &SeedFacts::of(&module),
        Registry::Reviewed
    )
    .is_err());
}
