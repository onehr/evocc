//! The replay of the events of one region, and the claim bookkeeping over regions.

use std::collections::HashSet;

use evocc_proof::{
    EvpCongruence, EvpEffectClass, EvpEvent, EvpNode, EvpNodeSource, EvpProofRef, EvpRegion,
    EvpRewrite,
};

use crate::{Before, Language, Manifest, Reject, Replacement, State};

/// Replay the regions of a certificate against the regions that the language derived.
///
/// The claimed regions must be a duplicate-free subsequence of `eligible`, and each must carry the
/// manifests that the language derived. A region that the certificate omits makes no claim.
pub fn replay_regions<L: Language>(
    language: &L,
    eligible: &[Manifest],
    claimed: &[EvpRegion],
) -> Result<Vec<Replacement>, Reject> {
    let mut replacements = Vec::new();
    let mut previous = None;
    for region in claimed {
        let index = eligible
            .iter()
            .position(|manifest| manifest.id == region.id)
            .ok_or(Reject("claim: the region is not eligible"))?;
        if previous.is_some_and(|previous| index <= previous) {
            return Err(Reject("claim: not a duplicate-free subsequence"));
        }
        previous = Some(index);
        let manifest = &eligible[index];
        if region.root_value != manifest.root_value
            || region.witnesses != manifest.witnesses
            || region.seeds != manifest.seeds
        {
            return Err(Reject("claim: the manifests differ from the derived ones"));
        }
        replacements.push(Replay::run(language, region, manifest)?);
    }
    Ok(replacements)
}

pub(crate) struct Replay<'a, 'l, L: Language> {
    pub(crate) language: &'l L,
    pub(crate) state: State<'a>,
    pub(crate) before: Before,
    /// How many `before` nodes the events inserted so far.
    pub(crate) inserted: usize,
    derived_started: bool,
    /// The derived nodes that a rewrite names, directly or through the class of an operand.
    pub(crate) used: HashSet<u32>,
}

impl<'a, 'l, L: Language> Replay<'a, 'l, L> {
    fn run(
        language: &'l L,
        region: &'a EvpRegion,
        manifest: &Manifest,
    ) -> Result<Replacement, Reject> {
        let before = language.before(manifest)?;
        if before.nodes.len() != manifest.witnesses.len() || before.root >= before.nodes.len() {
            return Err(Reject("claim: wrong number of witness nodes"));
        }
        let mut replay = Self {
            language,
            state: State::new(region)?,
            before,
            inserted: 0,
            derived_started: false,
            used: HashSet::new(),
        };
        for event in &region.events {
            match event {
                EvpEvent::Node(node) => replay.insert(node)?,
                EvpEvent::Rewrite(rewrite) => replay.rewrite(rewrite)?,
                EvpEvent::Congruence(congruence) => replay.congruence(congruence)?,
                // A marker orders events. It changes no class.
                EvpEvent::Epoch(_) => {}
            }
        }
        replay.finish()
    }

    fn insert(&mut self, node: &'a EvpNode) -> Result<(), Reject> {
        let id = u32::try_from(self.state.nodes().len()).unwrap_or(u32::MAX);
        let owner = u32::try_from(self.state.class_count()).unwrap_or(u32::MAX);
        if node.node != id || node.owner != owner || node.effect != EvpEffectClass::Pure {
            return Err(Reject("node: not the next id and class, or not pure"));
        }
        if !node
            .children
            .iter()
            .all(|class| self.state.class_exists(*class))
        {
            return Err(Reject("node: a child is not a class"));
        }
        self.language.node(&self.state, node)?;
        match node.source {
            EvpNodeSource::Before => {
                if self.derived_started || self.before.nodes.get(self.inserted) != Some(node) {
                    return Err(Reject("node: a before node is not the next witness"));
                }
                self.inserted += 1;
            }
            EvpNodeSource::Derived => self.derived_started = true,
        }
        self.state.push(node);
        Ok(())
    }

    fn rewrite(&mut self, rewrite: &'a EvpRewrite) -> Result<(), Reject> {
        let language = self.language;
        let state = &self.state;
        state.validate_union(rewrite.lhs_pre, rewrite.rhs_pre, rewrite.result)?;
        let lhs = state.proof_node(rewrite.lhs, rewrite.lhs_pre)?;
        let rhs = match rewrite.rhs {
            EvpProofRef::Node(_) => Some(state.proof_node(rewrite.rhs, rewrite.rhs_pre)?),
            EvpProofRef::Class(class) => {
                if !state.class_exists(class) || state.find(class) != rewrite.rhs_pre {
                    return Err(Reject("merge: the right class is not the right endpoint"));
                }
                None
            }
        };
        let rule = language
            .rule(&rewrite.rule)
            .ok_or(Reject("rule: the registry has no such rule"))?;
        let found = rule.instantiate(state, rewrite, lhs, rhs)?;
        language.semantic(state, &found)?;
        if let Some(node) = rhs.filter(|node| node.source == EvpNodeSource::Derived) {
            mark_used(&mut self.used, state, node);
        }
        self.state.union(rewrite.lhs_pre, rewrite.rhs_pre);
        language.merged(&self.state)
    }

    fn congruence(&mut self, congruence: &EvpCongruence) -> Result<(), Reject> {
        let state = &self.state;
        state.validate_union(congruence.lhs_pre, congruence.rhs_pre, congruence.result)?;
        let left = state
            .node(congruence.lhs_node)
            .ok_or(Reject("congruence: unknown node"))?;
        let right = state
            .node(congruence.rhs_node)
            .ok_or(Reject("congruence: unknown node"))?;
        if state.find(left.owner) != congruence.lhs_pre
            || state.find(right.owner) != congruence.rhs_pre
        {
            return Err(Reject("congruence: a node is not in its endpoint class"));
        }
        if left.operation != right.operation
            || left.sort != right.sort
            || left.effect != right.effect
            || left.attributes != right.attributes
            || left.children.len() != right.children.len()
        {
            return Err(Reject("congruence: the nodes differ in shape"));
        }
        if left
            .children
            .iter()
            .zip(&right.children)
            .any(|(l, r)| state.find(*l) != state.find(*r))
        {
            return Err(Reject("congruence: a child pair is not in one class"));
        }
        self.state.union(congruence.lhs_pre, congruence.rhs_pre);
        self.language.merged(&self.state)
    }
}

/// A derived node is used when a rewrite names it. Every derived node in the class of one of its
/// children is then used too, through the partition before the rewrite's union.
fn mark_used(used: &mut HashSet<u32>, state: &State<'_>, derived: &EvpNode) {
    let mut pending = vec![derived];
    while let Some(node) = pending.pop() {
        if !used.insert(node.node) {
            continue;
        }
        for child in &node.children {
            let root = state.find(*child);
            for candidate in state.nodes() {
                if candidate.source == EvpNodeSource::Derived
                    && state.find(candidate.owner) == root
                    && !used.contains(&candidate.node)
                {
                    pending.push(candidate);
                }
            }
        }
    }
}
