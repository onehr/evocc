//! The side conditions, builders and facts of the EvoIR registries.
//!
//! The generic replay matches the left side of a rule and the shape of its right side. What stays
//! here is what only EvoIR knows: the folds of Section 11.6, the known-bits facts of Section 8.10,
//! and the premises that a rewrite records about them.

use std::collections::BTreeSet;

use evocc_proof::{EvpNode, EvpRewrite};
use evocc_replay::{Found, Rhs, State};

use crate::facts::{Comparison, Fact};
use crate::registry::Registry;
use crate::replay::{attribute_value, bits_width, guard_operation, mask, signed, EvoIr};

const LEFT: usize = 0;
const RIGHT: usize = 1;

impl EvoIr<'_> {
    /// Decide the side condition of a rewrite that matched its rule.
    ///
    /// Section 11.3: the facts a rewrite relied on are recomputed from the region's nodes, with the
    /// partition as it stands before this union, and the side condition is decided from those and
    /// not from what the certificate claimed.
    pub(crate) fn check(&self, state: &State<'_>, found: &Found<'_>) -> Result<(), ()> {
        let facts = self.class_facts(state)?;
        confirm_premises(state, &facts, found.rewrite)?;
        // A rule whose side condition reads a class records what it read, and any other rule
        // records nothing.
        let reads_facts = matches!(
            found.rule.when,
            "fully_known" | "covers(?m,?x)" | "known_zero(?z)"
        );
        if reads_facts == found.rewrite.premises.is_empty() {
            return Err(());
        }
        match found.rule.when {
            "true" => match found.rule.rhs {
                Rhs::Built(builder) => boolean(found, builder),
                _ => Ok(()),
            },
            "all_const" => fold(state, found),
            "fully_known" => self.known(state, found, &facts),
            "covers(?m,?x)" => covering(state, found, &facts),
            "known_zero(?z)" => cleared(state, found, &facts),
            "width_min(?x,2)" => (bits_width(&found.lhs.sort).ok_or(())? >= 2)
                .then_some(())
                .ok_or(()),
            _ => Err(()),
        }
    }

    /// The Section 8.10 fact of every class, from this region's nodes alone.
    ///
    /// A class's fact is the meet of the transfers of the nodes it owns and, for a seed class, of
    /// the fact that Section 8.10's function-wide fixed point gives the block argument it names.
    /// The loop runs to a fixed point because a union can sharpen a child's fact after the node
    /// that reads it was inserted, and facts only ever move down.
    pub(crate) fn class_facts(&self, state: &State<'_>) -> Result<Vec<Fact>, ()> {
        let mut facts = (0..state.class_count())
            .map(|class| {
                let class = u32::try_from(class).map_err(|_| ())?;
                bits_width(state.sort(class)).map(Fact::top).ok_or(())
            })
            .collect::<Result<Vec<_>, ()>>()?;
        // Section 8.10 "Facts of seeds": a seed of origin `input` starts at the fact this
        // checker's own fixed point gives its block argument, not at top, so a premise naming a
        // seed class is confirmed against something the checker derived.
        let region = state.region();
        for (index, seed) in region.seeds.iter().enumerate() {
            let width = bits_width(&seed.sort).ok_or(())?;
            let start = self
                .seed_facts
                .of_value(&region.id.function, seed.value)
                .filter(|fact| fact.width() == width)
                .unwrap_or_else(|| Fact::top(width));
            let root = state.find(u32::try_from(index).map_err(|_| ())?) as usize;
            let merged = facts.get(root).copied().ok_or(())?.meet(start).ok_or(())?;
            facts[root] = merged;
        }
        loop {
            let mut changed = false;
            for node in state.nodes() {
                let transferred = self.node_fact(state, node, &facts)?;
                let root = state.find(node.owner) as usize;
                let merged = facts
                    .get(root)
                    .copied()
                    .ok_or(())?
                    .meet(transferred)
                    .ok_or(())?;
                if merged != facts[root] {
                    facts[root] = merged;
                    changed = true;
                }
            }
            if !changed {
                return Ok(facts);
            }
        }
    }

    /// One row of the Section 8.10 transfer table, applied to one node.
    fn node_fact(&self, state: &State<'_>, node: &EvpNode, facts: &[Fact]) -> Result<Fact, ()> {
        let width = bits_width(&node.sort).ok_or(())?;
        let child = |index: usize| -> Result<Fact, ()> {
            let class = state.find(*node.children.get(index).ok_or(())?);
            facts.get(class as usize).copied().ok_or(())
        };
        if let Some(comparison) = Comparison::from_operation(&node.operation) {
            return Ok(child(LEFT)?.compare(child(RIGHT)?, comparison));
        }
        if guard_operation(&node.operation) {
            if self.registry != Registry::Guards {
                return Err(());
            }
            let other = if node.children.len() == 1 {
                None
            } else {
                Some(child(RIGHT)?)
            };
            return child(LEFT)?.guard(&node.operation, other).ok_or(());
        }
        Ok(match node.operation.as_str() {
            "const" => Fact::constant(width, attribute_value(node)?),
            "and" => child(LEFT)?.and(child(RIGHT)?),
            "or" => child(LEFT)?.or(child(RIGHT)?),
            "xor" => child(LEFT)?.xor(child(RIGHT)?),
            "add" => child(LEFT)?.add(child(RIGHT)?),
            "sub" => child(LEFT)?.sub(child(RIGHT)?),
            "mul" => child(LEFT)?.mul(child(RIGHT)?),
            // The rows Section 8.10 gained at revision 1.9.43. They are here because the
            // checker's copy of the table is what makes a premise verifiable.
            "shl" => child(LEFT)?.shl(child(RIGHT)?),
            "lshr" => child(LEFT)?.lshr(child(RIGHT)?),
            "ashr" => child(LEFT)?.ashr(child(RIGHT)?),
            "zext" => child(LEFT)?.zext(width),
            "sext" => child(LEFT)?.sext(width),
            "trunc" => child(LEFT)?.trunc(width),
            _ => return Err(()),
        })
    }

    /// `fully_known`: the matched node's own class has every bit known, and the right side is the
    /// `const` that `known_const` builds from it. A guard registry folds to true only.
    fn known(&self, state: &State<'_>, found: &Found<'_>, facts: &[Fact]) -> Result<(), ()> {
        let matched = state.find(found.lhs.owner);
        let fact = fact_of(state, facts, matched)?;
        if !fact.is_fully_known() || (self.registry == Registry::Guards && fact.raw() != 1) {
            return Err(());
        }
        // Section 11.6 orders the premises: `fully_known` reads the matched node's class and
        // nothing else.
        let [premise] = found.rewrite.premises.as_slice() else {
            return Err(());
        };
        if state.find(premise.class) != matched {
            return Err(());
        }
        validate_const(found.rhs.ok_or(())?, &found.lhs.sort, fact.raw())
    }
}

/// Section 11.3 "Premises": refuse unless every bit the premise claims is known to the checker
/// with the same value.
fn confirm_premises(state: &State<'_>, facts: &[Fact], rewrite: &EvpRewrite) -> Result<(), ()> {
    for premise in &rewrite.premises {
        if !state.class_exists(premise.class) {
            return Err(());
        }
        let recomputed = fact_of(state, facts, premise.class)?;
        let width = recomputed.width();
        let claimed = Fact::from_premise(width, premise.mask, premise.value).ok_or(())?;
        // The wire form carries the class's width rounded up to a whole hexadecimal digit; a
        // premise counted for another width is a claim about another value.
        if premise.digits != usize::from(width.div_ceil(4)) || !recomputed.is_at_or_below(claimed) {
            return Err(());
        }
    }
    Ok(())
}

/// The class that the certificate binds to a variable of the rule.
fn class(found: &Found<'_>, variable: &str) -> Result<u32, ()> {
    found.class(variable).map_err(|_| ())
}

/// The recomputed fact of a class.
fn fact_of(state: &State<'_>, facts: &[Fact], class: u32) -> Result<Fact, ()> {
    facts.get(state.find(class) as usize).copied().ok_or(())
}

/// `covers(?m, ?x)`: every bit not known zero in `?x` is known one in `?m`.
fn covering(state: &State<'_>, found: &Found<'_>, facts: &[Fact]) -> Result<(), ()> {
    let (mask, value) = (class(found, "m")?, class(found, "x")?);
    if !fact_of(state, facts, mask)?.covers(fact_of(state, facts, value)?) {
        return Err(());
    }
    let [first, second] = found.rewrite.premises.as_slice() else {
        return Err(());
    };
    if state.find(first.class) != mask || state.find(second.class) != value {
        return Err(());
    }
    Ok(())
}

/// `known_zero(?z)`: `xor` against an operand every bit of which is known zero.
fn cleared(state: &State<'_>, found: &Found<'_>, facts: &[Fact]) -> Result<(), ()> {
    let cleared = class(found, "z")?;
    if !fact_of(state, facts, cleared)?.is_known_zero() {
        return Err(());
    }
    let [premise] = found.rewrite.premises.as_slice() else {
        return Err(());
    };
    if state.find(premise.class) != cleared {
        return Err(());
    }
    Ok(())
}

/// `bool(K)`: a `const.bits<1> K`.
fn boolean(found: &Found<'_>, builder: &str) -> Result<(), ()> {
    let value = match builder {
        "bool(1)" => 1,
        "bool(0)" => 0,
        _ => return Err(()),
    };
    validate_const(found.rhs.ok_or(())?, "bits<1>", value)
}

#[derive(Clone, Copy)]
enum Fold {
    Add,
    Sub,
    Mul,
    And,
    Or,
    Xor,
    Eq,
    Ne,
    SLt,
    SLe,
    ULt,
    ULe,
}

/// The operation of a `fold.*` builder, such as `fold.add(?a,?b)`.
fn fold_kind(builder: &str) -> Option<Fold> {
    Some(match builder.strip_prefix("fold.")?.split('(').next()? {
        "add" => Fold::Add,
        "sub" => Fold::Sub,
        "mul" => Fold::Mul,
        "and" => Fold::And,
        "or" => Fold::Or,
        "xor" => Fold::Xor,
        "icmp.eq" => Fold::Eq,
        "icmp.ne" => Fold::Ne,
        "icmp.slt" => Fold::SLt,
        "icmp.sle" => Fold::SLe,
        "icmp.ult" => Fold::ULt,
        "icmp.ule" => Fold::ULe,
        _ => return None,
    })
}

/// `all_const` with a `fold.*` builder: the checker recomputes the constant itself.
fn fold(state: &State<'_>, found: &Found<'_>) -> Result<(), ()> {
    let Rhs::Built(builder) = found.rule.rhs else {
        return Err(());
    };
    let kind = fold_kind(builder).ok_or(())?;
    let lhs = found.lhs;
    let (left, right) = (class(found, "a")?, class(found, "b")?);
    let comparison = lhs.operation.starts_with("icmp.");
    let operand_sort = if comparison {
        state.sort(left)
    } else {
        lhs.sort.as_str()
    };
    let width = bits_width(operand_sort).ok_or(())?;
    let left = class_constant(state, left, operand_sort)?;
    let right = class_constant(state, right, operand_sort)?;
    let mask = mask(width);
    let result = match kind {
        Fold::Add => left.wrapping_add(right) & mask,
        Fold::Sub => left.wrapping_sub(right) & mask,
        Fold::Mul => left.wrapping_mul(right) & mask,
        Fold::And => left & right,
        Fold::Or => left | right,
        Fold::Xor => left ^ right,
        Fold::Eq => u64::from(left == right),
        Fold::Ne => u64::from(left != right),
        Fold::ULt => u64::from(left < right),
        Fold::ULe => u64::from(left <= right),
        Fold::SLt => u64::from(signed(left, width) < signed(right, width)),
        Fold::SLe => u64::from(signed(left, width) <= signed(right, width)),
    };
    let result_sort = if comparison {
        "bits<1>"
    } else {
        lhs.sort.as_str()
    };
    validate_const(found.rhs.ok_or(())?, result_sort, result)
}

/// The one constant payload of a class, whatever the node that carries it. A class with two
/// distinct payloads is invalid and is not a choice for the checker.
fn class_constant(state: &State<'_>, class: u32, sort: &str) -> Result<u64, ()> {
    let root = state.find(class);
    let mut values = BTreeSet::new();
    for node in state.nodes() {
        if state.find(node.owner) == root && node.operation == "const" && node.sort == sort {
            values.insert(attribute_value(node)?);
        }
    }
    if values.len() == 1 {
        Ok(*values.first().ok_or(())?)
    } else {
        Err(())
    }
}

fn validate_const(node: &EvpNode, sort: &str, value: u64) -> Result<(), ()> {
    if node.operation != "const"
        || node.sort != sort
        || !node.children.is_empty()
        || attribute_value(node)? != value
    {
        return Err(());
    }
    Ok(())
}
