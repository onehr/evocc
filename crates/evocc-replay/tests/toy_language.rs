//! A second language on the generic replay: natural-number expressions.
//!
//! The module is a straight-line program. Each line is an input, a number, or an operator on
//! two earlier lines. The sort `nat` has the operators `add`, `mul`, `sub` and `div`. The
//! operator `lt` has the sort `bool`, and only the sort check of a merge uses it. The registry
//! `nat.v1` has five rules. `div_mul` has a side condition, and `fold_add` has a builder.
//!
//! The language implements four methods of `Language`: `before` (the nodes of the witnesses),
//! `node` (the operator table), `rule` (the registry) and `semantic` (the side conditions and
//! the builders). The function `manifest` stands for eligibility: it offers the regions. The
//! crate does the rest. The tests at the end each change one fact of a valid certificate.

use std::collections::BTreeSet;

use evocc_proof::{
    EvpCongruence, EvpEffectClass, EvpEvent, EvpExtraction, EvpExtractionChoice, EvpNode,
    EvpNodeSource, EvpProofRef, EvpRegion, EvpRegionId, EvpRewrite, EvpSeed, EvpSeedOrigin,
};
use evocc_replay::{
    constant, replay_regions, Before, Choice, Found, Language, Manifest, Pat, Reject, Replacement,
    Rhs, Rule, Selection, State,
};

const NAT: &str = "nat";

#[derive(Clone, Copy)]
enum Line {
    Input,
    Num(u64),
    Op(&'static str, usize, usize),
}

/// The registry `nat.v1`. Each rule reads like its line in a registry text:
/// `div_mul div(mul(?x,?k),?k) => ?x when nonzero(?k)`.
#[rustfmt::skip]
const V1: [Rule; 5] = [
    Rule::new("add_zero", Pat::Op("add", &[Pat::Var("x"), Pat::ConstLike("x", 0)]), Rhs::Class("x"), "true"),
    Rule::new("mul_two", Pat::Op("mul", &[Pat::Var("x"), Pat::ConstLike("x", 2)]), Rhs::Node(Pat::Op("add", &[Pat::Var("x"), Pat::Var("x")])), "true"),
    Rule::new("sub_self", Pat::Op("sub", &[Pat::Var("x"), Pat::Var("x")]), Rhs::Node(Pat::ConstLike("x", 0)), "true"),
    Rule::new("div_mul", Pat::Op("div", &[Pat::Op("mul", &[Pat::Var("x"), Pat::Var("k")]), Pat::Var("k")]), Rhs::Class("x"), "nonzero(?k)"),
    Rule::new("fold_add", Pat::Op("add", &[Pat::Var("a"), Pat::Var("b")]), Rhs::Built("fold.add"), "all_const"),
];

/// The rule that `nat.v2` adds. It is sound, and `nat.v1` does not hold it.
const MUL_ZERO: Rule = Rule::new(
    "mul_zero",
    Pat::Op("mul", &[Pat::Var("x"), Pat::ConstLike("x", 0)]),
    Rhs::Node(Pat::ConstLike("x", 0)),
    "true",
);

struct Nat {
    program: Vec<Line>,
    rules: Vec<Rule>,
}

impl Nat {
    fn v1(program: &[Line]) -> Self {
        Self {
            program: program.to_vec(),
            rules: V1.to_vec(),
        }
    }

    fn v2(program: &[Line]) -> Self {
        let mut language = Self::v1(program);
        language.rules.push(MUL_ZERO);
        language
    }
}

impl Language for Nat {
    fn before(&self, manifest: &Manifest) -> Result<Before, Reject> {
        let seeds = manifest.seeds.len();
        let class_of = |line: usize| {
            let seed = manifest
                .seeds
                .iter()
                .position(|seed| seed.value as usize == line);
            let witness = manifest
                .witnesses
                .iter()
                .position(|id| id.instruction as usize == line);
            seed.or(witness.map(|index| seeds + index))
                .and_then(|class| u32::try_from(class).ok())
                .ok_or(Reject("nat: an operand is neither a seed nor a witness"))
        };
        let mut nodes = Vec::new();
        for (index, witness) in manifest.witnesses.iter().enumerate() {
            let (operation, attributes, operands) = match self.program[witness.instruction as usize]
            {
                Line::Num(value) => ("const", vec![("value".to_owned(), value)], Vec::new()),
                Line::Op(operation, left, right) => (operation, Vec::new(), vec![left, right]),
                Line::Input => return Err(Reject("nat: an input is not a witness")),
            };
            nodes.push(EvpNode {
                node: index as u32,
                owner: (seeds + index) as u32,
                source: EvpNodeSource::Before,
                operation: operation.to_owned(),
                sort: NAT.to_owned(),
                effect: EvpEffectClass::Pure,
                attributes,
                children: operands
                    .into_iter()
                    .map(class_of)
                    .collect::<Result<_, _>>()?,
            });
        }
        let root = manifest.witnesses.iter().position(|id| *id == manifest.id);
        Ok(Before {
            nodes,
            root: root.ok_or(Reject("nat: the root is not a witness"))?,
        })
    }

    fn node(&self, state: &State<'_>, node: &EvpNode) -> Result<(), Reject> {
        let (arity, sort) = match node.operation.as_str() {
            "const" => (0, NAT),
            "add" | "mul" | "sub" | "div" => (2, NAT),
            "lt" => (2, "bool"),
            _ => return Err(Reject("nat: unknown operator")),
        };
        let attributes_fit = (node.operation == "const") == constant(node).is_some()
            && (node.operation == "const" || node.attributes.is_empty());
        if node.sort != sort
            || node.children.len() != arity
            || node.children.iter().any(|child| state.sort(*child) != NAT)
            || !attributes_fit
        {
            return Err(Reject(
                "nat: a node has the wrong sort, arity or attributes",
            ));
        }
        Ok(())
    }

    fn rule(&self, name: &str) -> Option<&Rule> {
        self.rules.iter().find(|rule| rule.name == name)
    }

    fn semantic(&self, state: &State<'_>, found: &Found<'_>) -> Result<(), Reject> {
        if !found.rewrite.premises.is_empty() {
            return Err(Reject("nat: the language records no premises"));
        }
        match found.rule.when {
            "true" => Ok(()),
            "nonzero(?k)" => {
                let class = found.class("k")?;
                let nonzero = state.nodes().iter().any(|node| {
                    state.find(node.owner) == class && constant(node).is_some_and(|v| v != 0)
                });
                nonzero
                    .then_some(())
                    .ok_or(Reject("nat: the side condition nonzero(?k) is false"))
            }
            "all_const" => {
                let sum = value(state, found.class("a")?)? + value(state, found.class("b")?)?;
                let built = found.rhs.ok_or(Reject("nat: a builder needs a node"))?;
                (constant(built) == Some(sum) && built.sort == NAT)
                    .then_some(())
                    .ok_or(Reject("nat: fold.add is not the sum of the constants"))
            }
            _ => Err(Reject("nat: unknown side condition")),
        }
    }
}

/// The one value that the constants of a class agree on.
fn value(state: &State<'_>, class: u32) -> Result<u64, Reject> {
    let values: BTreeSet<u64> = state
        .nodes()
        .iter()
        .filter(|node| state.find(node.owner) == state.find(class))
        .filter_map(|node| constant(node))
        .collect();
    match values.into_iter().collect::<Vec<_>>().as_slice() {
        [only] => Ok(*only),
        _ => Err(Reject(
            "nat: all_const needs exactly one constant in each class",
        )),
    }
}

fn id(line: usize) -> EvpRegionId {
    EvpRegionId {
        function: "f".to_owned(),
        block: "entry".to_owned(),
        instruction: line as u64,
    }
}

/// The region of `root`: the lines it depends on are the witnesses, and the inputs are the seeds.
fn manifest(program: &[Line], root: usize) -> Manifest {
    let mut witnesses = BTreeSet::new();
    let mut pending = vec![root];
    while let Some(line) = pending.pop() {
        if matches!(program[line], Line::Input) || !witnesses.insert(line) {
            continue;
        }
        if let Line::Op(_, left, right) = program[line] {
            pending.extend([left, right]);
        }
    }
    let mut seeds = Vec::new();
    for line in &witnesses {
        if let Line::Op(_, left, right) = program[*line] {
            for operand in [left, right] {
                if matches!(program[operand], Line::Input) && !seeds.contains(&operand) {
                    seeds.push(operand);
                }
            }
        }
    }
    Manifest {
        id: id(root),
        root_value: root as u32,
        witnesses: witnesses.into_iter().map(id).collect(),
        seeds: seeds
            .into_iter()
            .enumerate()
            .map(|(class, line)| EvpSeed {
                value: line as u32,
                sort: NAT.to_owned(),
                origin: EvpSeedOrigin::Input,
                class: class as u32,
            })
            .collect(),
    }
}

fn node(
    id: u32,
    owner: u32,
    source: EvpNodeSource,
    operation: &str,
    value: Option<u64>,
    children: &[u32],
) -> EvpEvent {
    EvpEvent::Node(EvpNode {
        node: id,
        owner,
        source,
        operation: operation.to_owned(),
        sort: NAT.to_owned(),
        effect: EvpEffectClass::Pure,
        attributes: value
            .map(|value| vec![("value".to_owned(), value)])
            .unwrap_or_default(),
        children: children.to_vec(),
    })
}

fn before(id: u32, owner: u32, operation: &str, value: Option<u64>, children: &[u32]) -> EvpEvent {
    node(id, owner, EvpNodeSource::Before, operation, value, children)
}

fn derived(id: u32, owner: u32, operation: &str, value: Option<u64>, children: &[u32]) -> EvpEvent {
    node(
        id,
        owner,
        EvpNodeSource::Derived,
        operation,
        value,
        children,
    )
}

fn rewrite(
    rule: &str,
    lhs_pre: u32,
    rhs_pre: u32,
    lhs: u32,
    rhs: EvpProofRef,
    bindings: &[(&str, u32)],
) -> EvpEvent {
    EvpEvent::Rewrite(EvpRewrite {
        rule: rule.to_owned(),
        lhs_pre,
        rhs_pre,
        result: lhs_pre.min(rhs_pre),
        lhs: EvpProofRef::Node(lhs),
        rhs,
        bindings: bindings
            .iter()
            .map(|(name, class)| ((*name).to_owned(), *class))
            .collect(),
        premises: Vec::new(),
    })
}

fn congruence(lhs_pre: u32, rhs_pre: u32, lhs_node: u32, rhs_node: u32) -> EvpEvent {
    EvpEvent::Congruence(EvpCongruence {
        lhs_pre,
        rhs_pre,
        result: lhs_pre.min(rhs_pre),
        lhs_node,
        rhs_node,
    })
}

/// A certificate for the region of `root`, with the manifest the language derives for it.
fn region(
    program: &[Line],
    root: usize,
    events: Vec<EvpEvent>,
    extractions: &[(u32, EvpExtractionChoice)],
    root_class: u32,
) -> (EvpRegion, Manifest) {
    let manifest = manifest(program, root);
    let region = EvpRegion {
        id: manifest.id.clone(),
        root_value: manifest.root_value,
        witnesses: manifest.witnesses.clone(),
        seeds: manifest.seeds.clone(),
        events,
        extractions: extractions
            .iter()
            .map(|(class, choice)| EvpExtraction {
                class: *class,
                choice: *choice,
            })
            .collect(),
        root_class,
    };
    (region, manifest)
}

fn check(
    language: &Nat,
    (region, manifest): &(EvpRegion, Manifest),
) -> Result<Vec<Replacement>, Reject> {
    replay_regions(
        language,
        std::slice::from_ref(manifest),
        std::slice::from_ref(region),
    )
}

fn only(mut replacements: Vec<Replacement>) -> Replacement {
    assert_eq!(replacements.len(), 1);
    replacements.remove(0)
}

fn selection(class: u32, choice: Choice) -> Selection {
    Selection { class, choice }
}

use EvpExtractionChoice::{Node as Pick, Seed};
use EvpProofRef::{Class, Node as Named};

// x + 0
const ADD_ZERO: [Line; 3] = [Line::Input, Line::Num(0), Line::Op("add", 0, 1)];

fn add_zero() -> (EvpRegion, Manifest) {
    region(
        &ADD_ZERO,
        2,
        vec![
            before(0, 1, "const", Some(0), &[]),
            before(1, 2, "add", None, &[0, 1]),
            rewrite("add_zero", 2, 0, 1, Class(0), &[("x", 0)]),
        ],
        &[(0, Seed(0))],
        0,
    )
}

// (x * 3) / 3
const DIV_MUL: [Line; 4] = [
    Line::Input,
    Line::Num(3),
    Line::Op("mul", 0, 1),
    Line::Op("div", 2, 1),
];

fn div_mul(program: &[Line], divisor: u64) -> (EvpRegion, Manifest) {
    region(
        program,
        3,
        vec![
            before(0, 1, "const", Some(divisor), &[]),
            before(1, 2, "mul", None, &[0, 1]),
            before(2, 3, "div", None, &[2, 1]),
            rewrite("div_mul", 3, 0, 2, Class(0), &[("k", 1), ("x", 0)]),
        ],
        &[(0, Seed(0))],
        0,
    )
}

// x * 2
const MUL_TWO: [Line; 3] = [Line::Input, Line::Num(2), Line::Op("mul", 0, 1)];

fn mul_two() -> (EvpRegion, Manifest) {
    region(
        &MUL_TWO,
        2,
        vec![
            before(0, 1, "const", Some(2), &[]),
            before(1, 2, "mul", None, &[0, 1]),
            derived(2, 3, "add", None, &[0, 0]),
            rewrite("mul_two", 2, 3, 1, Named(2), &[("x", 0)]),
        ],
        &[(0, Seed(0)), (2, Pick(2))],
        2,
    )
}

// 2 + 3
const FOLD: [Line; 3] = [Line::Num(2), Line::Num(3), Line::Op("add", 0, 1)];

fn fold() -> (EvpRegion, Manifest) {
    region(
        &FOLD,
        2,
        vec![
            before(0, 0, "const", Some(2), &[]),
            before(1, 1, "const", Some(3), &[]),
            before(2, 2, "add", None, &[0, 1]),
            derived(3, 3, "const", Some(5), &[]),
            rewrite("fold_add", 2, 3, 2, Named(3), &[("a", 0), ("b", 1)]),
        ],
        &[(2, Pick(3))],
        2,
    )
}

// (x + 0) * 3 - x * 3
const CONGRUENT: [Line; 7] = [
    Line::Input,
    Line::Num(0),
    Line::Op("add", 0, 1),
    Line::Num(3),
    Line::Op("mul", 2, 3),
    Line::Op("mul", 0, 3),
    Line::Op("sub", 4, 5),
];

/// `add_zero` makes `x + 0` and `x` one class. The two products then have children in one class,
/// so a congruence joins them, and `sub_self` folds their difference to zero.
fn congruent(with_add_zero: bool) -> (EvpRegion, Manifest) {
    let mut events = vec![
        before(0, 1, "const", Some(0), &[]),
        before(1, 2, "add", None, &[0, 1]),
        before(2, 3, "const", Some(3), &[]),
        before(3, 4, "mul", None, &[2, 3]),
        before(4, 5, "mul", None, &[0, 3]),
        before(5, 6, "sub", None, &[4, 5]),
        derived(6, 7, "const", Some(0), &[]),
    ];
    if with_add_zero {
        events.push(rewrite("add_zero", 2, 0, 1, Class(0), &[("x", 0)]));
    }
    events.push(congruence(4, 5, 3, 4));
    events.push(rewrite("sub_self", 6, 7, 5, Named(6), &[("x", 4)]));
    region(&CONGRUENT, 6, events, &[(6, Pick(6))], 6)
}

/// `x * 2 * 2 * ...` with `levels` products. `mul_two` makes each product the sum of the previous
/// class with itself, so the node that the extraction emits at one level uses the class of the
/// level before it twice.
fn doublings(levels: usize) -> (Vec<Line>, (EvpRegion, Manifest)) {
    let mut program = vec![Line::Input, Line::Num(2)];
    program.extend(
        (0..levels).map(|level| Line::Op("mul", if level == 0 { 0 } else { level + 1 }, 1)),
    );
    let levels32 = u32::try_from(levels).unwrap();
    let mut events = vec![before(0, 1, "const", Some(2), &[])];
    for level in 0..levels32 {
        let previous = if level == 0 { 0 } else { level + 1 };
        events.push(before(level + 1, level + 2, "mul", None, &[previous, 1]));
    }
    let mut extractions = vec![(0, Seed(0))];
    for level in 0..levels32 {
        let previous = if level == 0 { 0 } else { level + 1 };
        let (node, owner) = (levels32 + 1 + level, levels32 + 2 + level);
        events.push(derived(node, owner, "add", None, &[previous, previous]));
        events.push(rewrite(
            "mul_two",
            level + 2,
            owner,
            level + 1,
            Named(node),
            &[("x", previous)],
        ));
        extractions.push((level + 2, Pick(node)));
    }
    let certificate = region(&program, levels + 1, events, &extractions, levels32 + 1);
    (program, certificate)
}

fn derived_const(node: u32, owner: u32, value: u64) -> Choice {
    Choice::Fresh(EvpNode {
        node,
        owner,
        source: EvpNodeSource::Derived,
        operation: "const".to_owned(),
        sort: NAT.to_owned(),
        effect: EvpEffectClass::Pure,
        attributes: vec![("value".to_owned(), value)],
        children: Vec::new(),
    })
}

#[test]
fn an_identity_rule_replaces_the_sum_by_its_operand() {
    let replacement = only(check(&Nat::v1(&ADD_ZERO), &add_zero()).unwrap());
    assert_eq!(replacement.id, id(2));
    assert_eq!(replacement.root_class, 0);
    assert_eq!(replacement.selections, [selection(0, Choice::Seed(0))]);
}

#[test]
fn a_side_condition_that_holds_admits_the_nested_pattern() {
    let replacement = only(check(&Nat::v1(&DIV_MUL), &div_mul(&DIV_MUL, 3)).unwrap());
    assert_eq!(replacement.selections, [selection(0, Choice::Seed(0))]);
}

#[test]
fn an_emitted_node_is_extracted_with_its_children_first() {
    let replacement = only(check(&Nat::v1(&MUL_TWO), &mul_two()).unwrap());
    let Choice::Fresh(emitted) = &replacement.selections[1].choice else {
        panic!("a fresh node")
    };
    assert_eq!(
        (emitted.operation.as_str(), emitted.children.as_slice()),
        ("add", [0, 0].as_slice())
    );
    assert_eq!(replacement.selections[0], selection(0, Choice::Seed(0)));
    assert_eq!(replacement.root_class, 2);
}

#[test]
fn a_builder_makes_the_folded_constant() {
    let replacement = only(check(&Nat::v1(&FOLD), &fold()).unwrap());
    assert_eq!(
        replacement.selections,
        [selection(2, derived_const(3, 3, 5))]
    );
}

#[test]
fn a_congruence_lets_a_later_rewrite_fire() {
    let replacement = only(check(&Nat::v1(&CONGRUENT), &congruent(true)).unwrap());
    assert_eq!(replacement.root_class, 6);
    assert_eq!(
        replacement.selections,
        [selection(6, derived_const(6, 7, 0))]
    );
}

#[test]
fn an_extraction_is_not_judged_by_its_cost() {
    // The cost of level `n` is twice the cost of level `n - 1` plus one: at 70 levels it needs more
    // than 64 bits. The crate judges no cost, so that number must not decide the verdict.
    for levels in [1, 3, 70] {
        let (program, certificate) = doublings(levels);
        let replacement = only(check(&Nat::v1(&program), &certificate).unwrap());
        assert_eq!(replacement.selections.len(), levels + 1);
        assert_eq!(replacement.root_class, u32::try_from(levels).unwrap() + 1);
    }
}

fn rejected(language: &Nat, certificate: &(EvpRegion, Manifest), reason: &str) {
    let error = check(language, certificate).expect_err("the certificate must be rejected");
    assert!(
        error.0.contains(reason),
        "rejected for another reason: {error}"
    );
}

#[test]
fn a_rule_that_does_not_apply_is_rejected() {
    // Claims x + 0 = x + x, through the rule for x * 2.
    let certificate = region(
        &ADD_ZERO,
        2,
        vec![
            before(0, 1, "const", Some(0), &[]),
            before(1, 2, "add", None, &[0, 1]),
            derived(2, 3, "add", None, &[0, 0]),
            rewrite("mul_two", 2, 3, 1, Named(2), &[("x", 0)]),
        ],
        &[(0, Seed(0)), (2, Pick(2))],
        2,
    );
    rejected(
        &Nat::v1(&ADD_ZERO),
        &certificate,
        "does not match the left side",
    );
}

#[test]
fn a_false_side_condition_is_rejected() {
    // (x * 0) / 0 = x is the pattern of div_mul with k = 0.
    let zero = [
        Line::Input,
        Line::Num(0),
        Line::Op("mul", 0, 1),
        Line::Op("div", 2, 1),
    ];
    rejected(
        &Nat::v1(&zero),
        &div_mul(&zero, 0),
        "side condition nonzero(?k) is false",
    );
    assert!(check(&Nat::v1(&DIV_MUL), &div_mul(&DIV_MUL, 3)).is_ok());
}

#[test]
fn a_merge_with_no_justification_is_rejected() {
    // Without add_zero, the two products have children in different classes.
    rejected(
        &Nat::v1(&CONGRUENT),
        &congruent(false),
        "child pair is not in one class",
    );
}

#[test]
fn a_certificate_cannot_supply_its_own_rule() {
    // x * 0 = 0 is true in nat, and the certificate says which rule it uses. Only the
    // checker's registry decides whether the rule exists.
    let program = [Line::Input, Line::Num(0), Line::Op("mul", 0, 1)];
    let certificate = region(
        &program,
        2,
        vec![
            before(0, 1, "const", Some(0), &[]),
            before(1, 2, "mul", None, &[0, 1]),
            derived(2, 3, "const", Some(0), &[]),
            rewrite("mul_zero", 2, 3, 1, Named(2), &[("x", 0)]),
        ],
        &[(2, Pick(2))],
        2,
    );
    rejected(
        &Nat::v1(&program),
        &certificate,
        "registry has no such rule",
    );
    assert!(check(&Nat::v2(&program), &certificate).is_ok());
}

#[test]
fn a_congruence_needs_equal_attributes() {
    // Two constants have no children, so only their values tell them apart.
    let (mut region, manifest) = congruent(false);
    region.events[7] = congruence(1, 3, 0, 2);
    rejected(
        &Nat::v1(&CONGRUENT),
        &(region, manifest),
        "nodes differ in shape",
    );
}

#[test]
fn a_merge_joins_two_roots_of_one_sort() {
    // x + 0 = (x < x) joins a nat class and a bool class.
    let flag = EvpEvent::Node(EvpNode {
        node: 2,
        owner: 3,
        source: EvpNodeSource::Derived,
        operation: "lt".to_owned(),
        sort: "bool".to_owned(),
        effect: EvpEffectClass::Pure,
        attributes: Vec::new(),
        children: vec![0, 0],
    });
    let (mut region, manifest) = add_zero();
    region.events.insert(2, flag);
    region.events[3] = rewrite("add_zero", 2, 3, 1, Named(2), &[("x", 0)]);
    rejected(
        &Nat::v1(&ADD_ZERO),
        &(region, manifest),
        "two roots of one sort",
    );
    // The second use of add_zero names the class c2, which the first use merged into c0.
    let (mut region, manifest) = congruent(true);
    region.events.insert(8, region.events[7].clone());
    rejected(
        &Nat::v1(&CONGRUENT),
        &(region, manifest),
        "two roots of one sort",
    );
}

#[test]
fn a_congruence_needs_the_same_operator() {
    // x + x and x * x have the same children, and are not the same node.
    let program = [
        Line::Input,
        Line::Op("add", 0, 0),
        Line::Op("mul", 0, 0),
        Line::Op("sub", 1, 2),
    ];
    let certificate = region(
        &program,
        3,
        vec![
            before(0, 1, "add", None, &[0, 0]),
            before(1, 2, "mul", None, &[0, 0]),
            before(2, 3, "sub", None, &[1, 2]),
            congruence(1, 2, 0, 1),
        ],
        &[(3, Pick(2))],
        3,
    );
    rejected(&Nat::v1(&program), &certificate, "nodes differ in shape");
}

#[test]
fn bindings_must_be_in_ascending_order() {
    let (mut region, manifest) = div_mul(&DIV_MUL, 3);
    edit_rewrite(&mut region, |rewrite| rewrite.bindings.reverse());
    rejected(
        &Nat::v1(&DIV_MUL),
        &(region, manifest),
        "strictly ascending",
    );
}

#[test]
fn an_emitted_node_must_be_derived() {
    // x * 2 = x + x, with the x + x that the module already holds.
    let program = [
        Line::Input,
        Line::Num(2),
        Line::Op("mul", 0, 1),
        Line::Op("add", 0, 0),
        Line::Op("sub", 2, 3),
    ];
    let certificate = region(
        &program,
        4,
        vec![
            before(0, 1, "const", Some(2), &[]),
            before(1, 2, "mul", None, &[0, 1]),
            before(2, 3, "add", None, &[0, 0]),
            before(3, 4, "sub", None, &[2, 3]),
            rewrite("mul_two", 2, 3, 1, Named(2), &[("x", 0)]),
        ],
        &[(2, Pick(2))],
        2,
    );
    rejected(
        &Nat::v1(&program),
        &certificate,
        "not what the right side builds",
    );
}

#[test]
fn a_value_seeds_one_class_only() {
    let (mut region, mut manifest) = add_zero();
    let again = EvpSeed {
        class: 1,
        ..region.seeds[0].clone()
    };
    region.seeds.push(again.clone());
    manifest.seeds.push(again);
    rejected(&Nat::v1(&ADD_ZERO), &(region, manifest), "value repeats");
}

#[test]
fn a_derived_constant_does_not_match_a_left_side() {
    // x + x * 0: nat.v2 derives 0 for the product, but add_zero matches only a zero that the
    // module already holds. The next transaction can fire it.
    let program = [
        Line::Input,
        Line::Num(0),
        Line::Op("mul", 0, 1),
        Line::Op("add", 0, 2),
    ];
    let certificate = region(
        &program,
        3,
        vec![
            before(0, 1, "const", Some(0), &[]),
            before(1, 2, "mul", None, &[0, 1]),
            before(2, 3, "add", None, &[0, 2]),
            derived(3, 4, "const", Some(0), &[]),
            rewrite("mul_zero", 2, 4, 1, Named(3), &[("x", 0)]),
            rewrite("add_zero", 3, 0, 2, Class(0), &[("x", 0)]),
        ],
        &[(0, Seed(0))],
        0,
    );
    rejected(
        &Nat::v2(&program),
        &certificate,
        "does not match the left side",
    );
}

type Case = (&'static str, fn(&mut EvpRegion), &'static str);

fn edit_rewrite(region: &mut EvpRegion, edit: impl Fn(&mut EvpRewrite)) {
    for event in &mut region.events {
        if let EvpEvent::Rewrite(rewrite) = event {
            edit(rewrite);
        }
    }
}

/// Each change breaks one invariant of the replay. None of them is a rule or a side condition.
#[test]
fn the_replay_rejects_each_broken_invariant() {
    let cases: Vec<Case> = vec![
        (
            "events out of order",
            |r| r.events.swap(0, 1),
            "not the next id",
        ),
        (
            "a before node that is not its witness",
            |r| r.events[0] = before(0, 1, "const", Some(7), &[]),
            "not the next witness",
        ),
        (
            "a child that is not a class",
            |r| r.events[2] = derived(2, 3, "add", None, &[0, 9]),
            "child is not a class",
        ),
        (
            "an operator outside the table",
            |r| r.events[2] = derived(2, 3, "pow", None, &[0, 0]),
            "unknown operator",
        ),
        (
            "a node that is not pure",
            |r| {
                if let EvpEvent::Node(node) = &mut r.events[2] {
                    node.effect = EvpEffectClass::Effectful;
                }
            },
            "not pure",
        ),
        (
            "a merge whose result is not the smaller root",
            |r| edit_rewrite(r, |rewrite| rewrite.result = 3),
            "not the smaller",
        ),
        (
            "a right class that is not the right endpoint",
            |r| edit_rewrite(r, |rewrite| rewrite.rhs = Class(1)),
            "right class is not the right endpoint",
        ),
        (
            "a binding that is not a variable of the rule",
            |r| edit_rewrite(r, |rewrite| rewrite.bindings = vec![("y".to_owned(), 0)]),
            "pattern variables",
        ),
        (
            "a derived node that no rewrite names",
            |r| {
                r.events.pop();
            },
            "derived node is unused",
        ),
        (
            "an extraction without the entry of a child",
            |r| {
                r.extractions.remove(0);
            },
            "no earlier entry",
        ),
        (
            "an entry that the root does not reach",
            |r| {
                r.extractions.insert(
                    1,
                    EvpExtraction {
                        class: 1,
                        choice: Pick(0),
                    },
                )
            },
            "the root does not reach",
        ),
        (
            "a root that keeps its own node",
            |r| {
                r.extractions = vec![
                    EvpExtraction {
                        class: 0,
                        choice: Seed(0),
                    },
                    EvpExtraction {
                        class: 1,
                        choice: Pick(0),
                    },
                    EvpExtraction {
                        class: 2,
                        choice: Pick(1),
                    },
                ];
            },
            "root keeps its own node",
        ),
        (
            "two entries for one class",
            |r| {
                r.extractions.insert(
                    1,
                    EvpExtraction {
                        class: 0,
                        choice: Seed(0),
                    },
                )
            },
            "not final or repeats",
        ),
        (
            "a seed that is not in the class of its entry",
            |r| {
                r.extractions[0] = EvpExtraction {
                    class: 2,
                    choice: Seed(0),
                }
            },
            "seed is not in the class",
        ),
        (
            "a node that is not in the class of its entry",
            |r| {
                r.extractions[1] = EvpExtraction {
                    class: 2,
                    choice: Pick(0),
                }
            },
            "node is not in the class",
        ),
        (
            "a root class that is not final",
            |r| r.root_class = 3,
            "root class is not a final entry",
        ),
    ];
    for (name, edit, reason) in cases {
        let (mut region, manifest) = mul_two();
        edit(&mut region);
        let error = check(&Nat::v1(&MUL_TWO), &(region, manifest)).expect_err(name);
        assert!(
            error.0.contains(reason),
            "{name}: rejected for another reason: {error}"
        );
    }
}

#[test]
fn the_claimed_regions_must_be_derived_regions_in_order() {
    let language = Nat::v1(&ADD_ZERO);
    let (region, manifest) = add_zero();
    let claim = |manifests: &[Manifest], regions: &[EvpRegion]| {
        replay_regions(&language, manifests, regions)
    };
    assert!(claim(
        std::slice::from_ref(&manifest),
        std::slice::from_ref(&region)
    )
    .is_ok());
    // An omitted region makes no claim, and a certificate with no region is valid.
    assert_eq!(claim(std::slice::from_ref(&manifest), &[]), Ok(Vec::new()));
    let unknown = claim(&[], std::slice::from_ref(&region)).unwrap_err();
    assert!(unknown.0.contains("not eligible"), "{unknown}");
    let twice = claim(
        std::slice::from_ref(&manifest),
        &[region.clone(), region.clone()],
    )
    .unwrap_err();
    assert!(twice.0.contains("duplicate-free subsequence"), "{twice}");
    let mut other = manifest.clone();
    other.seeds[0].value = 5;
    let differs = claim(&[other], std::slice::from_ref(&region)).unwrap_err();
    assert!(differs.0.contains("manifests differ"), "{differs}");
}
