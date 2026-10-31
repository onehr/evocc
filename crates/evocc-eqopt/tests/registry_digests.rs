//! Every reviewed registry digest, reproduced from the specification text.
//!
//! Section 11.6 "Registries and revisions": a registry is admissible only when the
//! specification prints its rule block and digest. The digest is the SHA-256 of the blocks of its
//! family up to it, concatenated, and Section 11.3 "Digests" fixes the bytes -- the first rule id
//! through the newline after the last rule. A digest copied into the producer by hand is a digest
//! nobody recomputed, so this recomputes every printed digest from the blocks and compares the
//! five reviewed ones to the values pinned below. Replay tests separately bind the producer and
//! checker to these registry identities.
//!
//! It also reads the producer's rule table back as registry text. `tools/registry_to_rust.py`
//! writes that table, and this is a second reader of the same text.

use evocc_eqopt::registry::{Cond, Pat, Rhs, Rule, REGISTRIES, RULES};
use evocc_eqopt::{shipped_policies, RegistryCeiling};
use evocc_proof::sha256_hex;

/// The digests as Section 11.6 prints them.
const PRINTED: [(&str, &str); 5] = [
    (
        "p0.scalar.v1",
        "ebdf519184f7dd3eae0daea8b54342692ec98493e04bf506c6a1e963ed8648f9",
    ),
    (
        "p0.scalar.v2",
        "c1691808ebe55a3b2520a0456345e7c38a23fa2732e0827393dcf12523024bce",
    ),
    (
        "p0.scalar.v3",
        "aca1f15b47e602ce18c593e06d77008862947c7c7252a9f76bb823c71f53fb15",
    ),
    (
        "p0.scalar.v4",
        "1a5391603386e18e18bfb1b2fc61985c9eb252c6e65bcb3259104bd49b2a9d74",
    ),
    (
        "g0.ub.v1",
        "c49a0caac284fe276cf1605b312f45a8ddb5378b61dc0aaf352e03a41d21cc84",
    ),
];

/// A registry as the specification prints it: its name, the rules its block prints and the
/// digest stated beside the block.
struct Printed {
    name: String,
    block: String,
    digest: String,
}

fn printed() -> Vec<Printed> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../spec/evoir.md");
    let specification = std::fs::read_to_string(path)
        .expect("the specification is the sole authority and is present");
    specification
        .split("**Reviewed registry `")
        .skip(1)
        .map(|tail| {
            let (name, rest) = tail
                .split_once('`')
                .expect("a registry heading names its registry");
            let (head, body) = rest
                .split_once("```text\n")
                .expect("a printed registry is followed by a fenced text block");
            let (block, _) = body
                .split_once("```")
                .expect("a fenced block is closed by a fence");
            let digests: Vec<&str> = head
                .split('`')
                .filter(|part| part.len() == 64 && part.bytes().all(|b| b.is_ascii_hexdigit()))
                .collect();
            assert_eq!(
                digests.len(),
                1,
                "{name} states one digest beside its block"
            );
            Printed {
                name: name.to_owned(),
                block: block.to_owned(),
                digest: digests[0].to_owned(),
            }
        })
        .collect()
}

/// `NAME.vN` splits into the family `NAME` and the revision `N`.
fn family(name: &str) -> (&str, u32) {
    let (family, revision) = name.rsplit_once(".v").expect("a registry name ends in .vN");
    (family, revision.parse().expect("a revision is a number"))
}

/// The bytes that the digest of `name` covers: its block and the blocks of its family before it.
fn covered(registries: &[Printed], name: &str) -> String {
    let (wanted, last) = family(name);
    registries
        .iter()
        .filter(|candidate| {
            let (candidate_family, revision) = family(&candidate.name);
            candidate_family == wanted && revision <= last
        })
        .map(|candidate| candidate.block.as_str())
        .collect()
}

#[test]
fn every_printed_registry_digest_reproduces_from_the_specification() {
    let registries = printed();
    for registry in &registries {
        let bytes = covered(&registries, &registry.name);
        let first = if registry.name.starts_with("g0.") {
            "g0_001_nonzero "
        } else {
            "p0_001_add_zero_rhs "
        };
        assert!(
            bytes.starts_with(first),
            "{} must start at the first rule id, not at {:?}",
            registry.name,
            bytes.chars().take(24).collect::<String>()
        );
        assert!(
            bytes.ends_with('\n'),
            "{} must include the newline after the last rule",
            registry.name
        );
        let computed = sha256_hex(bytes.as_bytes());
        println!("{}={computed}", registry.name);
        assert_eq!(
            computed, registry.digest,
            "{} does not reproduce from the printed recipe",
            registry.name
        );
    }
}

#[test]
fn the_reviewed_digests_are_the_ones_the_specification_prints() {
    let registries = printed();
    for (name, digest) in PRINTED {
        let registry = registries
            .iter()
            .find(|registry| registry.name == name)
            .unwrap_or_else(|| panic!("the specification prints no registry {name}"));
        assert_eq!(registry.digest, digest, "{name}");
    }
}

#[test]
fn a_block_prints_the_rules_its_revision_adds() {
    let registries = printed();
    let mut seen = std::collections::BTreeSet::new();
    for registry in &registries {
        assert!(!registry.block.is_empty(), "{} adds a rule", registry.name);
        for rule in registry.block.lines() {
            let id = rule.split(' ').next().expect("a rule starts with its id");
            assert!(seen.insert(id.to_owned()), "{id} is printed twice");
        }
    }
    let emitting = registries
        .iter()
        .find(|registry| registry.name == "p0.scalar.v4")
        .expect("the specification prints p0.scalar.v4");
    assert_eq!(
        emitting.block,
        concat!(
            "p2_300_mul_two_rhs mul(?x,const_like(?x,2)) => add(?x,?x) when width_min(?x,2)\n",
            "p2_301_mul_two_lhs mul(const_like(?x,2),?x) => add(?x,?x) when width_min(?x,2)\n",
            "p2_302_add_self_shl add(?x,?x) => shl(?x,const_like(?x,1)) when width_min(?x,2)\n",
            "p2_303_shl_one_add shl(?x,const_like(?x,1)) => add(?x,?x) when width_min(?x,2)\n",
        )
    );
}

fn pattern(node: &Pat) -> String {
    match node {
        Pat::Var(name) => format!("?{name}"),
        Pat::ConstLike(name, value) => format!("const_like(?{name},{value})"),
        Pat::Op(operation, operands) => {
            let operands: Vec<String> = operands.iter().map(pattern).collect();
            format!("{operation}({})", operands.join(","))
        }
    }
}

fn line(rule: &Rule) -> String {
    let rhs = match &rule.rhs {
        Rhs::Class(name) => format!("?{name}"),
        Rhs::Node(node) => pattern(node),
        Rhs::Bool(value) => format!("bool({value})"),
        Rhs::Built(text) => (*text).to_owned(),
    };
    let when = match &rule.when {
        Cond::True => "true".to_owned(),
        Cond::AllConst => "all_const".to_owned(),
        Cond::FullyKnown => "fully_known".to_owned(),
        Cond::Covers(mask, value) => format!("covers(?{mask},?{value})"),
        Cond::KnownZero(zero) => format!("known_zero(?{zero})"),
        Cond::WidthMin(name, least) => format!("width_min(?{name},{least})"),
    };
    format!(
        "{} {} => {rhs} when {when}\n",
        rule.name,
        pattern(&rule.lhs)
    )
}

#[test]
fn the_producer_table_reads_back_as_the_specification() {
    let registries = printed();
    assert_eq!(REGISTRIES.len(), registries.len());
    for (index, (registry, printed)) in REGISTRIES.iter().zip(&registries).enumerate() {
        assert_eq!(registry.name, printed.name);
        assert_eq!(registry.digest, printed.digest, "{}", printed.name);
        let first = registries
            .iter()
            .position(|candidate| family(&candidate.name).0 == family(&printed.name).0)
            .expect("a family has a first registry");
        assert_eq!(registry.base, first, "{}", printed.name);
        let rows: String = RULES
            .iter()
            .filter(|rule| rule.first == index)
            .map(line)
            .collect();
        assert_eq!(rows, printed.block, "{}", printed.name);
    }
    assert!(RULES.windows(2).all(|pair| pair[0].first <= pair[1].first));
}

#[test]
fn the_ceilings_follow_the_table() {
    assert_eq!(RegistryCeiling::ALL.len(), REGISTRIES.len());
    for (ceiling, registry) in RegistryCeiling::ALL.iter().zip(REGISTRIES) {
        assert_eq!(ceiling.name(), registry.name);
        let label = format!("{ceiling:?}");
        let revision = label.trim_start_matches(|c: char| !c.is_ascii_digit());
        assert!(
            registry.name.ends_with(&format!(".v{revision}")),
            "{label} is not {}",
            registry.name
        );
        assert_eq!(label.starts_with("Guard"), registry.name.starts_with("g0."));
    }
}

#[test]
fn the_default_ceiling_is_the_widest_p0_registry() {
    let widest = REGISTRIES
        .iter()
        .rposition(|registry| registry.name.starts_with("p0.scalar."))
        .expect("the table holds a P0 registry");
    assert_eq!(RegistryCeiling::ALL[widest], RegistryCeiling::DEFAULT);
    assert!(shipped_policies()
        .iter()
        .all(|policy| policy.registry() == RegistryCeiling::DEFAULT));
}
