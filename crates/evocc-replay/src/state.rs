//! The partition of classes and the table of nodes during one replay.

use std::collections::HashSet;

use evocc_proof::{EvpNode, EvpProofRef, EvpRegion};

use crate::Reject;

/// The classes and nodes that the events of one region have built so far.
///
/// The seeds are the classes `c0` to `c(S-1)`. Node `nI` owns the fresh class `c(S+I)`.
/// A union keeps the smaller class number as its root.
pub struct State<'a> {
    region: &'a EvpRegion,
    parent: Vec<u32>,
    sorts: Vec<&'a str>,
    nodes: Vec<&'a EvpNode>,
}

impl<'a> State<'a> {
    pub(crate) fn new(region: &'a EvpRegion) -> Result<Self, Reject> {
        let mut values = HashSet::new();
        for (index, seed) in region.seeds.iter().enumerate() {
            if usize::try_from(seed.class) != Ok(index) || !values.insert(seed.value) {
                return Err(Reject("seed: not the next class, or a value repeats"));
            }
        }
        let count = u32::try_from(region.seeds.len()).map_err(|_| Reject("seed: too many"))?;
        Ok(Self {
            region,
            parent: (0..count).collect(),
            sorts: region.seeds.iter().map(|seed| seed.sort.as_str()).collect(),
            nodes: Vec::new(),
        })
    }

    /// The region that the certificate claims.
    pub fn region(&self) -> &'a EvpRegion {
        self.region
    }

    /// The root of `class`. A class that does not exist is its own root.
    pub fn find(&self, mut class: u32) -> u32 {
        while let Some(&parent) = self.parent.get(class as usize) {
            if parent == class {
                break;
            }
            class = parent;
        }
        class
    }

    pub fn class_exists(&self, class: u32) -> bool {
        (class as usize) < self.parent.len()
    }

    pub fn class_count(&self) -> usize {
        self.parent.len()
    }

    /// The sort of `class`, or the empty text when the class does not exist.
    pub fn sort(&self, class: u32) -> &'a str {
        self.sorts.get(class as usize).copied().unwrap_or("")
    }

    /// Every node inserted so far, in node order.
    pub fn nodes(&self) -> &[&'a EvpNode] {
        &self.nodes
    }

    pub fn node(&self, id: u32) -> Option<&'a EvpNode> {
        self.nodes
            .get(id as usize)
            .copied()
            .filter(|node| node.node == id)
    }

    pub(crate) fn push(&mut self, node: &'a EvpNode) {
        self.parent.push(node.owner);
        self.sorts.push(&node.sort);
        self.nodes.push(node);
    }

    pub(crate) fn union(&mut self, left: u32, right: u32) {
        if let Some(slot) = self.parent.get_mut(left.max(right) as usize) {
            *slot = left.min(right);
        }
    }

    /// The endpoints of a merge: two distinct roots of one sort, and the smaller as the result.
    pub(crate) fn validate_union(&self, lhs: u32, rhs: u32, result: u32) -> Result<(), Reject> {
        let roots = self.class_exists(lhs)
            && self.class_exists(rhs)
            && self.find(lhs) == lhs
            && self.find(rhs) == rhs;
        if !roots || lhs == rhs || self.sort(lhs) != self.sort(rhs) {
            return Err(Reject("merge: not two roots of one sort"));
        }
        if result != lhs.min(rhs) {
            return Err(Reject("merge: the result is not the smaller root"));
        }
        Ok(())
    }

    /// The node that a reference names, when its class is the endpoint of the merge.
    pub(crate) fn proof_node(
        &self,
        reference: EvpProofRef,
        endpoint: u32,
    ) -> Result<&'a EvpNode, Reject> {
        let EvpProofRef::Node(id) = reference else {
            return Err(Reject("merge: a node reference is required"));
        };
        let node = self.node(id).ok_or(Reject("merge: unknown node"))?;
        if self.find(node.owner) != endpoint {
            return Err(Reject("merge: the node is not in the endpoint class"));
        }
        Ok(node)
    }
}
