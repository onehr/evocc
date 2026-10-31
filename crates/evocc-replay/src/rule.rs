//! Rules as data: patterns over classes, a right side and a side condition.

use std::collections::BTreeSet;

use evocc_proof::{EvpNode, EvpNodeSource, EvpProofRef, EvpRewrite};

use crate::{Reject, State};

/// A pattern. A variable stands for the class that the certificate binds to its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pat {
    /// `?x`
    Var(&'static str),
    /// `const_like(?x,K)`: a constant of the sort of `?x` with the value `K`.
    ConstLike(&'static str, u64),
    /// `op(p1,...)`: a node of the operator whose children match.
    Op(&'static str, &'static [Pat]),
}

/// The right side of a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rhs {
    /// `?x`: the rewrite names the class that `x` binds.
    Class(&'static str),
    /// A node that the checker rebuilds from the pattern: `const_like(?x,K)`, or an operator
    /// on variables and constants. The certificate supplies it as a derived node.
    Node(Pat),
    /// A node that the language checks, such as a folded constant. The text is the name of
    /// the builder in the registry.
    Built(&'static str),
}

/// A rewrite rule of a registry: `lhs => rhs when <condition>`.
///
/// The crate matches `lhs` and `rhs`. The language decides `when`, in [`Language::semantic`](crate::Language::semantic).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub name: &'static str,
    pub lhs: Pat,
    pub rhs: Rhs,
    pub when: &'static str,
}

impl Rule {
    #[rustfmt::skip]
    pub const fn new(name: &'static str, lhs: Pat, rhs: Rhs, when: &'static str) -> Self {
        Self { name, lhs, rhs, when }
    }
}

impl Pat {
    fn variables(&self, into: &mut BTreeSet<&'static str>) {
        match self {
            Pat::Var(variable) => {
                into.insert(variable);
            }
            Pat::ConstLike(..) => {}
            Pat::Op(_, patterns) => patterns.iter().for_each(|pattern| pattern.variables(into)),
        }
    }
}

/// The value of a constant. A constant is a `const` node with no child and the one attribute `value`.
pub fn constant(node: &EvpNode) -> Option<u64> {
    let [(name, value)] = node.attributes.as_slice() else {
        return None;
    };
    (name == "value" && node.operation == "const" && node.children.is_empty()).then_some(*value)
}

/// A rewrite that matches a rule under the substitution that the certificate records.
pub struct Found<'a> {
    pub rule: &'a Rule,
    pub rewrite: &'a EvpRewrite,
    /// The node that the left side matched.
    pub lhs: &'a EvpNode,
    /// The node of the right side. It is `None` when the rule's right side is a class.
    pub rhs: Option<&'a EvpNode>,
    bound: Vec<(&'a str, u32)>,
}

impl Found<'_> {
    /// The root class that the certificate binds to `variable`.
    pub fn class(&self, variable: &str) -> Result<u32, Reject> {
        self.bound
            .iter()
            .find(|(name, _)| *name == variable)
            .map(|(_, class)| *class)
            .ok_or(Reject("rule: the pattern names an unbound variable"))
    }

    /// Do the children of `node` match the patterns? On a left side, `const_like` and a nested
    /// operator match nodes of the module as it entered, never a node that a rewrite derived.
    fn operands(
        &self,
        state: &State<'_>,
        (operator, patterns): (&str, &[Pat]),
        node: &EvpNode,
        entered: bool,
    ) -> Result<bool, Reject> {
        if node.operation != operator || node.children.len() != patterns.len() {
            return Ok(false);
        }
        for (pattern, child) in patterns.iter().zip(&node.children) {
            let fits = match pattern {
                Pat::Var(variable) => state.find(*child) == self.class(variable)?,
                Pat::ConstLike(variable, value) => {
                    let sort = state.sort(self.class(variable)?);
                    has_constant(state, *child, sort, *value, entered)
                }
                Pat::Op(operator, patterns) => {
                    entered && self.nested(state, (operator, patterns), *child)?
                }
            };
            if !fits {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn nested(&self, state: &State<'_>, op: (&str, &[Pat]), class: u32) -> Result<bool, Reject> {
        let root = state.find(class);
        for node in state.nodes() {
            if node.source == EvpNodeSource::Before
                && state.find(node.owner) == root
                && self.operands(state, op, node, true)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn has_constant(state: &State<'_>, class: u32, sort: &str, value: u64, before_only: bool) -> bool {
    let root = state.find(class);
    state.nodes().iter().any(|node| {
        state.find(node.owner) == root
            && node.sort == sort
            && (!before_only || node.source == EvpNodeSource::Before)
            && constant(node) == Some(value)
    })
}

impl Rule {
    /// Match the recorded rewrite against this rule.
    ///
    /// The bindings must name exactly the variables of the left side, in ascending order. The left
    /// node must match the left side under them. The right side must be what the rule builds.
    pub(crate) fn instantiate<'a>(
        &'a self,
        state: &State<'_>,
        rewrite: &'a EvpRewrite,
        lhs: &'a EvpNode,
        rhs: Option<&'a EvpNode>,
    ) -> Result<Found<'a>, Reject> {
        let mut bound: Vec<(&str, u32)> = Vec::new();
        for (name, class) in &rewrite.bindings {
            if bound.last().is_some_and(|(last, _)| *last >= name.as_str()) {
                return Err(Reject("rule: the bindings are not strictly ascending"));
            }
            if !state.class_exists(*class) {
                return Err(Reject("rule: a binding names a class that does not exist"));
            }
            bound.push((name, state.find(*class)));
        }
        let mut variables = BTreeSet::new();
        self.lhs.variables(&mut variables);
        if bound.len() != variables.len()
            || bound.iter().any(|(name, _)| !variables.contains(*name))
        {
            return Err(Reject("rule: the bindings are not the pattern variables"));
        }
        let found = Found {
            rule: self,
            rewrite,
            lhs,
            rhs,
            bound,
        };
        let Pat::Op(operator, patterns) = &self.lhs else {
            return Err(Reject("rule: the left side is not an operator"));
        };
        if !found.operands(state, (operator, patterns), lhs, true)? {
            return Err(Reject("rule: the node does not match the left side"));
        }
        match &self.rhs {
            Rhs::Class(variable) => {
                if rhs.is_some() || rewrite.rhs != EvpProofRef::Class(found.class(variable)?) {
                    return Err(Reject("rule: the right side is not the bound class"));
                }
            }
            Rhs::Node(pattern) => {
                let node = rhs.ok_or(Reject("rule: the right side needs a node"))?;
                let built = match pattern {
                    Pat::ConstLike(variable, value) => {
                        constant(node) == Some(*value)
                            && node.sort == state.sort(found.class(variable)?)
                    }
                    Pat::Op(operator, patterns) => {
                        node.source == EvpNodeSource::Derived
                            && node.attributes.is_empty()
                            && found.operands(state, (operator, patterns), node, false)?
                    }
                    Pat::Var(_) => false,
                };
                if !built {
                    return Err(Reject("rule: the node is not what the right side builds"));
                }
            }
            Rhs::Built(_) => {
                rhs.ok_or(Reject("rule: the right side needs a node"))?;
            }
        }
        Ok(found)
    }
}
