//! The structural check of the extraction map, and the replacement it yields.

use std::collections::{HashMap, HashSet};

use evocc_proof::{EvpExtractionChoice, EvpNode, EvpNodeSource, EvpRegionId};

use crate::replay::Replay;
use crate::{Language, Reject};

/// What a checked region puts in the place of its root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    pub id: EvpRegionId,
    pub root_value: u32,
    /// The final class of the original root.
    pub root_class: u32,
    /// One selection for each final class that the replacement uses, children first.
    pub selections: Vec<Selection>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub class: u32,
    pub choice: Choice,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// The seed with this index. It emits nothing.
    Seed(u32),
    /// The witness with this index, which is not the root. It stays where it is and emits nothing.
    Reuse(u32),
    /// A node to emit. Its children are final classes.
    Fresh(EvpNode),
}

impl<L: Language> Replay<'_, '_, L> {
    /// Check the extraction against the final partition. The crate does not judge cost.
    pub(crate) fn finish(self) -> Result<Replacement, Reject> {
        let state = &self.state;
        let region = state.region();
        if self.inserted != self.before.nodes.len() {
            return Err(Reject("extraction: a witness has no before node"));
        }
        // Every derived node is used, and a rewrite only marks derived nodes.
        let derived = state
            .nodes()
            .iter()
            .filter(|n| n.source == EvpNodeSource::Derived);
        if derived.count() != self.used.len() {
            return Err(Reject("extraction: a derived node is unused"));
        }
        let root_node = u32::try_from(self.before.root).unwrap_or(u32::MAX);
        let mut selections = Vec::new();
        let mut choices = HashMap::new();
        // A child must have an earlier entry. The sum is the topological rule as a number, and
        // nothing reads it.
        let mut costs = HashMap::new();
        for extraction in &region.extractions {
            if !state.class_exists(extraction.class) {
                return Err(Reject("extraction: the class does not exist"));
            }
            let class = state.find(extraction.class);
            if class != extraction.class || choices.contains_key(&class) {
                return Err(Reject("extraction: the class is not final or repeats"));
            }
            let (choice, cost) = match extraction.choice {
                EvpExtractionChoice::Seed(index) => {
                    let seed = region
                        .seeds
                        .get(index as usize)
                        .ok_or(Reject("extraction: unknown seed"))?;
                    if state.find(seed.class) != class {
                        return Err(Reject("extraction: the seed is not in the class"));
                    }
                    (Choice::Seed(index), 0_usize)
                }
                EvpExtractionChoice::Node(id) => {
                    let node = state.node(id).ok_or(Reject("extraction: unknown node"))?;
                    if state.find(node.owner) != class {
                        return Err(Reject("extraction: the node is not in the class"));
                    }
                    if node.source == EvpNodeSource::Before && node.node != root_node {
                        (Choice::Reuse(node.node), 0)
                    } else {
                        let mut cost = usize::from(node.operation != "const");
                        for child in &node.children {
                            let earlier = costs
                                .get(&state.find(*child))
                                .ok_or(Reject("extraction: a child has no earlier entry"))?;
                            cost = cost
                                .checked_add(*earlier)
                                .ok_or(Reject("extraction: too large"))?;
                        }
                        let mut fresh = node.clone();
                        fresh.children = node
                            .children
                            .iter()
                            .map(|child| state.find(*child))
                            .collect();
                        (Choice::Fresh(fresh), cost)
                    }
                }
            };
            choices.insert(class, selections.len());
            costs.insert(class, cost);
            selections.push(Selection { class, choice });
        }

        if !state.class_exists(region.root_class) {
            return Err(Reject("extraction: the root class does not exist"));
        }
        let root_class = state.find(region.root_class);
        if root_class != region.root_class || !choices.contains_key(&root_class) {
            return Err(Reject("extraction: the root class is not a final entry"));
        }
        let original = state
            .node(root_node)
            .ok_or(Reject("extraction: the root has no node"))?;
        if state.find(original.owner) != root_class {
            return Err(Reject("extraction: the root class does not own the root"));
        }
        // The entries reachable from the root are all the entries.
        let mut pending = vec![root_class];
        let mut reached = HashSet::new();
        while let Some(class) = pending.pop() {
            if !reached.insert(class) {
                continue;
            }
            let entry = choices
                .get(&class)
                .ok_or(Reject("extraction: a selected child has no entry"))?;
            if let Choice::Fresh(node) = &selections[*entry].choice {
                pending.extend(node.children.iter().map(|child| state.find(*child)));
            }
        }
        if reached.len() != selections.len() {
            return Err(Reject("extraction: an entry the root does not reach"));
        }
        // A region must change something.
        if let Choice::Fresh(node) = &selections[choices[&root_class]].choice {
            if node.node == root_node {
                return Err(Reject("extraction: the root keeps its own node"));
            }
        }
        Ok(Replacement {
            id: region.id.clone(),
            root_value: region.root_value,
            root_class,
            selections,
        })
    }
}
