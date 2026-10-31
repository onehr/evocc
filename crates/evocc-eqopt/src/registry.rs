//! The producer's rule table, and the matcher that fires its `when true` and `width_min` rows.
//!
//! `registry_table.rs` is generated from the registry blocks of Section 11.6. The checker keeps its
//! own table, written by hand, and shares nothing with this module (Section 11.5, 11.6).
//!
//! A row of the `when true` tier replaces an operation by one of its operands, by a constant, or
//! by a truth value. A row of the `width_min` tier emits an operation. The folds and the
//! fact-driven rows keep their code and read their rule names and bindings from the table.

use std::collections::HashMap;

use evocc_evoir::{CmpOp, Inst, Value};

use crate::known_bits::KnownBits;
use crate::scalar_eq::{
    ingest_scalar_inst, is_constant, mask_raw, scalar_operands, scalar_result, scalar_width,
    Emitted, EmittedOperand, Replacement, RewriteOpportunity, ScalarFact, ScalarOperator,
    ScalarRewrite,
};

pub use crate::registry_table::{REGISTRIES, RULES};

/// A pattern. A variable stands for the value or class that a match binds to its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pat {
    /// `?x`
    Var(&'static str),
    /// `const_like(?x,K)`: a constant of the sort of `?x` with the value `K`.
    ConstLike(&'static str, u64),
    /// `op(p1,...)`
    Op(&'static str, &'static [Pat]),
}

/// The right side of a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rhs {
    /// `?x`
    Class(&'static str),
    /// `const_like(?x,K)`, or an operation on variables and constants.
    Node(Pat),
    /// `bool(K)`
    Bool(u64),
    /// A builder that the code computes: `known_const` or `fold.OP(?a,?b)`.
    Built(&'static str),
}

/// The side condition of a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cond {
    True,
    AllConst,
    FullyKnown,
    Covers(&'static str, &'static str),
    KnownZero(&'static str),
    WidthMin(&'static str, u16),
}

/// A rewrite rule: `lhs => rhs when <condition>`. `first` is the index of the registry whose block
/// prints it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub name: &'static str,
    pub first: usize,
    pub lhs: Pat,
    pub rhs: Rhs,
    pub when: Cond,
}

/// A reviewed registry. `base` is the index of the first registry of its family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Registry {
    pub name: &'static str,
    pub digest: &'static str,
    pub base: usize,
}

impl Rule {
    /// The operation that the left side matches.
    #[must_use]
    pub fn head(&self) -> &'static str {
        match self.lhs {
            Pat::Op(head, _) => head,
            _ => "",
        }
    }

    /// The operand position of variable `name` in the left side.
    pub(crate) fn position(&self, name: &str) -> Option<usize> {
        let Pat::Op(_, operands) = self.lhs else {
            return None;
        };
        operands
            .iter()
            .position(|operand| matches!(operand, Pat::Var(variable) if *variable == name))
    }
}

/// The rule with this name.
#[must_use]
pub fn rule(name: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| rule.name == name)
}

/// The first rule of the operation `head` whose side condition `wanted` admits.
pub(crate) fn find(head: &str, wanted: fn(&Cond) -> bool) -> Option<&'static Rule> {
    RULES
        .iter()
        .find(|rule| rule.head() == head && wanted(&rule.when))
}

/// The first `covers` or `known_zero` rule of `head`, in registry order, that the facts of the
/// operands satisfy.
pub(crate) fn fact_row(
    head: &str,
    fact_at: impl Fn(usize) -> Option<KnownBits>,
) -> Option<&'static Rule> {
    let fact = |rule: &Rule, name| rule.position(name).and_then(&fact_at);
    RULES
        .iter()
        .filter(|rule| rule.head() == head)
        .find(|rule| match rule.when {
            Cond::Covers(mask, value) => match (fact(rule, mask), fact(rule, value)) {
                (Some(mask), Some(value)) => mask.covers(value),
                _ => false,
            },
            Cond::KnownZero(zero) => fact(rule, zero).is_some_and(KnownBits::is_known_zero),
            _ => false,
        })
}

/// Whether some left side nests an operation `head`, so that a sweep must remember the
/// instructions that define such values.
pub(crate) fn is_nested(head: &str) -> bool {
    fn nests(pattern: &Pat, head: &str) -> bool {
        match pattern {
            Pat::Op(operation, operands) => {
                *operation == head || operands.iter().any(|operand| nests(operand, head))
            }
            _ => false,
        }
    }
    RULES.iter().any(|rule| match rule.lhs {
        Pat::Op(_, operands) => operands.iter().any(|operand| nests(operand, head)),
        _ => false,
    })
}

const OPERATORS: [(&str, ScalarOperator); 19] = [
    ("const", ScalarOperator::Const),
    ("add", ScalarOperator::Add),
    ("sub", ScalarOperator::Sub),
    ("mul", ScalarOperator::Mul),
    ("and", ScalarOperator::And),
    ("or", ScalarOperator::Or),
    ("xor", ScalarOperator::Xor),
    ("icmp.eq", ScalarOperator::ICmp(CmpOp::Eq)),
    ("icmp.ne", ScalarOperator::ICmp(CmpOp::Ne)),
    ("icmp.slt", ScalarOperator::ICmp(CmpOp::SLt)),
    ("icmp.sle", ScalarOperator::ICmp(CmpOp::SLe)),
    ("icmp.ult", ScalarOperator::ICmp(CmpOp::ULt)),
    ("icmp.ule", ScalarOperator::ICmp(CmpOp::ULe)),
    ("shl", ScalarOperator::Shl),
    ("lshr", ScalarOperator::LShr),
    ("ashr", ScalarOperator::AShr),
    ("zext", ScalarOperator::ZExt),
    ("sext", ScalarOperator::SExt),
    ("trunc", ScalarOperator::Trunc),
];

/// The name of an operator in the registry text and in the node stream.
pub(crate) fn operator_name(operator: ScalarOperator) -> &'static str {
    OPERATORS
        .iter()
        .find_map(|(name, candidate)| (*candidate == operator).then_some(*name))
        .unwrap_or_default()
}

fn operator_named(name: &str) -> Option<ScalarOperator> {
    OPERATORS
        .iter()
        .find_map(|(candidate, operator)| (*candidate == name).then_some(*operator))
}

/// What a pattern is matched against: values in the sweep, classes in a region.
pub(crate) trait Site {
    type Id: Clone;
    /// Whether two operands are one value or one class.
    fn same(&self, a: &Self::Id, b: &Self::Id) -> bool;
    /// Whether `operand` is the constant `raw` of the sort of `like`.
    fn constant(&self, operand: &Self::Id, like: &Self::Id, raw: u64) -> bool;
    /// The operands of each `head` node that defines `operand`, in the order a match tries them.
    fn defined_by(&self, operand: &Self::Id, head: &str) -> Vec<Vec<Self::Id>>;
}

/// The variables that a match binds, in the order it meets them.
pub(crate) type Bound<I> = Vec<(&'static str, I)>;

/// Match the arguments of a left side against `operands`. Variables and nested operations come
/// before `const_like` at each level, because a constant takes its sort from a variable.
pub(crate) fn bind<S: Site>(site: &S, args: &[Pat], operands: &[S::Id]) -> Option<Bound<S::Id>> {
    let mut bound = Vec::new();
    walk(site, args, operands, &mut bound).then_some(bound)
}

fn walk<S: Site>(site: &S, args: &[Pat], operands: &[S::Id], bound: &mut Bound<S::Id>) -> bool {
    let pairs = || args.iter().zip(operands);
    args.len() == operands.len()
        && pairs().all(|(arg, operand)| match arg {
            Pat::Var(name) => match bound.iter().find(|(known, _)| known == name) {
                Some((_, id)) => site.same(id, operand),
                None => {
                    bound.push((name, operand.clone()));
                    true
                }
            },
            Pat::Op(head, inner) => site.defined_by(operand, head).into_iter().any(|candidate| {
                let mark = bound.len();
                walk(site, inner, &candidate, bound) || {
                    bound.truncate(mark);
                    false
                }
            }),
            Pat::ConstLike(..) => true,
        })
        && pairs().all(|(arg, operand)| match arg {
            Pat::ConstLike(name, raw) => bound
                .iter()
                .find(|(known, _)| known == name)
                .is_some_and(|(_, like)| site.constant(operand, like, *raw)),
            _ => true,
        })
}

/// The sweep: values of one block, the constants it knows, and the instructions that define the
/// values a pattern nests.
struct Sweep<'a> {
    facts: &'a HashMap<u32, ScalarFact>,
    definitions: &'a HashMap<u32, Inst>,
}

impl Site for Sweep<'_> {
    type Id = Value;

    fn same(&self, a: &Value, b: &Value) -> bool {
        a == b
    }

    fn constant(&self, operand: &Value, like: &Value, raw: u64) -> bool {
        operand.ty == like.ty && is_constant(operand, self.facts, raw)
    }

    fn defined_by(&self, operand: &Value, head: &str) -> Vec<Vec<Value>> {
        self.definitions
            .get(&operand.id)
            .filter(|definition| head_of(definition) == head)
            .map(|definition| scalar_operands(definition).into_iter().cloned().collect())
            .into_iter()
            .collect()
    }
}

fn head_of(inst: &Inst) -> &'static str {
    ingest_scalar_inst(inst).map_or("", operator_name)
}

/// The first row of a tier that `inst` instantiates, in registry order, as the sweep sees it.
pub(crate) fn fire(
    inst: &Inst,
    facts: &HashMap<u32, ScalarFact>,
    definitions: &HashMap<u32, Inst>,
    wanted: fn(&Cond) -> bool,
) -> Option<RewriteOpportunity> {
    let head = head_of(inst);
    let operands: Vec<Value> = scalar_operands(inst).into_iter().cloned().collect();
    let site = Sweep { facts, definitions };
    RULES.iter().enumerate().find_map(|(index, rule)| {
        let Pat::Op(_, args) = rule.lhs else {
            return None;
        };
        if rule.head() != head || !wanted(&rule.when) {
            return None;
        }
        let bound = bind(&site, args, &operands)?;
        let value = |name: &str| {
            bound
                .iter()
                .find(|(known, _)| *known == name)
                .map(|(_, v)| v)
        };
        if let Cond::WidthMin(name, least) = rule.when {
            if scalar_width(&value(name)?.ty)? < least {
                return None;
            }
        }
        let replacement = match rule.rhs {
            Rhs::Class(name) => Replacement::Alias(value(name)?.clone()),
            Rhs::Bool(raw) => Replacement::Constant(raw),
            Rhs::Node(Pat::ConstLike(name, raw)) => {
                Replacement::Constant(mask_raw(raw, &value(name)?.ty)?)
            }
            Rhs::Node(Pat::Op(written, terms)) => Replacement::Emit(Emitted {
                operator: operator_named(written)?,
                result_ty: scalar_result(inst)?.ty.clone(),
                operands: terms
                    .iter()
                    .map(|term| match term {
                        Pat::Var(name) => Some(EmittedOperand::Bound(value(name)?.clone())),
                        Pat::ConstLike(_, raw) => Some(EmittedOperand::Constant(*raw)),
                        Pat::Op(..) => None,
                    })
                    .collect::<Option<_>>()?,
            }),
            _ => return None,
        };
        Some(RewriteOpportunity {
            rule: ScalarRewrite::Row(u16::try_from(index).ok()?),
            replacement,
        })
    })
}
