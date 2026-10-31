//! Generic replay of EVP1 rewrite certificates.
//!
//! A producer claims that it replaced the root of a region of a module by another value.
//! This crate checks the claim without trusting the producer. A language implements [`Language`]
//! for what differs between languages, derives a [`Manifest`] for each region that a certificate
//! can claim, and calls [`replay_regions`]. The crate does the rest:
//!
//! - It rebuilds the partition of classes from the recorded events.
//! - It checks each recorded merge: two roots of one sort, and the smaller as the result.
//! - It matches each rewrite against a [`Rule`], under the substitution that the certificate records.
//! - It checks each congruence: one operator, sort, effect and attribute list, and children in one class.
//! - It checks that the claimed regions are a duplicate-free subsequence of the derived regions.
//! - It checks the extraction map: topological order, one entry for each final class, and the
//!   closure from the root equal to the entries.
//!
//! The call returns one [`Replacement`] for each claimed region, or the first [`Reject`]. The
//! language reassembles its module from the replacements and compares the result with the module
//! that the producer claims. This crate does not do that step.
//!
//! The registry belongs to the language. A certificate names a rule and cannot define one.
//! A rule that the language does not hold is rejected, whatever the certificate records.
//!
//! `evocc-proofcheck` is the first language: the EvoIR checker.
//! [`tests/toy_language.rs`](https://github.com/onehr/evocc/blob/main/crates/evocc-replay/tests/toy_language.rs)
//! is the second, a language of natural-number expressions with a side condition, a builder and a
//! congruence. It holds a negative test for each way that a certificate can lie.
//!
//! # Limits
//!
//! - The crate depends on `evocc-proof` and nothing else. `evocc_proof::parse_evp1` admits the
//!   EvoIR operator table only, so another language builds its `EvpRegion` values itself.
//! - A constant is a `const` node with no child and the one attribute `value`.
//! - A nested pattern and `const_like` on a left side match nodes of the module as it entered,
//!   never a derived node.
//! - The crate does not judge cost. It checks that the root changes.
//! - A [`Reject`] names the first failed check, not the party at fault.

mod extract;
mod replay;
mod rule;
mod state;

use std::fmt;

use evocc_proof::{EvpNode, EvpRegionId, EvpSeed};

pub use extract::{Choice, Replacement, Selection};
pub use replay::replay_regions;
pub use rule::{constant, Found, Pat, Rhs, Rule};
pub use state::State;

/// The check that failed, in a few words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reject(pub &'static str);

impl fmt::Display for Reject {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl From<()> for Reject {
    fn from((): ()) -> Self {
        Reject("the language refused the claim")
    }
}

/// A region that a certificate may claim, as the language derived it from the module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub id: EvpRegionId,
    pub root_value: u32,
    pub witnesses: Vec<EvpRegionId>,
    pub seeds: Vec<EvpSeed>,
}

/// The nodes that the witnesses of a region define.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Before {
    /// One node for each witness, in witness order.
    pub nodes: Vec<EvpNode>,
    /// The index of the node that the region replaces.
    pub root: usize,
}

/// What a language supplies to the replay.
///
/// An implementation holds the module and the registry. It reads the certificate only through
/// the arguments of these methods.
pub trait Language {
    /// Derive the nodes of the witnesses of `manifest` from the module.
    ///
    /// Node `i` is `n<i>` and owns the class `c<S+i>`, where `S` is the number of seeds. The
    /// certificate has to repeat these nodes, with `source=before`, before any derived node.
    fn before(&self, manifest: &Manifest) -> Result<Before, Reject>;

    /// Reject a node whose operator, arity, sort or attributes the language does not define.
    ///
    /// The class of each child exists.
    fn node(&self, state: &State<'_>, node: &EvpNode) -> Result<(), Reject>;

    /// The rule that the registry holds under `name`. A certificate cannot add one.
    fn rule(&self, name: &str) -> Option<&Rule>;

    /// Decide the side condition of a rewrite that matched its rule, and check what the pattern
    /// leaves open: the premises, and the node of a [`Rhs::Built`].
    fn semantic(&self, state: &State<'_>, found: &Found<'_>) -> Result<(), Reject>;

    /// Called after each union, whether a rewrite or a congruence made it. A language with an
    /// analysis checks it here. The default accepts.
    fn merged(&self, state: &State<'_>) -> Result<(), Reject> {
        let _ = state;
        Ok(())
    }
}
