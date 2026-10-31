//! The reviewed registries of Section 11.6, as rule tables.
//!
//! The checker holds its own copy of each rule. It imports nothing from the producer, and a
//! certificate cannot add a rule. Each table prints the rules that its revision adds, in the
//! order of the specification. A registry is the concatenation of the tables up to its revision.

use evocc_replay::{Pat, Rhs, Rule};

/// Which reviewed registry a certificate committed to.
///
/// Section 11.6: a certificate cannot extend the registry it names, so a rule the revision added
/// is not available to a certificate that named the earlier one, however well formed the rewrite is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Registry {
    Reviewed,
    Revised,
    Widened,
    /// The revision that adds the emitting rules, so that the three spellings of a doubling are
    /// one class and extraction becomes a choice.
    Emitting,
    /// Independent g0 profile: no P0 rule is included by this registry.
    Guards,
}

impl Registry {
    /// The tables whose concatenation is the registry.
    fn tables(self) -> &'static [&'static [Rule]] {
        match self {
            Registry::Reviewed => &[REVIEWED],
            Registry::Revised => &[REVIEWED, REVISED],
            Registry::Widened => &[REVIEWED, REVISED, WIDENED],
            Registry::Emitting => &[REVIEWED, REVISED, WIDENED, EMITTING],
            Registry::Guards => &[GUARDS],
        }
    }

    pub(crate) fn rule(self, name: &str) -> Option<&'static Rule> {
        self.tables()
            .iter()
            .flat_map(|table| table.iter())
            .find(|rule| rule.name == name)
    }
}

const X: Pat = Pat::Var("x");
const A: Pat = Pat::Var("a");
const B: Pat = Pat::Var("b");
const K: Pat = Pat::Var("k");
const M: Pat = Pat::Var("m");
const Z: Pat = Pat::Var("z");
const ZERO: Pat = Pat::ConstLike("x", 0);
const ONE: Pat = Pat::ConstLike("x", 1);
const TWO: Pat = Pat::ConstLike("x", 2);
const TRUE: &str = "true";
const ALL_CONST: &str = "all_const";
const FULLY_KNOWN: &str = "fully_known";
const KNOWN_CONST: Rhs = Rhs::Built("known_const");

/// `p0.scalar.v1`.
#[rustfmt::skip]
const REVIEWED: &[Rule] = &[
    Rule::new("p0_001_add_zero_rhs", Pat::Op("add", &[X, ZERO]), Rhs::Class("x"), TRUE),
    Rule::new("p0_002_add_zero_lhs", Pat::Op("add", &[ZERO, X]), Rhs::Class("x"), TRUE),
    Rule::new("p0_003_mul_one_rhs", Pat::Op("mul", &[X, ONE]), Rhs::Class("x"), TRUE),
    Rule::new("p0_004_mul_one_lhs", Pat::Op("mul", &[ONE, X]), Rhs::Class("x"), TRUE),
    Rule::new("p0_005_and_zero_rhs", Pat::Op("and", &[X, ZERO]), Rhs::Node(ZERO), TRUE),
    Rule::new("p0_006_and_zero_lhs", Pat::Op("and", &[ZERO, X]), Rhs::Node(ZERO), TRUE),
    Rule::new("p0_007_or_zero_rhs", Pat::Op("or", &[X, ZERO]), Rhs::Class("x"), TRUE),
    Rule::new("p0_008_or_zero_lhs", Pat::Op("or", &[ZERO, X]), Rhs::Class("x"), TRUE),
    Rule::new("p0_009_double_neg", Pat::Op("sub", &[ZERO, Pat::Op("sub", &[ZERO, X])]), Rhs::Class("x"), TRUE),
    Rule::new("p0_010_icmp_eq_self", Pat::Op("icmp.eq", &[X, X]), Rhs::Built("bool(1)"), TRUE),
    Rule::new("p0_011_icmp_ne_self", Pat::Op("icmp.ne", &[X, X]), Rhs::Built("bool(0)"), TRUE),
    Rule::new("p0_012_icmp_slt_self", Pat::Op("icmp.slt", &[X, X]), Rhs::Built("bool(0)"), TRUE),
    Rule::new("p0_013_icmp_sle_self", Pat::Op("icmp.sle", &[X, X]), Rhs::Built("bool(1)"), TRUE),
    Rule::new("p0_014_icmp_ult_self", Pat::Op("icmp.ult", &[X, X]), Rhs::Built("bool(0)"), TRUE),
    Rule::new("p0_015_icmp_ule_self", Pat::Op("icmp.ule", &[X, X]), Rhs::Built("bool(1)"), TRUE),
    Rule::new("p0_100_fold_add", Pat::Op("add", &[A, B]), Rhs::Built("fold.add(?a,?b)"), ALL_CONST),
    Rule::new("p0_101_fold_sub", Pat::Op("sub", &[A, B]), Rhs::Built("fold.sub(?a,?b)"), ALL_CONST),
    Rule::new("p0_102_fold_mul", Pat::Op("mul", &[A, B]), Rhs::Built("fold.mul(?a,?b)"), ALL_CONST),
    Rule::new("p0_103_fold_and", Pat::Op("and", &[A, B]), Rhs::Built("fold.and(?a,?b)"), ALL_CONST),
    Rule::new("p0_104_fold_or", Pat::Op("or", &[A, B]), Rhs::Built("fold.or(?a,?b)"), ALL_CONST),
    Rule::new("p0_105_fold_xor", Pat::Op("xor", &[A, B]), Rhs::Built("fold.xor(?a,?b)"), ALL_CONST),
    Rule::new("p0_106_fold_icmp_eq", Pat::Op("icmp.eq", &[A, B]), Rhs::Built("fold.icmp.eq(?a,?b)"), ALL_CONST),
    Rule::new("p0_107_fold_icmp_ne", Pat::Op("icmp.ne", &[A, B]), Rhs::Built("fold.icmp.ne(?a,?b)"), ALL_CONST),
    Rule::new("p0_108_fold_icmp_slt", Pat::Op("icmp.slt", &[A, B]), Rhs::Built("fold.icmp.slt(?a,?b)"), ALL_CONST),
    Rule::new("p0_109_fold_icmp_sle", Pat::Op("icmp.sle", &[A, B]), Rhs::Built("fold.icmp.sle(?a,?b)"), ALL_CONST),
    Rule::new("p0_110_fold_icmp_ult", Pat::Op("icmp.ult", &[A, B]), Rhs::Built("fold.icmp.ult(?a,?b)"), ALL_CONST),
    Rule::new("p0_111_fold_icmp_ule", Pat::Op("icmp.ule", &[A, B]), Rhs::Built("fold.icmp.ule(?a,?b)"), ALL_CONST),
];

/// The rules that `p0.scalar.v2` adds.
#[rustfmt::skip]
const REVISED: &[Rule] = &[
    Rule::new("p1_200_known_and", Pat::Op("and", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_201_known_or", Pat::Op("or", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_202_known_xor", Pat::Op("xor", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_203_known_add", Pat::Op("add", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_204_known_sub", Pat::Op("sub", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_205_known_mul", Pat::Op("mul", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_210_known_icmp_eq", Pat::Op("icmp.eq", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_211_known_icmp_ne", Pat::Op("icmp.ne", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_212_known_icmp_slt", Pat::Op("icmp.slt", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_213_known_icmp_sle", Pat::Op("icmp.sle", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_214_known_icmp_ult", Pat::Op("icmp.ult", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_215_known_icmp_ule", Pat::Op("icmp.ule", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_220_and_cover_rhs", Pat::Op("and", &[X, M]), Rhs::Class("x"), "covers(?m,?x)"),
    Rule::new("p1_221_and_cover_lhs", Pat::Op("and", &[M, X]), Rhs::Class("x"), "covers(?m,?x)"),
    Rule::new("p1_222_or_cover_rhs", Pat::Op("or", &[X, M]), Rhs::Class("m"), "covers(?m,?x)"),
    Rule::new("p1_223_or_cover_lhs", Pat::Op("or", &[M, X]), Rhs::Class("m"), "covers(?m,?x)"),
    Rule::new("p1_224_xor_known_zero_rhs", Pat::Op("xor", &[X, Z]), Rhs::Class("x"), "known_zero(?z)"),
    Rule::new("p1_225_xor_known_zero_lhs", Pat::Op("xor", &[Z, X]), Rhs::Class("x"), "known_zero(?z)"),
];

/// The rules that `p0.scalar.v3` adds: the shifts and the width changes.
#[rustfmt::skip]
const WIDENED: &[Rule] = &[
    Rule::new("p1_206_known_shl", Pat::Op("shl", &[A, K]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_207_known_lshr", Pat::Op("lshr", &[A, K]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_208_known_ashr", Pat::Op("ashr", &[A, K]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_230_known_zext", Pat::Op("zext", &[A]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_231_known_sext", Pat::Op("sext", &[A]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("p1_232_known_trunc", Pat::Op("trunc", &[A]), KNOWN_CONST, FULLY_KNOWN),
];

/// The rules that `p0.scalar.v4` adds. Their right sides emit an instruction, and their side
/// condition reads no class.
#[rustfmt::skip]
const EMITTING: &[Rule] = &[
    Rule::new("p2_300_mul_two_rhs", Pat::Op("mul", &[X, TWO]), Rhs::Node(Pat::Op("add", &[X, X])), "width_min(?x,2)"),
    Rule::new("p2_301_mul_two_lhs", Pat::Op("mul", &[TWO, X]), Rhs::Node(Pat::Op("add", &[X, X])), "width_min(?x,2)"),
    Rule::new("p2_302_add_self_shl", Pat::Op("add", &[X, X]), Rhs::Node(Pat::Op("shl", &[X, ONE])), "width_min(?x,2)"),
    Rule::new("p2_303_shl_one_add", Pat::Op("shl", &[X, ONE]), Rhs::Node(Pat::Op("add", &[X, X])), "width_min(?x,2)"),
];

/// `g0.ub.v1`.
#[rustfmt::skip]
const GUARDS: &[Rule] = &[
    Rule::new("g0_001_nonzero", Pat::Op("divisor_nonzero", &[A]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("g0_002_div_rem", Pat::Op("signed_div_rem_no_overflow", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("g0_003_add", Pat::Op("signed_add_defined", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("g0_004_sub", Pat::Op("signed_sub_defined", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("g0_005_mul", Pat::Op("signed_mul_defined", &[A, B]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("g0_006_unsigned_count", Pat::Op("shift_count_defined.unsigned", &[A, K]), KNOWN_CONST, FULLY_KNOWN),
    Rule::new("g0_007_signed_count", Pat::Op("shift_count_defined.signed", &[A, K]), KNOWN_CONST, FULLY_KNOWN),
];

#[cfg(test)]
mod tests {
    use evocc_proof::{sha256_hex, EvpVersion};

    use super::*;

    fn pattern(pat: &Pat) -> String {
        match pat {
            Pat::Var(name) => format!("?{name}"),
            Pat::ConstLike(name, value) => format!("const_like(?{name},{value})"),
            Pat::Op(operator, operands) => {
                let operands = operands.iter().map(pattern).collect::<Vec<_>>();
                format!("{operator}({})", operands.join(","))
            }
        }
    }

    /// The line of the registry text that a rule stands for, as Section 11.6 prints it.
    fn line(rule: &Rule) -> String {
        let rhs = match &rule.rhs {
            Rhs::Class(name) => format!("?{name}"),
            Rhs::Node(node) => pattern(node),
            Rhs::Built(text) => (*text).to_owned(),
        };
        format!(
            "{} {} => {rhs} when {}\n",
            rule.name,
            pattern(&rule.lhs),
            rule.when
        )
    }

    fn digest(registry: Registry) -> String {
        let text = registry
            .tables()
            .iter()
            .flat_map(|table| table.iter())
            .map(line)
            .collect::<String>();
        sha256_hex(text.as_bytes())
    }

    /// The name and digest of every registry that the specification prints. The checker reads no
    /// specification: this is the one place that a test does, so that a registry the specification
    /// prints and the checker lacks fails here and not in a certificate.
    fn printed() -> Vec<(String, String)> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../spec/evoir.md");
        let specification = std::fs::read_to_string(path).expect("the specification is present");
        specification
            .split("**Reviewed registry `")
            .skip(1)
            .map(|tail| {
                let (name, rest) = tail.split_once('`').expect("a heading names its registry");
                let (head, _) = rest.split_once("```text\n").expect("a heading has a block");
                let digest = head
                    .split('`')
                    .find(|part| part.len() == 64 && part.bytes().all(|b| b.is_ascii_hexdigit()))
                    .expect("a block has its digest beside it");
                (name.to_owned(), digest.to_owned())
            })
            .collect()
    }

    /// The registry text is the normative statement of each rule. A table that prints back to the
    /// same SHA-256 holds the same patterns, builders and side conditions, in the same order.
    #[test]
    fn the_checker_admits_each_registry_the_specification_prints() {
        let printed = printed();
        assert!(printed.len() >= 5);
        for (name, stated) in printed {
            let registry = crate::admitted(EvpVersion::Evp2, &name, &stated)
                .unwrap_or_else(|| panic!("the checker does not admit {name}"));
            assert_eq!(
                digest(registry),
                stated,
                "{name}: the tables print to another digest"
            );
            assert!(crate::admitted(EvpVersion::Evp2, &name, &"0".repeat(64)).is_none());
            assert_eq!(
                crate::admitted(EvpVersion::Evp1, &name, &stated).is_some(),
                name == "p0.scalar.v1",
                "{name}: only evp1 carries the first registry"
            );
        }
    }

    #[test]
    fn a_registry_holds_only_the_rules_up_to_its_revision() {
        for (registry, held, absent) in [
            (
                Registry::Reviewed,
                "p0_001_add_zero_rhs",
                "p1_200_known_and",
            ),
            (Registry::Revised, "p1_200_known_and", "p1_206_known_shl"),
            (Registry::Widened, "p1_206_known_shl", "p2_300_mul_two_rhs"),
            (Registry::Emitting, "p2_300_mul_two_rhs", "g0_001_nonzero"),
            (Registry::Guards, "g0_001_nonzero", "p0_001_add_zero_rhs"),
        ] {
            assert!(registry.rule(held).is_some(), "{registry:?} holds {held}");
            assert!(
                registry.rule(absent).is_none(),
                "{registry:?} lacks {absent}"
            );
        }
        assert!(Registry::Emitting.rule("producer_supplied_add").is_none());
    }
}
